use axum::http::StatusCode;
use chrono::{DateTime, SecondsFormat, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::{
    error::AppError,
    services::{csv_export, idempotency},
};

const MAX_PAGE_SIZE: i64 = 100;

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransactionFilters {
    pub member_id: Option<Uuid>,
    pub component_id: Option<Uuid>,
    pub status: Option<String>,
    pub overdue: Option<bool>,
    pub from: Option<DateTime<Utc>>,
    pub to: Option<DateTime<Utc>>,
    pub cursor: Option<String>,
    pub limit: Option<i64>,
}

#[derive(Clone, Debug, Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WriteOffInput {
    pub quantity: i32,
    pub reason: String,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WriteOffReceipt {
    pub checkout_item_id: Uuid,
    pub component_id: Uuid,
    pub quantity: i32,
    pub outstanding_quantity: i32,
    pub checkout_status: String,
}

#[derive(Clone, Debug, FromRow)]
struct TransactionRow {
    id: Uuid,
    created_at: DateTime<Utc>,
    component_id: Uuid,
    component_name: Option<String>,
    category_name: Option<String>,
    movement_type: String,
    available_delta: i32,
    borrowed_delta: i32,
    damaged_delta: i32,
    other_unavailable_delta: i32,
    owned_delta: i32,
    actor_type: String,
    actor_id: String,
    reason: Option<String>,
    member_id: Option<Uuid>,
    member_name: Option<String>,
    overdue: bool,
}

#[derive(Clone, Debug)]
struct Cursor {
    created_at: DateTime<Utc>,
    id: Uuid,
}

pub async fn list_transactions(
    pool: &PgPool,
    filters: &TransactionFilters,
) -> Result<Value, AppError> {
    let status = filters
        .status
        .as_deref()
        .map(|value| value.trim().to_ascii_uppercase())
        .filter(|value| !value.is_empty());
    if status.as_deref().is_some_and(|value| {
        !matches!(
            value,
            "RECEIVE"
                | "RECLASSIFY"
                | "COUNT_CORRECTION"
                | "CHECKOUT"
                | "RETURN"
                | "CONSUME"
                | "REPAIR"
                | "DISPOSAL"
        )
    }) {
        return Err(validation("Unknown transaction status filter"));
    }
    if filters
        .from
        .zip(filters.to)
        .is_some_and(|(from, to)| from > to)
    {
        return Err(validation("The from date must be before the to date"));
    }
    let limit = filters.limit.unwrap_or(50);
    if !(1..=MAX_PAGE_SIZE).contains(&limit) {
        return Err(validation(
            "Transaction page size must be between 1 and 100",
        ));
    }
    let cursor = filters.cursor.as_deref().map(parse_cursor).transpose()?;
    let cursor_time = cursor.as_ref().map(|value| value.created_at);
    let cursor_id = cursor.as_ref().map(|value| value.id);
    let rows: Vec<TransactionRow> = sqlx::query_as(
        "WITH transaction_rows AS ( \
           SELECT sm.id, sm.created_at, sm.component_id, c.name AS component_name, cat.name AS category_name, \
                  sm.movement_type::text AS movement_type, sm.available_delta, sm.borrowed_delta, sm.damaged_delta, \
                  sm.other_unavailable_delta, sm.owned_delta, sm.actor_type, sm.actor_id, sm.reason, \
                  COALESCE( \
                    (SELECT co.member_id FROM checkouts co WHERE sm.source_type = 'CHECKOUT' AND co.id = sm.source_id), \
                    (SELECT co.member_id FROM return_entries re JOIN checkout_items ci ON ci.id = re.checkout_item_id \
                     JOIN checkouts co ON co.id = ci.checkout_id WHERE sm.source_type = 'RETURN' AND re.id = sm.source_id), \
                    (SELECT ce.member_id FROM consumption_entries ce WHERE sm.source_type = 'CONSUMPTION' AND ce.id = sm.source_id), \
                    (SELECT co.member_id FROM checkout_items ci JOIN checkouts co ON co.id = ci.checkout_id \
                     WHERE sm.source_type = 'WRITE_OFF' AND ci.id = sm.source_id), \
                    CASE WHEN sm.actor_type = 'MEMBER' THEN NULLIF(sm.actor_id, '')::uuid ELSE NULL END \
                  ) AS member_id \
           FROM stock_movements sm LEFT JOIN components c ON c.id = sm.component_id \
           LEFT JOIN categories cat ON cat.id = c.category_id \
         ), transaction_context AS ( \
           SELECT tr.*, m.name AS member_name, EXISTS ( \
             SELECT 1 FROM checkouts co JOIN checkout_items ci ON ci.checkout_id = co.id \
             WHERE co.member_id = tr.member_id AND co.status = 'OPEN' AND co.due_at < now() \
               AND ci.checked_out_quantity > ci.returned_working_quantity + ci.returned_damaged_quantity + ci.written_off_quantity \
           ) AS overdue \
           FROM transaction_rows tr LEFT JOIN members m ON m.id = tr.member_id \
         ) \
         SELECT * FROM transaction_context \
         WHERE ($1::uuid IS NULL OR member_id = $1) \
           AND ($2::uuid IS NULL OR component_id = $2) \
           AND ($3::text IS NULL OR movement_type = $3) \
           AND ($4::boolean IS NULL OR overdue = $4) \
           AND ($5::timestamptz IS NULL OR created_at >= $5) \
           AND ($6::timestamptz IS NULL OR created_at <= $6) \
           AND ($7::timestamptz IS NULL OR (created_at, id) < ($7, $8::uuid)) \
         ORDER BY created_at DESC, id DESC LIMIT $9",
    )
    .bind(filters.member_id)
    .bind(filters.component_id)
    .bind(status)
    .bind(filters.overdue)
    .bind(filters.from)
    .bind(filters.to)
    .bind(cursor_time)
    .bind(cursor_id)
    .bind(limit + 1)
    .fetch_all(pool)
    .await
    .map_err(db_error)?;
    let has_more = rows.len() as i64 > limit;
    let rows = rows.into_iter().take(limit as usize).collect::<Vec<_>>();
    let next_cursor = has_more
        .then(|| {
            rows.last().map(|row| {
                format!(
                    "{}~{}",
                    row.created_at.to_rfc3339_opts(SecondsFormat::Nanos, true),
                    row.id
                )
            })
        })
        .flatten();
    Ok(json!({
        "transactions": rows.into_iter().map(|row| json!({
            "id": row.id, "createdAt": row.created_at, "componentId": row.component_id,
            "componentName": row.component_name, "categoryName": row.category_name,
            "movementType": row.movement_type, "status": row.movement_type,
            "availableDelta": row.available_delta, "borrowedDelta": row.borrowed_delta,
            "damagedDelta": row.damaged_delta, "otherUnavailableDelta": row.other_unavailable_delta,
            "ownedDelta": row.owned_delta, "actorType": row.actor_type, "actorId": row.actor_id,
            "reason": row.reason, "memberId": row.member_id, "memberName": row.member_name,
            "overdue": row.overdue,
        })).collect::<Vec<_>>(),
        "nextCursor": next_cursor,
        "limit": limit,
    }))
}

pub async fn transactions_csv(
    pool: &PgPool,
    mut filters: TransactionFilters,
) -> Result<Vec<u8>, AppError> {
    filters.limit = Some(MAX_PAGE_SIZE);
    filters.cursor = None;
    let mut writer = csv::Writer::from_writer(Vec::new());
    writer
        .write_record([
            "movement_id",
            "created_at",
            "member_id",
            "member",
            "component_id",
            "component",
            "movement_type",
            "available_delta",
            "borrowed_delta",
            "damaged_delta",
            "other_unavailable_delta",
            "owned_delta",
            "overdue",
            "actor_type",
            "actor_id",
            "reason",
        ])
        .map_err(csv_error)?;
    loop {
        let page = list_transactions(pool, &filters).await?;
        let Some(transactions) = page.get("transactions").and_then(Value::as_array) else {
            break;
        };
        for row in transactions {
            let field = |name: &str| row.get(name).unwrap_or(&Value::Null);
            let text = |name: &str| field(name).as_str().unwrap_or_default();
            let number = |name: &str| field(name).as_i64().unwrap_or_default().to_string();
            writer
                .write_record([
                    text("id").to_owned(),
                    text("createdAt").to_owned(),
                    text("memberId").to_owned(),
                    csv_export::sanitize_csv_cell(text("memberName")),
                    text("componentId").to_owned(),
                    csv_export::sanitize_csv_cell(text("componentName")),
                    text("movementType").to_owned(),
                    number("availableDelta"),
                    number("borrowedDelta"),
                    number("damagedDelta"),
                    number("otherUnavailableDelta"),
                    number("ownedDelta"),
                    field("overdue").as_bool().unwrap_or(false).to_string(),
                    csv_export::sanitize_csv_cell(text("actorType")),
                    csv_export::sanitize_csv_cell(text("actorId")),
                    csv_export::sanitize_csv_cell(text("reason")),
                ])
                .map_err(csv_error)?;
        }
        let Some(cursor) = page.get("nextCursor").and_then(Value::as_str) else {
            break;
        };
        filters.cursor = Some(cursor.to_owned());
    }
    writer
        .into_inner()
        .map_err(|_| db_error(sqlx::Error::RowNotFound))
}

pub async fn reconcile_component(pool: &PgPool, component_id: Uuid) -> Result<Value, AppError> {
    let balance: Option<(i32, i32, i32, i32, i32)> = sqlx::query_as(
        "SELECT available, borrowed, damaged, other_unavailable, owned FROM inventory_balances WHERE component_id = $1",
    )
    .bind(component_id)
    .fetch_optional(pool)
    .await
    .map_err(db_error)?;
    let Some(balance) = balance else {
        return Err(not_found("Inventory balance not found"));
    };
    let movements: (i64, i64, i64, i64, i64) = sqlx::query_as(
        "SELECT COALESCE(SUM(available_delta), 0), COALESCE(SUM(borrowed_delta), 0), \
                COALESCE(SUM(damaged_delta), 0), COALESCE(SUM(other_unavailable_delta), 0), COALESCE(SUM(owned_delta), 0) \
         FROM stock_movements WHERE component_id = $1",
    )
    .bind(component_id)
    .fetch_one(pool)
    .await
    .map_err(db_error)?;
    let open_loan_outstanding: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(ci.checked_out_quantity - ci.returned_working_quantity - ci.returned_damaged_quantity - ci.written_off_quantity), 0) \
         FROM checkout_items ci JOIN checkouts co ON co.id = ci.checkout_id \
         WHERE ci.component_id = $1 AND co.status = 'OPEN' \
           AND ci.checked_out_quantity > ci.returned_working_quantity + ci.returned_damaged_quantity + ci.written_off_quantity",
    )
    .bind(component_id)
    .fetch_one(pool)
    .await
    .map_err(db_error)?;
    let buckets = [
        ("available", i64::from(balance.0), movements.0),
        ("borrowed", i64::from(balance.1), movements.1),
        ("damaged", i64::from(balance.2), movements.2),
        ("other_unavailable", i64::from(balance.3), movements.3),
        ("owned", i64::from(balance.4), movements.4),
    ];
    let mut mismatches = buckets
        .into_iter()
        .filter(|(_, live, journal)| live != journal)
        .map(|(bucket, live, journal)| {
            json!({ "bucket": bucket, "balance": live, "movementTotal": journal })
        })
        .collect::<Vec<_>>();
    if i64::from(balance.1) != open_loan_outstanding {
        mismatches.push(json!({
            "bucket": "open_loan_outstanding",
            "balance": balance.1,
            "openLoanOutstanding": open_loan_outstanding,
        }));
    }
    Ok(json!({
        "componentId": component_id,
        "balance": { "available": balance.0, "borrowed": balance.1, "damaged": balance.2, "otherUnavailable": balance.3, "owned": balance.4 },
        "movementTotals": { "available": movements.0, "borrowed": movements.1, "damaged": movements.2, "otherUnavailable": movements.3, "owned": movements.4 },
        "openLoanOutstanding": open_loan_outstanding,
        "consistent": mismatches.is_empty(),
        "mismatches": mismatches,
    }))
}

