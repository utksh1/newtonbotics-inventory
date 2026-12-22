use std::collections::BTreeSet;

use axum::http::StatusCode;
use chrono::{DateTime, Utc};
use rand::{Rng, distributions::Alphanumeric};
use serde::{Deserialize, Serialize};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::{
    error::AppError,
    services::{idempotency, members},
};

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CheckoutLineInput {
    pub component_id: Uuid,
    pub quantity: i32,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CheckoutReceiptLine {
    pub checkout_item_id: Uuid,
    pub component_id: Uuid,
    pub quantity: i32,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CheckoutReceipt {
    pub checkout_id: Uuid,
    pub reference: String,
    pub due_at: DateTime<Utc>,
    pub lines: Vec<CheckoutReceiptLine>,
}

type ComponentState = (Uuid, bool, String, String, bool);
type BalanceState = (Uuid, i32, i32, i32);

pub async fn has_overdue_loans(
    tx: &mut Transaction<'_, Postgres>,
    member_id: Uuid,
) -> Result<bool, AppError> {
    sqlx::query_scalar(
        "SELECT EXISTS (\
         SELECT 1 FROM checkout_items ci JOIN checkouts co ON co.id = ci.checkout_id \
         WHERE co.member_id = $1 AND co.status = 'OPEN' AND co.due_at < now() \
         AND ci.checked_out_quantity > ci.returned_working_quantity + ci.returned_damaged_quantity + ci.written_off_quantity\
         )",
    )
    .bind(member_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_error)
}

pub async fn create_checkout(
    tx: &mut Transaction<'_, Postgres>,
    member_id: Uuid,
    mut lines: Vec<CheckoutLineInput>,
    idempotency_key: &str,
) -> Result<CheckoutReceipt, AppError> {
    let scope = format!("MEMBER:{member_id}:checkouts");
    let payload_lines = lines.clone();
    if let Some((_, receipt)) =
        idempotency::replay::<CheckoutReceipt>(tx, &scope, idempotency_key, &lines).await?
    {
        return Ok(receipt);
    }

    members::require_active_member_locked(tx, member_id).await?;
    if lines.is_empty() {
        return Err(validation("Add at least one item to check out"));
    }
    if lines.iter().any(|line| line.quantity < 1) {
        return Err(validation(
            "Checkout quantities must be positive whole numbers",
        ));
    }
    let mut component_ids = BTreeSet::new();
    for line in &lines {
        if !component_ids.insert(line.component_id) {
            return Err(validation("A component can appear only once in a checkout"));
        }
    }
    if has_overdue_loans(tx, member_id).await? {
        return Err(AppError::new(
            StatusCode::CONFLICT,
            "OVERDUE_LOANS_BLOCK",
            "Return overdue items before starting another checkout",
        ));
    }

    let ids = component_ids.into_iter().collect::<Vec<_>>();
    let components: Vec<ComponentState> = sqlx::query_as(
        "SELECT c.id, c.active, c.tracking_mode::text, c.storage_type::text, cat.active \
         FROM components c JOIN categories cat ON cat.id = c.category_id \
         WHERE c.id = ANY($1) ORDER BY c.id FOR SHARE OF c, cat",
    )
    .bind(&ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_error)?;
    if components.len() != ids.len() {
        return Err(validation("One or more components are unavailable"));
    }
    if components
        .iter()
        .any(|(_, component_active, mode, storage, category_active)| {
            !component_active || !category_active || mode != "RETURNABLE" || storage != "OPEN"
        })
    {
        return Err(validation(
            "Open checkout supports active open-shelf returnable components only",
        ));
    }

    let balances: Vec<BalanceState> = sqlx::query_as(
        "SELECT component_id, available, borrowed, owned FROM inventory_balances \
         WHERE component_id = ANY($1) ORDER BY component_id FOR UPDATE",
    )
    .bind(&ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_error)?;
    if balances.len() != ids.len() {
        return Err(stock_conflict());
    }
    let available_by_component = balances
        .into_iter()
        .map(|(component_id, available, _borrowed, _owned)| (component_id, available))
        .collect::<std::collections::HashMap<_, _>>();
    for line in &lines {
        if available_by_component
            .get(&line.component_id)
            .is_none_or(|available| *available < line.quantity)
        {
            return Err(stock_conflict());
        }
    }

    lines.sort_by_key(|line| line.component_id);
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
    let reference = checkout_reference();
    let (checkout_id, reference, due_at): (Uuid, String, DateTime<Utc>) = sqlx::query_as(
        "INSERT INTO checkouts (id, reference, member_id, status, due_at) \
         VALUES ($1, $2, $3, 'OPEN', now() + ($4 * interval '1 day')) \
         RETURNING id, reference, due_at",
    )
    .bind(checkout_id)
    .bind(reference)
    .bind(member_id)
    .bind(loan_days)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_error)?;

    let mut receipt_lines = Vec::with_capacity(lines.len());
    for line in lines {
        let checkout_item_id = Uuid::new_v4();
        let updated = sqlx::query(
            "UPDATE inventory_balances SET available = available - $2, borrowed = borrowed + $2 \
             WHERE component_id = $1 AND available >= $2",
        )
        .bind(line.component_id)
        .bind(line.quantity)
        .execute(&mut **tx)
        .await
        .map_err(db_error)?;
        if updated.rows_affected() != 1 {
            return Err(stock_conflict());
        }
        sqlx::query(
            "INSERT INTO checkout_items (id, checkout_id, component_id, checked_out_quantity) \
             VALUES ($1, $2, $3, $4)",
        )
        .bind(checkout_item_id)
        .bind(checkout_id)
        .bind(line.component_id)
        .bind(line.quantity)
        .execute(&mut **tx)
        .await
        .map_err(db_error)?;
        sqlx::query(
            "INSERT INTO stock_movements (id, component_id, movement_type, available_delta, borrowed_delta, source_type, source_id, actor_type, actor_id, reason) \
             VALUES ($1, $2, 'CHECKOUT', $3, $4, 'CHECKOUT', $5, 'MEMBER', $6, 'Open shelf checkout')",
        )
        .bind(Uuid::new_v4())
        .bind(line.component_id)
        .bind(-line.quantity)
        .bind(line.quantity)
        .bind(checkout_id)
        .bind(member_id.to_string())
        .execute(&mut **tx)
        .await
        .map_err(db_error)?;
        receipt_lines.push(CheckoutReceiptLine {
            checkout_item_id,
            component_id: line.component_id,
            quantity: line.quantity,
        });
    }

    let receipt = CheckoutReceipt {
        checkout_id,
        reference,
        due_at,
        lines: receipt_lines,
    };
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

fn checkout_reference() -> String {
    let suffix = rand::thread_rng()
        .sample_iter(&Alphanumeric)
        .take(10)
        .map(char::from)
        .map(|character| character.to_ascii_uppercase())
        .collect::<String>();
    format!("CHK-{suffix}")
}

fn validation(message: &str) -> AppError {
    AppError::new(StatusCode::BAD_REQUEST, "VALIDATION_ERROR", message)
}

fn stock_conflict() -> AppError {
    AppError::new(
        StatusCode::CONFLICT,
        "STOCK_CONFLICT",
        "Requested quantity is no longer available",
    )
}

fn db_error(_: impl std::fmt::Display) -> AppError {
    AppError::unavailable("Checkout could not be completed")
}
