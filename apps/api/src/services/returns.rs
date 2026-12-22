use std::collections::{BTreeSet, HashMap};

use axum::http::StatusCode;
use chrono::{DateTime, Utc};
use rand::{Rng, distributions::Alphanumeric};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::{error::AppError, services::idempotency};

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ReturnLineInput {
    pub checkout_item_id: Uuid,
    pub working_quantity: i32,
    pub damaged_quantity: i32,
    pub note: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ReturnEntryReceipt {
    pub id: Uuid,
    pub reference: String,
    pub checkout_item_id: Uuid,
    pub status: String,
    pub working_quantity: i32,
    pub damaged_quantity: i32,
    pub accepted_working_quantity: Option<i32>,
    pub accepted_damaged_quantity: Option<i32>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ReturnReceipt {
    pub entries: Vec<ReturnEntryReceipt>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ReturnCondition {
    pub working_quantity: i32,
    pub damaged_quantity: i32,
    pub note: Option<String>,
}

type CheckoutItemRow = (Uuid, Uuid, Uuid, i32, i32, i32, i32);
type PendingReturnRow = (Uuid, Uuid, i32, i32);
type ReturnContextRow = (Uuid, Uuid, Uuid, String, String, String, String);
type BalanceRow = (Uuid, i32, i32, i32);

#[derive(Clone)]
struct ReturnContext {
    checkout_id: Uuid,
    member_id: Uuid,
    checkout_status: String,
    storage_type: String,
    component_name: String,
    unit: String,
}

#[derive(Clone)]
struct CheckoutItem {
    id: Uuid,
    component_id: Uuid,
    checked_out: i32,
    returned_working: i32,
    returned_damaged: i32,
    written_off: i32,
}

pub async fn record_open_return(
    tx: &mut Transaction<'_, Postgres>,
    member_id: Uuid,
    lines: Vec<ReturnLineInput>,
    idempotency_key: &str,
) -> Result<ReturnReceipt, AppError> {
    submit_return(tx, member_id, lines, idempotency_key, "OPEN", true).await
}

pub async fn submit_locked_return(
    tx: &mut Transaction<'_, Postgres>,
    member_id: Uuid,
    lines: Vec<ReturnLineInput>,
    idempotency_key: &str,
) -> Result<ReturnReceipt, AppError> {
    submit_return(tx, member_id, lines, idempotency_key, "LOCKED", false).await
}

async fn submit_return(
    tx: &mut Transaction<'_, Postgres>,
    member_id: Uuid,
    mut lines: Vec<ReturnLineInput>,
    idempotency_key: &str,
    expected_storage: &str,
    accept_immediately: bool,
) -> Result<ReturnReceipt, AppError> {
    let scope = format!("MEMBER:{member_id}:returns:{expected_storage}");
    let payload_lines = lines.clone();
    if let Some((_, receipt)) =
        idempotency::replay::<ReturnReceipt>(tx, &scope, idempotency_key, &payload_lines).await?
    {
        return Ok(receipt);
    }
    validate_lines(&lines)?;
    lines.sort_by_key(|line| line.checkout_item_id);
    let item_ids = lines
        .iter()
        .map(|line| line.checkout_item_id)
        .collect::<Vec<_>>();
    let items = lock_checkout_items(tx, &item_ids).await?;
    let contexts = load_contexts(tx, &items).await?;
    let pending = lock_pending_returns(tx, &item_ids).await?;
    let component_ids = items
        .iter()
        .map(|item| item.component_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let balances = lock_balances(tx, &component_ids).await?;
    for line in &lines {
        let item = item_by_id(&items, line.checkout_item_id)?;
        let context = context_by_id(&contexts, item.id)?;
        if context.member_id != member_id {
            return Err(not_found("Checkout item not found"));
        }
        ensure_return_quantity(item, line, &pending)?;
        if context.checkout_status != "OPEN" {
            return Err(return_state_conflict("Checkout is already closed"));
        }
        if context.storage_type != expected_storage {
            return Err(validation(if expected_storage == "OPEN" {
                "Open returns require open-shelf items"
            } else {
                "Locked returns require locked-cabinet items"
            }));
        }
    }

    let mut entries = Vec::with_capacity(lines.len());
    for line in lines {
        let item = item_by_id(&items, line.checkout_item_id)?;
        let context = context_by_id(&contexts, item.id)?;
        let return_id = Uuid::new_v4();
        let reference = return_reference();
        let status = if accept_immediately {
            "ACCEPTED"
        } else {
            "PENDING"
        };
        sqlx::query(
            "INSERT INTO return_entries (id, reference, checkout_item_id, working_quantity, damaged_quantity, accepted_working_quantity, accepted_damaged_quantity, status, note, submitted_by_actor, decided_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8::return_status, $9, $10, CASE WHEN $11 THEN now() END)",
        )
        .bind(return_id)
        .bind(&reference)
        .bind(item.id)
        .bind(line.working_quantity)
        .bind(line.damaged_quantity)
        .bind(accept_immediately.then_some(line.working_quantity))
        .bind(accept_immediately.then_some(line.damaged_quantity))
        .bind(status)
        .bind(line.note.as_deref().map(str::trim).filter(|note| !note.is_empty()))
        .bind(member_id.to_string())
        .bind(accept_immediately)
        .execute(&mut **tx)
        .await
        .map_err(db_error)?;

        if accept_immediately {
            apply_return_stock(
                tx,
                item,
                context,
                "MEMBER",
                member_id,
                line.working_quantity,
                line.damaged_quantity,
                &balances,
                return_id,
                line.note.as_deref(),
            )
            .await?;
            update_checkout_item_return(tx, item.id, line.working_quantity, line.damaged_quantity)
                .await?;
            maybe_close_checkout(tx, context.checkout_id).await?;
        }
        entries.push(ReturnEntryReceipt {
            id: return_id,
            reference,
            checkout_item_id: item.id,
            status: status.to_owned(),
            working_quantity: line.working_quantity,
            damaged_quantity: line.damaged_quantity,
            accepted_working_quantity: accept_immediately.then_some(line.working_quantity),
            accepted_damaged_quantity: accept_immediately.then_some(line.damaged_quantity),
        });
    }
    let receipt = ReturnReceipt { entries };
    idempotency::store(
        tx,
        &scope,
        idempotency_key,
        &payload_lines,
        StatusCode::CREATED,
        &receipt,
    )
    .await?;
    Ok(receipt)
}

pub async fn accept_locked_return(
    tx: &mut Transaction<'_, Postgres>,
    return_id: Uuid,
    admin_id: Uuid,
    admin_member_id: Option<Uuid>,
    condition: ReturnCondition,
    idempotency_key: &str,
) -> Result<ReturnEntryReceipt, AppError> {
    let scope = format!("ADMIN:{admin_id}:returns:{return_id}:accept");
    if let Some((_, receipt)) =
        idempotency::replay::<ReturnEntryReceipt>(tx, &scope, idempotency_key, &condition).await?
    {
        return Ok(receipt);
    }
    validate_condition(&condition)?;
    let checkout_item_id = return_item_id(tx, return_id).await?;
    let items = lock_checkout_items(tx, &[checkout_item_id]).await?;
    let pending = lock_pending_returns(tx, &[checkout_item_id]).await?;
    let contexts = load_contexts(tx, &items).await?;
    let item = item_by_id(&items, checkout_item_id)?;
    let context = context_by_id(&contexts, checkout_item_id)?;
    if context.storage_type != "LOCKED" {
        return Err(return_state_conflict(
            "Only locked returns require acceptance",
        ));
    }
    let Some((submitted_working, submitted_damaged)) = pending
        .iter()
        .find(|(id, _, _, _)| *id == return_id)
        .map(|(_, _, working, damaged)| (*working, *damaged))
    else {
        return Err(return_state_conflict("Return is no longer pending"));
    };
    // The admin records the physical condition, so units may move between the working
    // and damaged buckets; only the total is bounded by what the member submitted.
    if i64::from(condition.working_quantity) + i64::from(condition.damaged_quantity)
        > i64::from(submitted_working) + i64::from(submitted_damaged)
    {
        return Err(validation(
            "Accepted quantities cannot exceed the submitted total",
        ));
    }
    ensure_accepted_quantity(item, return_id, &condition, &pending)?;
    let balances = lock_balances(tx, &[item.component_id]).await?;
    let row: Option<(String, i32, i32, Uuid)> = sqlx::query_as(
        "SELECT reference, working_quantity, damaged_quantity, checkout_item_id \
         FROM return_entries WHERE id = $1 AND status = 'PENDING'",
    )
    .bind(return_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_error)?;
    let Some((reference, working_quantity, damaged_quantity, _)) = row else {
        return Err(return_state_conflict("Return is no longer pending"));
    };
    sqlx::query(
        "UPDATE return_entries SET status = 'ACCEPTED', accepted_working_quantity = $2, accepted_damaged_quantity = $3, \
         note = COALESCE(NULLIF(btrim($4), ''), note), decided_by_admin_id = $5, decided_at = now() \
         WHERE id = $1 AND status = 'PENDING'",
    )
    .bind(return_id)
    .bind(condition.working_quantity)
    .bind(condition.damaged_quantity)
    .bind(&condition.note)
    .bind(admin_id)
    .execute(&mut **tx)
    .await
    .map_err(db_error)?;
    apply_return_stock(
        tx,
        item,
        context,
        "ADMIN",
        admin_id,
        condition.working_quantity,
        condition.damaged_quantity,
        &balances,
        return_id,
        condition.note.as_deref(),
    )
    .await?;
    update_checkout_item_return(
        tx,
        checkout_item_id,
        condition.working_quantity,
        condition.damaged_quantity,
    )
    .await?;
    maybe_close_checkout(tx, context.checkout_id).await?;
    let audit_metadata = json!({
        "reference": reference,
        "memberId": context.member_id,
        "acceptedWorking": condition.working_quantity,
        "acceptedDamaged": condition.damaged_quantity,
    });
    write_audit(
        tx,
        admin_id,
        "RETURN_ACCEPTED",
        return_id,
        condition.note.as_deref(),
        audit_metadata.clone(),
    )
    .await?;
    if admin_member_id == Some(context.member_id) {
        write_audit(
            tx,
            admin_id,
            "RETURN_SELF_ACCEPTED",
            return_id,
            None,
            audit_metadata,
        )
        .await?;
    }
    let receipt = ReturnEntryReceipt {
        id: return_id,
        reference,
        checkout_item_id,
        status: "ACCEPTED".into(),
        working_quantity,
        damaged_quantity,
        accepted_working_quantity: Some(condition.working_quantity),
        accepted_damaged_quantity: Some(condition.damaged_quantity),
    };
    idempotency::store(
        tx,
        &scope,
        idempotency_key,
        &condition,
        StatusCode::OK,
        &receipt,
    )
    .await?;
    Ok(receipt)
}

pub async fn reject_locked_return(
    tx: &mut Transaction<'_, Postgres>,
    return_id: Uuid,
    admin_id: Uuid,
    reason: &str,
) -> Result<ReturnEntryReceipt, AppError> {
    let reason = reason.trim();
    if reason.is_empty() || reason.len() > 500 {
        return Err(validation(
            "Provide a rejection reason up to 500 characters",
        ));
    }
    let checkout_item_id = return_item_id(tx, return_id).await?;
    let items = lock_checkout_items(tx, &[checkout_item_id]).await?;
    let pending = lock_pending_returns(tx, &[checkout_item_id]).await?;
    let contexts = load_contexts(tx, &items).await?;
    let item = item_by_id(&items, checkout_item_id)?;
    let context = context_by_id(&contexts, checkout_item_id)?;
    if context.storage_type != "LOCKED" {
        return Err(return_state_conflict("Only locked returns can be rejected"));
    }
    lock_balances(tx, &[item.component_id]).await?;
    if !pending.iter().any(|(id, _, _, _)| *id == return_id) {
        return Err(return_state_conflict("Return is no longer pending"));
    }
    let row: Option<(String, i32, i32)> = sqlx::query_as(
        "UPDATE return_entries SET status = 'REJECTED', rejection_reason = $2, decided_by_admin_id = $3, decided_at = now() \
         WHERE id = $1 AND status = 'PENDING' RETURNING reference, working_quantity, damaged_quantity",
    )
    .bind(return_id)
    .bind(reason)
    .bind(admin_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_error)?;
    let Some((reference, working_quantity, damaged_quantity)) = row else {
        return Err(return_state_conflict("Return is no longer pending"));
    };
    write_audit(
        tx,
        admin_id,
        "RETURN_REJECTED",
        return_id,
        Some(reason),
        json!({ "reference": reference, "memberId": context.member_id }),
    )
    .await?;
    Ok(ReturnEntryReceipt {
        id: return_id,
        reference,
        checkout_item_id,
        status: "REJECTED".into(),
        working_quantity,
        damaged_quantity,
        accepted_working_quantity: None,
        accepted_damaged_quantity: None,
    })
}

pub async fn member_returns(pool: &PgPool, member_id: Uuid) -> Result<serde_json::Value, AppError> {
    let rows: Vec<(Uuid, String, Uuid, String, String, String, i32, i32, Option<i32>, Option<i32>, String, Option<String>, Option<String>, DateTime<Utc>)> = sqlx::query_as(
        "SELECT re.id, re.reference, ci.id, co.reference, c.name, c.storage_type::text, \
         re.working_quantity, re.damaged_quantity, re.accepted_working_quantity, re.accepted_damaged_quantity, \
         re.status::text, re.note, re.rejection_reason, re.created_at \
         FROM return_entries re JOIN checkout_items ci ON ci.id = re.checkout_item_id \
         JOIN checkouts co ON co.id = ci.checkout_id JOIN components c ON c.id = ci.component_id \
         WHERE co.member_id = $1 ORDER BY re.created_at DESC, re.id LIMIT 500",
    )
    .bind(member_id)
    .fetch_all(pool)
    .await
    .map_err(db_error)?;
    Ok(
        serde_json::json!({ "returns": rows.into_iter().map(|(id, reference, checkout_item_id, checkout_reference, component_name, storage_type, working_quantity, damaged_quantity, accepted_working_quantity, accepted_damaged_quantity, status, note, rejection_reason, created_at)| serde_json::json!({
        "id": id, "reference": reference, "checkoutItemId": checkout_item_id, "checkoutReference": checkout_reference,
        "componentName": component_name, "storageType": storage_type, "workingQuantity": working_quantity,
        "damagedQuantity": damaged_quantity, "acceptedWorkingQuantity": accepted_working_quantity,
        "acceptedDamagedQuantity": accepted_damaged_quantity, "status": status, "note": note,
        "rejectionReason": rejection_reason, "createdAt": created_at,
    })).collect::<Vec<_>>() }),
    )
}

pub async fn admin_returns(pool: &PgPool) -> Result<serde_json::Value, AppError> {
    let rows: Vec<(Uuid, String, Uuid, String, String, String, String, i32, i32, Option<i32>, Option<i32>, String, Option<String>, Option<String>, DateTime<Utc>)> = sqlx::query_as(
        "SELECT re.id, re.reference, ci.id, co.reference, m.name, m.student_id, c.name, \
         re.working_quantity, re.damaged_quantity, re.accepted_working_quantity, re.accepted_damaged_quantity, \
         re.status::text, re.note, re.rejection_reason, re.created_at \
         FROM return_entries re JOIN checkout_items ci ON ci.id = re.checkout_item_id \
         JOIN checkouts co ON co.id = ci.checkout_id JOIN members m ON m.id = co.member_id \
         JOIN components c ON c.id = ci.component_id ORDER BY (re.status = 'PENDING') DESC, re.created_at DESC, re.id LIMIT 1000",
    )
    .fetch_all(pool)
    .await
    .map_err(db_error)?;
    Ok(
        serde_json::json!({ "returns": rows.into_iter().map(|(id, reference, checkout_item_id, checkout_reference, member_name, student_id, component_name, working_quantity, damaged_quantity, accepted_working_quantity, accepted_damaged_quantity, status, note, rejection_reason, created_at)| serde_json::json!({
        "id": id, "reference": reference, "checkoutItemId": checkout_item_id, "checkoutReference": checkout_reference,
        "memberName": member_name, "studentId": student_id, "componentName": component_name,
        "workingQuantity": working_quantity, "damagedQuantity": damaged_quantity,
        "acceptedWorkingQuantity": accepted_working_quantity, "acceptedDamagedQuantity": accepted_damaged_quantity,
        "status": status, "note": note, "rejectionReason": rejection_reason, "createdAt": created_at,
    })).collect::<Vec<_>>() }),
    )
}

fn validate_lines(lines: &[ReturnLineInput]) -> Result<(), AppError> {
    if lines.is_empty() {
        return Err(validation("Add at least one return item"));
    }
    let mut ids = BTreeSet::new();
    for line in lines {
        if line.working_quantity < 0 || line.damaged_quantity < 0 {
            return Err(validation("Return quantities cannot be negative"));
        }
        if i64::from(line.working_quantity) + i64::from(line.damaged_quantity) == 0 {
            return Err(validation("Return at least one working or damaged item"));
        }
        if !ids.insert(line.checkout_item_id) {
            return Err(validation(
                "A checkout item can appear only once per return",
            ));
        }
    }
    Ok(())
}

fn validate_condition(condition: &ReturnCondition) -> Result<(), AppError> {
    if condition.working_quantity < 0 || condition.damaged_quantity < 0 {
        return Err(validation("Accepted quantities cannot be negative"));
    }
    if i64::from(condition.working_quantity) + i64::from(condition.damaged_quantity) == 0 {
        return Err(validation("Accept at least one working or damaged item"));
    }
    Ok(())
}

async fn lock_checkout_items(
    tx: &mut Transaction<'_, Postgres>,
    item_ids: &[Uuid],
) -> Result<Vec<CheckoutItem>, AppError> {
    let rows: Vec<CheckoutItemRow> = sqlx::query_as(
        "SELECT id, checkout_id, component_id, checked_out_quantity, returned_working_quantity, \
         returned_damaged_quantity, written_off_quantity FROM checkout_items \
         WHERE id = ANY($1) ORDER BY id FOR UPDATE",
    )
    .bind(item_ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_error)?;
    if rows.len() != item_ids.len() {
        return Err(not_found("Checkout item not found"));
    }
    Ok(rows
        .into_iter()
        .map(
            |(
                id,
                _checkout_id,
                component_id,
                checked_out,
                returned_working,
                returned_damaged,
                written_off,
            )| CheckoutItem {
                id,
                component_id,
                checked_out,
                returned_working,
                returned_damaged,
                written_off,
            },
        )
        .collect())
}

async fn lock_pending_returns(
    tx: &mut Transaction<'_, Postgres>,
    item_ids: &[Uuid],
) -> Result<Vec<PendingReturnRow>, AppError> {
    sqlx::query_as(
        "SELECT id, checkout_item_id, working_quantity, damaged_quantity FROM return_entries \
         WHERE checkout_item_id = ANY($1) AND status = 'PENDING' ORDER BY id FOR UPDATE",
    )
    .bind(item_ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_error)
}

async fn load_contexts(
    tx: &mut Transaction<'_, Postgres>,
    items: &[CheckoutItem],
) -> Result<HashMap<Uuid, ReturnContext>, AppError> {
    let checkout_ids = items.iter().map(|item| item.id).collect::<Vec<_>>();
    let rows: Vec<ReturnContextRow> = sqlx::query_as(
        "SELECT ci.id, ci.checkout_id, co.member_id, co.status::text, c.storage_type::text, c.name, c.unit \
         FROM checkout_items ci JOIN checkouts co ON co.id = ci.checkout_id \
         JOIN components c ON c.id = ci.component_id WHERE ci.id = ANY($1)",
    )
    .bind(&checkout_ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_error)?;
    Ok(rows
        .into_iter()
        .map(
            |(
                item_id,
                checkout_id,
                member_id,
                checkout_status,
                storage_type,
                component_name,
                unit,
            )| {
                (
                    item_id,
                    ReturnContext {
                        checkout_id,
                        member_id,
                        checkout_status,
                        storage_type,
                        component_name,
                        unit,
                    },
                )
            },
        )
        .collect())
}

async fn lock_balances(
    tx: &mut Transaction<'_, Postgres>,
    component_ids: &[Uuid],
) -> Result<HashMap<Uuid, (i32, i32, i32)>, AppError> {
    let rows: Vec<BalanceRow> = sqlx::query_as(
        "SELECT component_id, available, borrowed, owned FROM inventory_balances \
         WHERE component_id = ANY($1) ORDER BY component_id FOR UPDATE",
    )
    .bind(component_ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_error)?;
    if rows.len() != component_ids.len() {
        return Err(return_state_conflict("Inventory balance is unavailable"));
    }
    Ok(rows
        .into_iter()
        .map(|(component_id, available, borrowed, owned)| {
            (component_id, (available, borrowed, owned))
        })
        .collect())
}

async fn return_item_id(
    tx: &mut Transaction<'_, Postgres>,
    return_id: Uuid,
) -> Result<Uuid, AppError> {
    sqlx::query_scalar("SELECT checkout_item_id FROM return_entries WHERE id = $1")
        .bind(return_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_error)?
        .ok_or_else(|| not_found("Return entry not found"))
}

fn item_by_id(items: &[CheckoutItem], id: Uuid) -> Result<&CheckoutItem, AppError> {
    items
        .iter()
        .find(|item| item.id == id)
        .ok_or_else(|| not_found("Checkout item not found"))
}

fn context_by_id(
    contexts: &HashMap<Uuid, ReturnContext>,
    id: Uuid,
) -> Result<&ReturnContext, AppError> {
    contexts
        .get(&id)
        .ok_or_else(|| not_found("Checkout item not found"))
}

fn ensure_return_quantity(
    item: &CheckoutItem,
    line: &ReturnLineInput,
    pending: &[PendingReturnRow],
) -> Result<(), AppError> {
    let outstanding =
        item.checked_out - item.returned_working - item.returned_damaged - item.written_off;
    let pending_quantity = pending
        .iter()
        .filter(|(_, item_id, _, _)| *item_id == item.id)
        .map(|(_, _, working, damaged)| i64::from(*working) + i64::from(*damaged))
        .sum::<i64>();
    let requested = i64::from(line.working_quantity) + i64::from(line.damaged_quantity);
    if requested > i64::from(outstanding) - pending_quantity {
        return Err(return_exceeds_outstanding());
    }
    Ok(())
}

fn ensure_accepted_quantity(
    item: &CheckoutItem,
    return_id: Uuid,
    condition: &ReturnCondition,
    pending: &[PendingReturnRow],
) -> Result<(), AppError> {
    let outstanding =
        item.checked_out - item.returned_working - item.returned_damaged - item.written_off;
    let other_pending = pending
        .iter()
        .filter(|(id, item_id, _, _)| *id != return_id && *item_id == item.id)
        .map(|(_, _, working, damaged)| i64::from(*working) + i64::from(*damaged))
        .sum::<i64>();
    let accepted = i64::from(condition.working_quantity) + i64::from(condition.damaged_quantity);
    if accepted > i64::from(outstanding) - other_pending {
        return Err(return_exceeds_outstanding());
    }
    Ok(())
}

async fn apply_return_stock(
    tx: &mut Transaction<'_, Postgres>,
    item: &CheckoutItem,
    context: &ReturnContext,
    actor_type: &str,
    actor_id: Uuid,
    working_quantity: i32,
    damaged_quantity: i32,
    balances: &HashMap<Uuid, (i32, i32, i32)>,
    return_id: Uuid,
    note: Option<&str>,
) -> Result<(), AppError> {
    let member_id = context.member_id;
    let total = working_quantity + damaged_quantity;
    let Some((_available, borrowed, _owned)) = balances.get(&item.component_id) else {
        return Err(return_state_conflict("Inventory balance is unavailable"));
    };
    if *borrowed < total {
        return Err(return_state_conflict(
            "Borrowed balance is lower than the return",
        ));
    }
    let updated = sqlx::query(
        "UPDATE inventory_balances SET borrowed = borrowed - $2, available = available + $3, damaged = damaged + $4 \
         WHERE component_id = $1 AND borrowed >= $2",
    )
    .bind(item.component_id)
    .bind(total)
    .bind(working_quantity)
    .bind(damaged_quantity)
    .execute(&mut **tx)
    .await
    .map_err(db_error)?;
    if updated.rows_affected() != 1 {
        return Err(return_state_conflict(
            "Borrowed balance is lower than the return",
        ));
    }
    let movement: (i32, i32) = (-total, working_quantity);
    sqlx::query(
        "INSERT INTO stock_movements (id, component_id, movement_type, available_delta, borrowed_delta, damaged_delta, source_type, source_id, actor_type, actor_id, reason) \
         VALUES ($1, $2, 'RETURN', $3, $4, $5, 'RETURN', $6, $7, $8, $9)",
    )
    .bind(Uuid::new_v4())
    .bind(item.component_id)
    .bind(movement.1)
    .bind(movement.0)
    .bind(damaged_quantity)
    .bind(return_id)
    .bind(actor_type)
    .bind(actor_id.to_string())
    .bind(note.map(str::trim).filter(|text| !text.is_empty()).unwrap_or("Member return"))
    .execute(&mut **tx)
    .await
    .map_err(db_error)?;
    if damaged_quantity > 0 {
        let context_note = note.map(str::trim).filter(|text| !text.is_empty());
        let description = context_note
            .map(|text| format!("Damaged item returned: {text}"))
            .unwrap_or_else(|| "Item returned with damage".into());
        let description = format!(
            "{description} ({} {} of {})",
            damaged_quantity, context.unit, context.component_name
        );
        sqlx::query(
            "INSERT INTO issue_reports (id, component_id, member_id, checkout_item_id, description) VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(Uuid::new_v4())
        .bind(item.component_id)
        .bind(member_id)
        .bind(item.id)
        .bind(description)
        .execute(&mut **tx)
        .await
        .map_err(db_error)?;
    }
    Ok(())
}

async fn update_checkout_item_return(
    tx: &mut Transaction<'_, Postgres>,
    item_id: Uuid,
    working_quantity: i32,
    damaged_quantity: i32,
) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE checkout_items SET returned_working_quantity = returned_working_quantity + $2, \
         returned_damaged_quantity = returned_damaged_quantity + $3 WHERE id = $1",
    )
    .bind(item_id)
    .bind(working_quantity)
    .bind(damaged_quantity)
    .execute(&mut **tx)
    .await
    .map_err(db_error)?;
    Ok(())
}

pub(crate) async fn maybe_close_checkout(
    tx: &mut Transaction<'_, Postgres>,
    checkout_id: Uuid,
) -> Result<(), AppError> {
    sqlx::query("SELECT id FROM checkouts WHERE id = $1 FOR UPDATE")
        .bind(checkout_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_error)?;
    let has_outstanding: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM checkout_items WHERE checkout_id = $1 \
         AND checked_out_quantity > returned_working_quantity + returned_damaged_quantity + written_off_quantity)",
    )
    .bind(checkout_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_error)?;
    if !has_outstanding {
        sqlx::query("UPDATE checkouts SET status = 'CLOSED', closed_at = now() WHERE id = $1 AND status = 'OPEN'")
            .bind(checkout_id)
            .execute(&mut **tx)
            .await
            .map_err(db_error)?;
    }
    Ok(())
}

async fn write_audit(
    tx: &mut Transaction<'_, Postgres>,
    admin_id: Uuid,
    action: &str,
    return_id: Uuid,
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
    .bind(format!("returns:{return_id}"))
    .bind(reason.map(str::trim).filter(|value| !value.is_empty()))
    .bind(metadata)
    .execute(&mut **tx)
    .await
    .map_err(db_error)?;
    Ok(())
}

fn return_reference() -> String {
    let suffix = rand::thread_rng()
        .sample_iter(&Alphanumeric)
        .take(10)
        .map(char::from)
        .map(|character| character.to_ascii_uppercase())
        .collect::<String>();
    format!("RET-{suffix}")
}

fn validation(message: &str) -> AppError {
    AppError::new(StatusCode::BAD_REQUEST, "VALIDATION_ERROR", message)
}

fn not_found(message: &str) -> AppError {
    AppError::new(StatusCode::NOT_FOUND, "NOT_FOUND", message)
}

fn return_state_conflict(message: &str) -> AppError {
    AppError::new(StatusCode::CONFLICT, "STATE_CONFLICT", message)
}

fn return_exceeds_outstanding() -> AppError {
    AppError::new(
        StatusCode::CONFLICT,
        "RETURN_EXCEEDS_OUTSTANDING",
        "Return quantity exceeds the outstanding quantity not already pending",
    )
}

fn db_error(_: impl std::fmt::Display) -> AppError {
    AppError::unavailable("Return could not be completed")
}