pub async fn list_overdue(pool: &PgPool) -> Result<Value, AppError> {
    let rows: Vec<(Uuid, Uuid, Uuid, String, String, Option<String>, String, Uuid, String, String, i32, i32, DateTime<Utc>, i32, Value)> = sqlx::query_as(
        "SELECT ci.id, co.id, m.id, m.name, m.student_id, m.email, co.reference, c.id, c.name, c.unit, \
                (ci.checked_out_quantity - ci.returned_working_quantity - ci.returned_damaged_quantity - ci.written_off_quantity)::int, \
                COALESCE((SELECT SUM(re.working_quantity + re.damaged_quantity)::int FROM return_entries re \
                          WHERE re.checkout_item_id = ci.id AND re.status = 'PENDING'), 0), \
                co.due_at, GREATEST((now()::date - co.due_at::date)::int, 0), \
                COALESCE((SELECT jsonb_agg(jsonb_build_object('note', al.reason, 'adminId', al.actor_id, 'createdAt', al.created_at) ORDER BY al.created_at DESC) \
                          FROM audit_logs al WHERE al.action = 'OVERDUE_CONTACT' AND al.target = 'members:' || m.id::text), '[]'::jsonb) \
         FROM checkout_items ci JOIN checkouts co ON co.id = ci.checkout_id \
         JOIN members m ON m.id = co.member_id JOIN components c ON c.id = ci.component_id \
         WHERE co.status = 'OPEN' AND co.due_at < now() \
           AND ci.checked_out_quantity > ci.returned_working_quantity + ci.returned_damaged_quantity + ci.written_off_quantity \
         ORDER BY co.due_at, m.name, c.name, ci.id",
    )
    .fetch_all(pool)
    .await
    .map_err(db_error)?;
    Ok(json!({
        "lines": rows.into_iter().map(|(checkout_item_id, checkout_id, member_id, member_name, student_id, email, checkout_reference, component_id, component_name, unit, outstanding_quantity, pending_return_quantity, due_at, days_overdue, contact_notes)| json!({
            "checkoutItemId": checkout_item_id, "checkoutId": checkout_id, "memberId": member_id, "memberName": member_name,
            "studentId": student_id, "email": email, "checkoutReference": checkout_reference,
            "componentId": component_id, "componentName": component_name, "unit": unit,
            "outstandingQuantity": outstanding_quantity, "pendingReturnQuantity": pending_return_quantity,
            "writableQuantity": (outstanding_quantity - pending_return_quantity).max(0),
            "dueAt": due_at, "daysOverdue": days_overdue, "contactNotes": contact_notes,
        })).collect::<Vec<_>>()
    }))
}

