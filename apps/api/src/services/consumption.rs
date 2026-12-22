use axum::http::StatusCode;
use chrono::{DateTime, Utc};
use rand::{Rng, distributions::Alphanumeric};
use serde::{Deserialize, Serialize};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::{
    error::AppError,
    services::{checkout, idempotency, members},
};

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ConsumptionInput {
    pub component_id: Uuid,
    pub quantity: i32,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ConsumptionReceipt {
    pub id: Uuid,
    pub reference: String,
    pub component_id: Uuid,
    pub component_name: String,
    pub quantity: i32,
    pub unit: String,
    pub created_at: DateTime<Utc>,
}

pub async fn record_consumption(
    tx: &mut Transaction<'_, Postgres>,
    member_id: Uuid,
    component_id: Uuid,
    quantity: i32,
    idempotency_key: &str,
) -> Result<ConsumptionReceipt, AppError> {
    let scope = format!("MEMBER:{member_id}:consumption");
    let input = ConsumptionInput {
        component_id,
        quantity,
    };
    if let Some((_, receipt)) =
        idempotency::replay::<ConsumptionReceipt>(tx, &scope, idempotency_key, &input).await?
    {
        return Ok(receipt);
    }
    members::require_active_member_locked(tx, member_id).await?;
    if quantity < 1 {
        return Err(validation(
            "Consumption quantity must be a positive whole number",
        ));
    }
    if checkout::has_overdue_loans(tx, member_id).await? {
        return Err(AppError::new(
            StatusCode::CONFLICT,
            "OVERDUE_LOANS_BLOCK",
            "Resolve overdue loans before recording a consumable take",
        ));
    }
    let component: Option<(bool, bool, String, Option<i32>, String, String)> = sqlx::query_as(
        "SELECT c.active, cat.active, c.tracking_mode::text, c.consumption_threshold, c.name, c.unit \
         FROM components c JOIN categories cat ON cat.id = c.category_id WHERE c.id = $1 FOR SHARE OF c, cat",
    )
    .bind(component_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_error)?;
    let Some((active, category_active, tracking_mode, threshold, component_name, unit)) = component
    else {
        return Err(not_found("Consumable component not found"));
    };
    if !active || !category_active || tracking_mode != "CONSUMABLE" {
        return Err(validation("Only active consumable components can be taken"));
    }
    let threshold = threshold.filter(|value| *value > 0).ok_or_else(|| {
        AppError::new(
            StatusCode::CONFLICT,
            "STATE_CONFLICT",
            "This consumable has no valid minimum take configured",
        )
    })?;
    if quantity < threshold {
        return Err(AppError::new(
            StatusCode::BAD_REQUEST,
            "BELOW_THRESHOLD",
            format!("Take at least {threshold} {unit}"),
        ));
    }
    let balance: Option<(i32, i32)> = sqlx::query_as(
        "SELECT available, owned FROM inventory_balances WHERE component_id = $1 FOR UPDATE",
    )
    .bind(component_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_error)?;
    let Some((available, owned)) = balance else {
        return Err(not_found("Inventory balance not found"));
    };
    if available < quantity || owned < quantity {
        return Err(AppError::new(
            StatusCode::CONFLICT,
            "STOCK_CONFLICT",
            "The requested consumable quantity is no longer available",
        ));
    }
    let id = Uuid::new_v4();
    let reference = consumption_reference();
    let created_at: DateTime<Utc> = sqlx::query_scalar(
        "INSERT INTO consumption_entries (id, reference, member_id, component_id, quantity, unit) \
         VALUES ($1, $2, $3, $4, $5, $6) RETURNING created_at",
    )
    .bind(id)
    .bind(&reference)
    .bind(member_id)
    .bind(component_id)
    .bind(quantity)
    .bind(&unit)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_error)?;
    sqlx::query(
        "UPDATE inventory_balances SET available = available - $2, owned = owned - $2 \
         WHERE component_id = $1 AND available >= $2 AND owned >= $2",
    )
    .bind(component_id)
    .bind(quantity)
    .execute(&mut **tx)
    .await
    .map_err(db_error)?;
    sqlx::query(
        "INSERT INTO stock_movements (id, component_id, movement_type, available_delta, owned_delta, source_type, source_id, actor_type, actor_id, reason) \
         VALUES ($1, $2, 'CONSUME', $3, $3, 'CONSUMPTION', $4, 'MEMBER', $5, $6)",
    )
    .bind(Uuid::new_v4())
    .bind(component_id)
    .bind(-quantity)
    .bind(id)
    .bind(member_id.to_string())
    .bind(format!("Consumable take {reference}"))
    .execute(&mut **tx)
    .await
    .map_err(db_error)?;
    let receipt = ConsumptionReceipt {
        id,
        reference,
        component_id,
        component_name,
        quantity,
        unit,
        created_at,
    };
    idempotency::store(
        tx,
        &scope,
        idempotency_key,
        &input,
        StatusCode::CREATED,
        &receipt,
    )
    .await?;
    Ok(receipt)
}

fn consumption_reference() -> String {
    let suffix = rand::thread_rng()
        .sample_iter(&Alphanumeric)
        .take(10)
        .map(char::from)
        .map(|character| character.to_ascii_uppercase())
        .collect::<String>();
    format!("CON-{suffix}")
}

fn validation(message: impl Into<String>) -> AppError {
    AppError::new(StatusCode::BAD_REQUEST, "VALIDATION_ERROR", message)
}

fn not_found(message: impl Into<String>) -> AppError {
    AppError::new(StatusCode::NOT_FOUND, "NOT_FOUND", message)
}

fn db_error(_: impl std::fmt::Display) -> AppError {
    AppError::unavailable("Consumption operation could not be completed")
}
