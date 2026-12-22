use std::collections::{BTreeSet, HashMap};

use axum::http::StatusCode;
use chrono::{DateTime, Utc};
use rand::{Rng, distributions::Alphanumeric};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::{
    error::AppError,
    services::{checkout, idempotency, members},
};

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RequestLineInput {
    pub component_id: Uuid,
    pub quantity: i32,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RequestItemReceipt {
    pub component_id: Uuid,
    pub component_name: String,
    pub unit: String,
    pub quantity: i32,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RequestReceipt {
    pub id: Uuid,
    pub reference: String,
    pub status: String,
    pub items: Vec<RequestItemReceipt>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ConfirmOptions {
    pub override_overdue: bool,
    pub override_reason: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HandoverReceipt {
    pub id: Uuid,
    pub reference: String,
    pub status: String,
    pub linked_checkout_id: Uuid,
    pub checkout_reference: String,
    pub due_at: DateTime<Utc>,
    pub items: Vec<RequestItemReceipt>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RequestDecisionReceipt {
    pub id: Uuid,
    pub reference: String,
    pub status: String,
    pub rejection_reason: Option<String>,
    pub linked_checkout_id: Option<Uuid>,
}

type ComponentRow = (Uuid, bool, String, String, String, String, bool);
type RequestItemRow = (Uuid, Uuid, String, String, i32);
type RequestSummaryRow = (
    Uuid,
    String,
    Uuid,
    String,
    String,
    Option<String>,
    DateTime<Utc>,
    Option<DateTime<Utc>>,
    Option<Uuid>,
    Option<String>,
);
type BalanceRow = (Uuid, i32, i32, i32);

pub async fn request_locked_items(
    tx: &mut Transaction<'_, Postgres>,
    member_id: Uuid,
    lines: Vec<RequestLineInput>,
    idempotency_key: &str,
) -> Result<RequestReceipt, AppError> {
    let scope = format!("MEMBER:{member_id}:requests");
    if let Some((_, receipt)) =
        idempotency::replay::<RequestReceipt>(tx, &scope, idempotency_key, &lines).await?
    {
        return Ok(receipt);
    }
    members::require_active_member_locked(tx, member_id).await?;
    validate_lines(&lines)?;
    if checkout::has_overdue_loans(tx, member_id).await? {
        return Err(overdue_block());
    }
    let mut sorted_lines = lines.clone();
    sorted_lines.sort_by_key(|line| line.component_id);
    let component_ids = sorted_lines
        .iter()
        .map(|line| line.component_id)
        .collect::<Vec<_>>();
    let components: Vec<ComponentRow> = sqlx::query_as(
        "SELECT c.id, c.active, c.tracking_mode::text, c.storage_type::text, c.name, c.unit, cat.active \
         FROM components c JOIN categories cat ON cat.id = c.category_id \
         WHERE c.id = ANY($1) ORDER BY c.id FOR SHARE OF c, cat",
    )
    .bind(&component_ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_error)?;
    if components.len() != component_ids.len() {
        return Err(validation(
            "One or more requested components are unavailable",
        ));
    }
    if components
        .iter()
        .any(|(_, active, mode, storage, _, _, category_active)| {
            !active || !category_active || mode != "RETURNABLE" || storage != "LOCKED"
        })
    {
        return Err(validation(
            "Locked requests support active locked returnable components only",
        ));
    }
    let component_details = components
        .into_iter()
        .map(|(id, _, _, _, name, unit, _)| (id, (name, unit)))
        .collect::<HashMap<_, _>>();
    let request_id = Uuid::new_v4();
    let reference = request_reference();
    sqlx::query(
        "INSERT INTO requests (id, reference, member_id, status) VALUES ($1, $2, $3, 'PENDING')",
    )
    .bind(request_id)
    .bind(&reference)
    .bind(member_id)
    .execute(&mut **tx)
    .await
    .map_err(db_error)?;
    let mut items = Vec::with_capacity(sorted_lines.len());
    for line in sorted_lines {
        let Some((component_name, unit)) = component_details.get(&line.component_id) else {
            return Err(validation(
                "One or more requested components are unavailable",
            ));
        };
        sqlx::query(
            "INSERT INTO request_items (id, request_id, component_id, quantity) VALUES ($1, $2, $3, $4)",
        )
        .bind(Uuid::new_v4())
        .bind(request_id)
        .bind(line.component_id)
        .bind(line.quantity)
        .execute(&mut **tx)
        .await
        .map_err(db_error)?;
        items.push(RequestItemReceipt {
            component_id: line.component_id,
            component_name: component_name.clone(),
            unit: unit.clone(),
            quantity: line.quantity,
        });
    }
    let receipt = RequestReceipt {
        id: request_id,
        reference,
        status: "PENDING".into(),
        items,
    };
    idempotency::store(
        tx,
        &scope,
        idempotency_key,
        &lines,
        StatusCode::CREATED,
        &receipt,
    )
    .await?;
    Ok(receipt)
}

pub async fn cancel_request(
    tx: &mut Transaction<'_, Postgres>,
    request_id: Uuid,
    member_id: Uuid,
) -> Result<RequestDecisionReceipt, AppError> {
    let request: Option<(String, Uuid, String)> = sqlx::query_as(
        "SELECT reference, member_id, status::text FROM requests WHERE id = $1 FOR UPDATE",
    )
    .bind(request_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_error)?;
    let Some((reference, owner_id, status)) = request else {
        return Err(not_found("Request not found"));
    };
    if owner_id != member_id {
        return Err(not_found("Request not found"));
    }
    if status != "PENDING" {
        return Err(state_conflict("Only pending requests can be cancelled"));
    }
    sqlx::query("UPDATE requests SET status = 'CANCELLED', decided_at = now() WHERE id = $1 AND status = 'PENDING'")
        .bind(request_id)
        .execute(&mut **tx)
        .await
        .map_err(db_error)?;
    Ok(RequestDecisionReceipt {
        id: request_id,
        reference,
        status: "CANCELLED".into(),
        rejection_reason: None,
        linked_checkout_id: None,
    })
}

pub async fn confirm_handover(
    tx: &mut Transaction<'_, Postgres>,
    request_id: Uuid,
    admin_id: Uuid,
    admin_member_id: Option<Uuid>,
    options: ConfirmOptions,
    idempotency_key: &str,
) -> Result<HandoverReceipt, AppError> {
    let scope = format!("ADMIN:{admin_id}:requests:{request_id}:confirm");
    if let Some((_, receipt)) =
        idempotency::replay::<HandoverReceipt>(tx, &scope, idempotency_key, &options).await?
    {
        return Ok(receipt);
    }
    // Lock order is member, then request (as in deactivate_member), so the requester is read
    // first without a lock and the request is then re-read under its own lock.
    let requester: Option<Uuid> =
        sqlx::query_scalar("SELECT member_id FROM requests WHERE id = $1")
            .bind(request_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(db_error)?;
    if let Some(requester) = requester {
        members::require_active_member_locked(tx, requester).await?;
    }
    let request: Option<(String, Uuid, String)> = sqlx::query_as(
        "SELECT reference, member_id, status::text FROM requests WHERE id = $1 FOR UPDATE",
    )
    .bind(request_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_error)?;
    let Some((reference, member_id, status)) = request else {
        return Err(not_found("Request not found"));
    };
    if status != "PENDING" {
        return Err(state_conflict("Only pending requests can be handed over"));
    }
    if options.override_overdue
        && options
            .override_reason
            .as_deref()
            .is_none_or(|reason| reason.trim().is_empty() || reason.trim().len() > 500)
    {
        return Err(validation(
            "Provide a reason up to 500 characters when overriding overdue status",
        ));
    }
    let request_items: Vec<RequestItemRow> = sqlx::query_as(
        "SELECT ri.id, ri.component_id, c.name, c.unit, ri.quantity FROM request_items ri \
         JOIN components c ON c.id = ri.component_id WHERE ri.request_id = $1 \
         ORDER BY ri.component_id FOR UPDATE OF ri",
    )
    .bind(request_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_error)?;
    if request_items.is_empty() {
        return Err(state_conflict("Request has no items"));
    }
    let overdue = checkout::has_overdue_loans(tx, member_id).await?;
    if overdue && !options.override_overdue {
        return Err(overdue_block());
    }
    let component_ids = request_items
        .iter()
        .map(|(_, component_id, _, _, _)| *component_id)
        .collect::<Vec<_>>();
    let component_rows: Vec<(Uuid, bool, String, String, bool)> = sqlx::query_as(
        "SELECT c.id, c.active, c.tracking_mode::text, c.storage_type::text, cat.active \
         FROM components c JOIN categories cat ON cat.id = c.category_id \
         WHERE c.id = ANY($1) ORDER BY c.id FOR SHARE OF c, cat",
    )
    .bind(&component_ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_error)?;
    if component_rows.len() != component_ids.len()
        || component_rows
            .iter()
            .any(|(_, active, mode, storage, category_active)| {
                !active || !category_active || mode != "RETURNABLE" || storage != "LOCKED"
            })
    {
        return Err(state_conflict(
            "A requested component is no longer eligible for handover",
        ));
    }
    let balances: Vec<BalanceRow> = sqlx::query_as(
        "SELECT component_id, available, borrowed, owned FROM inventory_balances \
         WHERE component_id = ANY($1) ORDER BY component_id FOR UPDATE",
    )
    .bind(&component_ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_error)?;
    if balances.len() != component_ids.len() {
        return Err(stock_conflict());
    }
    let available_by_component = balances
        .iter()
        .map(|(component_id, available, _, _)| (*component_id, *available))
        .collect::<HashMap<_, _>>();
    for (_, component_id, _, _, quantity) in &request_items {
        if available_by_component
            .get(component_id)
            .is_none_or(|available| *available < *quantity)
        {
            return Err(stock_conflict());
        }
    }
    let loan_days_text: Option<String> =
        sqlx::query_scalar("SELECT value FROM app_settings WHERE key = 'default_loan_days'")
            .fetch_optional(&mut **tx)
            .await
            .map_err(db_error)?;
    let loan_days = loan_days_text
        .and_then(|value| value.parse::<i32>().ok())
        .filter(|days| (1..=365).contains(days))
        .ok_or_else(|| AppError::unavailable("Default loan period is not configured"))?;
    let checkout_id = Uuid::new_v4();
    let checkout_reference = random_reference("CHK");
    let (checkout_id, checkout_reference, due_at): (Uuid, String, DateTime<Utc>) = sqlx::query_as(
        "INSERT INTO checkouts (id, reference, member_id, status, due_at) \
         VALUES ($1, $2, $3, 'OPEN', now() + ($4 * interval '1 day')) RETURNING id, reference, due_at",
    )
    .bind(checkout_id)
    .bind(checkout_reference)
    .bind(member_id)
    .bind(loan_days)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_error)?;
    let mut receipt_items = Vec::with_capacity(request_items.len());
    for (_, component_id, component_name, unit, quantity) in &request_items {
        let checkout_item_id = Uuid::new_v4();
        let updated = sqlx::query(
            "UPDATE inventory_balances SET available = available - $2, borrowed = borrowed + $2 \
             WHERE component_id = $1 AND available >= $2",
        )
        .bind(component_id)
        .bind(quantity)
        .execute(&mut **tx)
        .await
        .map_err(db_error)?;
        if updated.rows_affected() != 1 {
            return Err(stock_conflict());
        }
        sqlx::query(
            "INSERT INTO checkout_items (id, checkout_id, component_id, checked_out_quantity) VALUES ($1, $2, $3, $4)",
        )
        .bind(checkout_item_id)
        .bind(checkout_id)
        .bind(component_id)
        .bind(quantity)
        .execute(&mut **tx)
        .await
        .map_err(db_error)?;
        sqlx::query(
            "INSERT INTO stock_movements (id, component_id, movement_type, available_delta, borrowed_delta, source_type, source_id, actor_type, actor_id, reason) \
             VALUES ($1, $2, 'CHECKOUT', $3, $4, 'CHECKOUT', $5, 'ADMIN', $6, $7)",
        )
        .bind(Uuid::new_v4())
        .bind(component_id)
        .bind(-*quantity)
        .bind(*quantity)
        .bind(checkout_id)
        .bind(admin_id.to_string())
        .bind(format!("Locked request handover {reference}"))
        .execute(&mut **tx)
        .await
        .map_err(db_error)?;
        receipt_items.push(RequestItemReceipt {
            component_id: *component_id,
            component_name: component_name.clone(),
            unit: unit.clone(),
            quantity: *quantity,
        });
    }
    let updated = sqlx::query(
        "UPDATE requests SET status = 'CONFIRMED', decided_by_admin_id = $2, decided_at = now(), linked_checkout_id = $3 \
         WHERE id = $1 AND status = 'PENDING'",
    )
    .bind(request_id)
    .bind(admin_id)
    .bind(checkout_id)
    .execute(&mut **tx)
    .await
    .map_err(db_error)?;
    if updated.rows_affected() != 1 {
        return Err(state_conflict("Request is no longer pending"));
    }
    if overdue {
        let reason = options
            .override_reason
            .as_deref()
            .unwrap_or_default()
            .trim();
        write_audit(
            tx,
            admin_id,
            "OVERDUE_HANDOVER_OVERRIDE",
            &format!("requests:{request_id}"),
            Some(reason),
            json!({ "memberId": member_id, "requestReference": reference }),
        )
        .await?;
    }
    if admin_member_id == Some(member_id) {
        write_audit(
            tx,
            admin_id,
            "REQUEST_SELF_APPROVED",
            &format!("requests:{request_id}"),
            None,
            json!({ "memberId": member_id, "requestReference": reference }),
        )
        .await?;
    }
    let receipt = HandoverReceipt {
        id: request_id,
        reference,
        status: "CONFIRMED".into(),
        linked_checkout_id: checkout_id,
        checkout_reference,
        due_at,
        items: receipt_items,
    };
    idempotency::store(
        tx,
        &scope,
        idempotency_key,
        &options,
        StatusCode::OK,
        &receipt,
    )
    .await?;
    Ok(receipt)
}

pub async fn reject_request(
    tx: &mut Transaction<'_, Postgres>,
    request_id: Uuid,
    admin_id: Uuid,
    reason: &str,
) -> Result<RequestDecisionReceipt, AppError> {
    let reason = reason.trim();
    if reason.is_empty() || reason.len() > 500 {
        return Err(validation(
            "Provide a rejection reason up to 500 characters",
        ));
    }
    let row: Option<(String, String)> = sqlx::query_as(
        "UPDATE requests SET status = 'REJECTED', rejection_reason = $2, decided_by_admin_id = $3, decided_at = now() \
         WHERE id = $1 AND status = 'PENDING' RETURNING reference, status::text",
    )
    .bind(request_id)
    .bind(reason)
    .bind(admin_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_error)?;
    let Some((reference, status)) = row else {
        let exists: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM requests WHERE id = $1)")
                .bind(request_id)
                .fetch_one(&mut **tx)
                .await
                .map_err(db_error)?;
        return if exists {
            Err(state_conflict("Only pending requests can be rejected"))
        } else {
            Err(not_found("Request not found"))
        };
    };
    Ok(RequestDecisionReceipt {
        id: request_id,
        reference,
        status,
        rejection_reason: Some(reason.to_owned()),
        linked_checkout_id: None,
    })
}

pub async fn member_requests(
    pool: &PgPool,
    member_id: Uuid,
) -> Result<serde_json::Value, AppError> {
    let requests: Vec<RequestSummaryRow> = sqlx::query_as(
        "SELECT r.id, r.reference, r.member_id, m.name, r.status::text, r.rejection_reason, r.created_at, r.decided_at, r.linked_checkout_id, ch.reference \
         FROM requests r JOIN members m ON m.id = r.member_id LEFT JOIN checkouts ch ON ch.id = r.linked_checkout_id \
         WHERE r.member_id = $1 ORDER BY r.created_at DESC, r.id LIMIT 500",
    )
    .bind(member_id)
    .fetch_all(pool)
    .await
    .map_err(db_error)?;
    let mut values = Vec::with_capacity(requests.len());
    for (
        id,
        reference,
        _,
        _,
        status,
        rejection_reason,
        created_at,
        decided_at,
        linked_checkout_id,
        linked_checkout_reference,
    ) in requests
    {
        let items = request_items_value(pool, id).await?;
        values.push(json!({
            "id": id, "reference": reference, "status": status, "rejectionReason": rejection_reason,
            "createdAt": created_at, "decidedAt": decided_at, "linkedCheckoutId": linked_checkout_id,
            "linkedCheckoutReference": linked_checkout_reference, "items": items,
        }));
    }
    Ok(json!({ "requests": values }))
}

pub async fn admin_requests(pool: &PgPool) -> Result<serde_json::Value, AppError> {
    let requests: Vec<RequestSummaryRow> = sqlx::query_as(
        "SELECT r.id, r.reference, r.member_id, m.name, r.status::text, r.rejection_reason, r.created_at, r.decided_at, r.linked_checkout_id, ch.reference \
         FROM requests r JOIN members m ON m.id = r.member_id LEFT JOIN checkouts ch ON ch.id = r.linked_checkout_id \
         ORDER BY (r.status = 'PENDING') DESC, r.created_at DESC, r.id LIMIT 1000",
    )
    .fetch_all(pool)
    .await
    .map_err(db_error)?;
    let mut values = Vec::with_capacity(requests.len());
    for (
        id,
        reference,
        member_id,
        member_name,
        status,
        rejection_reason,
        created_at,
        decided_at,
        linked_checkout_id,
        linked_checkout_reference,
    ) in requests
    {
        let items = request_items_value(pool, id).await?;
        values.push(json!({
            "id": id, "reference": reference, "memberId": member_id, "memberName": member_name, "status": status,
            "rejectionReason": rejection_reason, "createdAt": created_at, "decidedAt": decided_at,
            "linkedCheckoutId": linked_checkout_id, "linkedCheckoutReference": linked_checkout_reference, "items": items,
        }));
    }
    Ok(json!({ "requests": values }))
}

async fn request_items_value(
    pool: &PgPool,
    request_id: Uuid,
) -> Result<Vec<serde_json::Value>, AppError> {
    let rows: Vec<(Uuid, String, String, i32)> = sqlx::query_as(
        "SELECT ri.component_id, c.name, c.unit, ri.quantity FROM request_items ri \
         JOIN components c ON c.id = ri.component_id WHERE ri.request_id = $1 ORDER BY c.name, ri.component_id",
    )
    .bind(request_id)
    .fetch_all(pool)
    .await
    .map_err(db_error)?;
    Ok(rows
        .into_iter()
        .map(|(component_id, component_name, unit, quantity)| {
            json!({ "componentId": component_id, "componentName": component_name, "unit": unit, "quantity": quantity })
        })
        .collect())
}

fn validate_lines(lines: &[RequestLineInput]) -> Result<(), AppError> {
    if lines.is_empty() {
        return Err(validation("Add at least one locked component"));
    }
    let mut ids = BTreeSet::new();
    for line in lines {
        if line.quantity < 1 {
            return Err(validation(
                "Request quantities must be positive whole numbers",
            ));
        }
        if !ids.insert(line.component_id) {
            return Err(validation("A component can appear only once in a request"));
        }
    }
    Ok(())
}

async fn write_audit(
    tx: &mut Transaction<'_, Postgres>,
    admin_id: Uuid,
    action: &str,
    target: &str,
    reason: Option<&str>,
    metadata: serde_json::Value,
) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO audit_logs (id, actor_type, actor_id, action, target, reason, metadata) \
         VALUES ($1, 'ADMIN', $2, $3, $4, $5, $6)",
    )
    .bind(Uuid::new_v4())
    .bind(admin_id.to_string())
    .bind(action)
    .bind(target)
    .bind(reason)
    .bind(metadata)
    .execute(&mut **tx)
    .await
    .map_err(db_error)?;
    Ok(())
}

fn request_reference() -> String {
    random_reference("REQ")
}

fn random_reference(prefix: &str) -> String {
    let suffix = rand::thread_rng()
        .sample_iter(&Alphanumeric)
        .take(10)
        .map(char::from)
        .map(|character| character.to_ascii_uppercase())
        .collect::<String>();
    format!("{prefix}-{suffix}")
}

fn validation(message: &str) -> AppError {
    AppError::new(StatusCode::BAD_REQUEST, "VALIDATION_ERROR", message)
}

fn not_found(message: &str) -> AppError {
    AppError::new(StatusCode::NOT_FOUND, "NOT_FOUND", message)
}

fn state_conflict(message: &str) -> AppError {
    AppError::new(StatusCode::CONFLICT, "STATE_CONFLICT", message)
}

fn overdue_block() -> AppError {
    AppError::new(
        StatusCode::CONFLICT,
        "OVERDUE_LOANS_BLOCK",
        "Resolve overdue loans before requesting locked components",
    )
}

fn stock_conflict() -> AppError {
    AppError::new(
        StatusCode::CONFLICT,
        "STOCK_CONFLICT",
        "The requested quantity is no longer available",
    )
}

fn db_error(_: impl std::fmt::Display) -> AppError {
    AppError::unavailable("Request operation could not be completed")
}