pub async fn add_overdue_contact_note(
    tx: &mut Transaction<'_, Postgres>,
    member_id: Uuid,
    admin_id: Uuid,
    note: &str,
) -> Result<Value, AppError> {
    let note = note.trim();
    if note.is_empty() || note.chars().count() > 1000 {
        return Err(validation(
            "Contact note must be between 1 and 1000 characters",
        ));
    }
    let exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM members WHERE id = $1)")
        .bind(member_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_error)?;
    if !exists {
        return Err(not_found("Member not found"));
    }
    let created_at: DateTime<Utc> = sqlx::query_scalar(
        "INSERT INTO audit_logs (id, actor_type, actor_id, action, target, reason, metadata) \
         VALUES ($1, 'ADMIN', $2, 'OVERDUE_CONTACT', $3, $4, $5) RETURNING created_at",
    )
    .bind(Uuid::new_v4())
    .bind(admin_id.to_string())
    .bind(format!("members:{member_id}"))
    .bind(note)
    .bind(json!({ "memberId": member_id }))
    .fetch_one(&mut **tx)
    .await
    .map_err(db_error)?;
    Ok(json!({ "memberId": member_id, "note": note, "createdAt": created_at }))
}

pub async fn write_off_loan(
    tx: &mut Transaction<'_, Postgres>,
    checkout_item_id: Uuid,
    input: WriteOffInput,
    idempotency_key: &str,
    admin_id: Uuid,
) -> Result<WriteOffReceipt, AppError> {
    let scope = format!("ADMIN:{admin_id}:checkout-items:{checkout_item_id}:write-off");
    if let Some((_, receipt)) =
        idempotency::replay::<WriteOffReceipt>(tx, &scope, idempotency_key, &input).await?
    {
        return Ok(receipt);
    }
    let reason = input.reason.trim();
    if input.quantity < 1 || reason.is_empty() || reason.chars().count() > 500 {
        return Err(validation(
            "Write-off quantity must be positive and reason must be 1 to 500 characters",
        ));
    }
    let item: Option<(Uuid, Uuid, String, i32, i32, i32, i32)> = sqlx::query_as(
        "SELECT ci.checkout_id, ci.component_id, co.status::text, ci.checked_out_quantity, \
                ci.returned_working_quantity, ci.returned_damaged_quantity, ci.written_off_quantity \
         FROM checkout_items ci JOIN checkouts co ON co.id = ci.checkout_id WHERE ci.id = $1 FOR UPDATE OF ci",
    )
    .bind(checkout_item_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_error)?;
    let Some((
        checkout_id,
        component_id,
        checkout_status,
        checked_out,
        returned_working,
        returned_damaged,
        written_off,
    )) = item
    else {
        return Err(not_found("Checkout item not found"));
    };
    if checkout_status != "OPEN" {
        return Err(state_conflict(
            "Only open checkout items can be written off",
        ));
    }
    // Global order: checkout item, its pending return rows, then inventory balance.
    let pending_returns: Vec<(i32, i32)> = sqlx::query_as(
        "SELECT working_quantity, damaged_quantity FROM return_entries \
         WHERE checkout_item_id = $1 AND status = 'PENDING' ORDER BY id FOR UPDATE",
    )
    .bind(checkout_item_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_error)?;
    let pending_quantity: i32 = pending_returns
        .iter()
        .map(|(working, damaged)| working + damaged)
        .sum();
    let outstanding = checked_out - returned_working - returned_damaged - written_off;
    if outstanding < 1 || input.quantity > outstanding - pending_quantity {
        return Err(stock_conflict(
            "Write-off quantity exceeds the outstanding amount not pending return",
        ));
    }
    let balance: Option<(i32, i32)> = sqlx::query_as(
        "SELECT borrowed, owned FROM inventory_balances WHERE component_id = $1 FOR UPDATE",
    )
    .bind(component_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_error)?;
    let Some((borrowed, owned)) = balance else {
        return Err(not_found("Inventory balance not found"));
    };
    if borrowed < input.quantity || owned < input.quantity {
        return Err(stock_conflict(
            "Inventory balance cannot cover this write-off",
        ));
    }
    sqlx::query(
        "UPDATE inventory_balances SET borrowed = borrowed - $2, owned = owned - $2 WHERE component_id = $1",
    )
    .bind(component_id)
    .bind(input.quantity)
    .execute(&mut **tx)
    .await
    .map_err(db_error)?;
    let updated = sqlx::query(
        "UPDATE checkout_items SET written_off_quantity = written_off_quantity + $2 \
         WHERE id = $1 AND checked_out_quantity - returned_working_quantity - returned_damaged_quantity - written_off_quantity >= $2",
    )
    .bind(checkout_item_id)
    .bind(input.quantity)
    .execute(&mut **tx)
    .await
    .map_err(db_error)?;
    if updated.rows_affected() != 1 {
        return Err(stock_conflict(
            "Checkout item has insufficient outstanding quantity",
        ));
    }
    sqlx::query(
        "INSERT INTO stock_movements (id, component_id, movement_type, borrowed_delta, owned_delta, source_type, source_id, actor_type, actor_id, reason) \
         VALUES ($1, $2, 'DISPOSAL', $3, $3, 'WRITE_OFF', $4, 'ADMIN', $5, $6)",
    )
    .bind(Uuid::new_v4())
    .bind(component_id)
    .bind(-input.quantity)
    .bind(checkout_item_id)
    .bind(admin_id.to_string())
    .bind(reason)
    .execute(&mut **tx)
    .await
    .map_err(db_error)?;
    sqlx::query(
        "UPDATE checkouts SET status = 'CLOSED' WHERE id = $1 AND status = 'OPEN' \
         AND NOT EXISTS (SELECT 1 FROM checkout_items ci WHERE ci.checkout_id = $1 \
           AND ci.checked_out_quantity > ci.returned_working_quantity + ci.returned_damaged_quantity + ci.written_off_quantity)",
    )
    .bind(checkout_id)
    .execute(&mut **tx)
    .await
    .map_err(db_error)?;
    let checkout_status: String =
        sqlx::query_scalar("SELECT status::text FROM checkouts WHERE id = $1")
            .bind(checkout_id)
            .fetch_one(&mut **tx)
            .await
            .map_err(db_error)?;
    sqlx::query(
        "INSERT INTO audit_logs (id, actor_type, actor_id, action, target, reason, metadata) \
         VALUES ($1, 'ADMIN', $2, 'LOAN_WRITE_OFF', $3, $4, $5)",
    )
    .bind(Uuid::new_v4())
    .bind(admin_id.to_string())
    .bind(format!("checkout_items:{checkout_item_id}"))
    .bind(reason)
    .bind(json!({ "quantity": input.quantity, "componentId": component_id, "checkoutId": checkout_id }))
    .execute(&mut **tx)
    .await
    .map_err(db_error)?;
    let receipt = WriteOffReceipt {
        checkout_item_id,
        component_id,
        quantity: input.quantity,
        outstanding_quantity: outstanding - input.quantity,
        checkout_status,
    };
    idempotency::store(
        tx,
        &scope,
        idempotency_key,
        &input,
        StatusCode::OK,
        &receipt,
    )
    .await?;
    Ok(receipt)
}

fn parse_cursor(value: &str) -> Result<Cursor, AppError> {
    let Some((created_at, id)) = value.split_once('~') else {
        return Err(validation("Transaction cursor is invalid"));
    };
    let created_at = DateTime::parse_from_rfc3339(created_at)
        .map_err(|_| validation("Transaction cursor is invalid"))?
        .with_timezone(&Utc);
    let id = Uuid::parse_str(id).map_err(|_| validation("Transaction cursor is invalid"))?;
    Ok(Cursor { created_at, id })
}

fn validation(message: impl Into<String>) -> AppError {
    AppError::new(StatusCode::BAD_REQUEST, "VALIDATION_ERROR", message)
}

fn not_found(message: impl Into<String>) -> AppError {
    AppError::new(StatusCode::NOT_FOUND, "NOT_FOUND", message)
}

fn state_conflict(message: impl Into<String>) -> AppError {
    AppError::new(StatusCode::CONFLICT, "STATE_CONFLICT", message)
}

fn stock_conflict(message: impl Into<String>) -> AppError {
    AppError::new(StatusCode::CONFLICT, "STOCK_CONFLICT", message)
}

fn csv_error(_: csv::Error) -> AppError {
    AppError::internal("Transaction CSV could not be generated")
}

fn db_error(_: impl std::fmt::Display) -> AppError {
    AppError::unavailable("History operation could not be completed")
}
