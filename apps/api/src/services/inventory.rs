use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::error::AppError;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InventoryBalance {
    pub component_id: Uuid,
    pub available: i32,
    pub borrowed: i32,
    pub damaged: i32,
    pub other_unavailable: i32,
    pub owned: i32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(
    tag = "mode",
    rename_all = "SCREAMING_SNAKE_CASE",
    rename_all_fields = "camelCase"
)]
pub enum StockAdjustmentInput {
    Receive {
        component_id: Uuid,
        quantity: i32,
        reason: String,
        idempotency_key: String,
    },
    Reclassify {
        component_id: Uuid,
        from_bucket: String,
        to_bucket: String,
        quantity: i32,
        reason: String,
        idempotency_key: String,
    },
    CountCorrection {
        component_id: Uuid,
        bucket: String,
        signed_delta: i32,
        reason: String,
        idempotency_key: String,
    },
    Repair {
        component_id: Uuid,
        quantity: i32,
        reason: String,
        idempotency_key: String,
    },
    Dispose {
        component_id: Uuid,
        quantity: i32,
        bucket: String,
        reason: String,
        idempotency_key: String,
    },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Bucket {
    Available,
    Damaged,
    OtherUnavailable,
}

impl Bucket {
    fn parse(value: &str) -> Result<Self, AppError> {
        match value {
            "available" => Ok(Self::Available),
            "damaged" => Ok(Self::Damaged),
            "other_unavailable" => Ok(Self::OtherUnavailable),
            _ => Err(validation(
                "Bucket must be available, damaged, or other_unavailable",
            )),
        }
    }

    fn delta(self, amount: i32) -> Deltas {
        match self {
            Self::Available => Deltas {
                available: amount,
                ..Deltas::default()
            },
            Self::Damaged => Deltas {
                damaged: amount,
                ..Deltas::default()
            },
            Self::OtherUnavailable => Deltas {
                other_unavailable: amount,
                ..Deltas::default()
            },
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Deltas {
    available: i32,
    borrowed: i32,
    damaged: i32,
    other_unavailable: i32,
    owned: i32,
}

pub async fn receive_stock(
    tx: &mut Transaction<'_, Postgres>,
    component_id: Uuid,
    quantity: i32,
    reason: &str,
    actor_id: Uuid,
) -> Result<InventoryBalance, AppError> {
    validate_quantity_and_reason(quantity, reason)?;
    apply(
        tx,
        component_id,
        Deltas {
            available: quantity,
            owned: quantity,
            ..Deltas::default()
        },
        "RECEIVE",
        "STOCK_RECEIVED",
        reason,
        actor_id,
    )
    .await
}

pub async fn adjust_stock(
    tx: &mut Transaction<'_, Postgres>,
    input: &StockAdjustmentInput,
    actor_id: Uuid,
) -> Result<InventoryBalance, AppError> {
    match input {
        StockAdjustmentInput::Receive {
            component_id,
            quantity,
            reason,
            ..
        } => receive_stock(tx, *component_id, *quantity, reason, actor_id).await,
        StockAdjustmentInput::Reclassify {
            component_id,
            from_bucket,
            to_bucket,
            quantity,
            reason,
            ..
        } => {
            validate_quantity_and_reason(*quantity, reason)?;
            let from = Bucket::parse(from_bucket)?;
            let to = Bucket::parse(to_bucket)?;
            if from == to {
                return Err(validation("Source and destination buckets must differ"));
            }
            let mut deltas = from.delta(-quantity);
            add_deltas(&mut deltas, to.delta(*quantity))?;
            apply(
                tx,
                *component_id,
                deltas,
                "RECLASSIFY",
                "STOCK_RECLASSIFIED",
                reason,
                actor_id,
            )
            .await
        }
        StockAdjustmentInput::CountCorrection {
            component_id,
            bucket,
            signed_delta,
            reason,
            ..
        } => {
            if *signed_delta == 0 {
                return Err(validation("Count correction must change the balance"));
            }
            validate_reason(reason)?;
            let mut deltas = Bucket::parse(bucket)?.delta(*signed_delta);
            deltas.owned = *signed_delta;
            apply(
                tx,
                *component_id,
                deltas,
                "COUNT_CORRECTION",
                "STOCK_COUNT_CORRECTED",
                reason,
                actor_id,
            )
            .await
        }
        StockAdjustmentInput::Repair {
            component_id,
            quantity,
            reason,
            ..
        } => {
            validate_quantity_and_reason(*quantity, reason)?;
            apply(
                tx,
                *component_id,
                Deltas {
                    available: *quantity,
                    damaged: -*quantity,
                    ..Deltas::default()
                },
                "REPAIR",
                "STOCK_REPAIRED",
                reason,
                actor_id,
            )
            .await
        }
        StockAdjustmentInput::Dispose {
            component_id,
            quantity,
            bucket,
            reason,
            ..
        } => {
            validate_quantity_and_reason(*quantity, reason)?;
            let bucket = match bucket.as_str() {
                "damaged" => Bucket::Damaged,
                "other_unavailable" => Bucket::OtherUnavailable,
                _ => {
                    return Err(validation(
                        "Disposal bucket must be damaged or other_unavailable",
                    ));
                }
            };
            let mut deltas = bucket.delta(-*quantity);
            deltas.owned = -*quantity;
            apply(
                tx,
                *component_id,
                deltas,
                "DISPOSAL",
                "STOCK_DISPOSED",
                reason,
                actor_id,
            )
            .await
        }
    }
}

async fn apply(
    tx: &mut Transaction<'_, Postgres>,
    component_id: Uuid,
    deltas: Deltas,
    movement_type: &str,
    audit_action: &str,
    reason: &str,
    actor_id: Uuid,
) -> Result<InventoryBalance, AppError> {
    validate_reason(reason)?;
    let activity: Option<(bool, bool)> = sqlx::query_as(
        "SELECT c.active, cat.active FROM components c \
         JOIN categories cat ON cat.id = c.category_id WHERE c.id = $1 \
         FOR SHARE OF c, cat",
    )
    .bind(component_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_error)?;
    let Some((component_active, category_active)) = activity else {
        return Err(not_found("Component stock balance not found"));
    };
    if !component_active || !category_active {
        return Err(state_conflict("Inactive components cannot be adjusted"));
    }
    let current = sqlx::query_as::<_, (i32, i32, i32, i32, i32)>(
        "SELECT available, borrowed, damaged, other_unavailable, owned \
         FROM inventory_balances WHERE component_id = $1 FOR UPDATE",
    )
    .bind(component_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_error)?
    .ok_or_else(|| not_found("Component stock balance not found"))?;
    let mut balance = InventoryBalance {
        component_id,
        available: current.0,
        borrowed: current.1,
        damaged: current.2,
        other_unavailable: current.3,
        owned: current.4,
    };
    let available = checked_bucket(balance.available, deltas.available)?;
    let borrowed = checked_bucket(balance.borrowed, deltas.borrowed)?;
    let damaged = checked_bucket(balance.damaged, deltas.damaged)?;
    let other_unavailable = checked_bucket(balance.other_unavailable, deltas.other_unavailable)?;
    let owned = checked_bucket(balance.owned, deltas.owned)?;
    if i64::from(owned)
        != i64::from(available)
            + i64::from(borrowed)
            + i64::from(damaged)
            + i64::from(other_unavailable)
    {
        return Err(AppError::new(
            StatusCode::CONFLICT,
            "STOCK_CONFLICT",
            "Adjustment would violate the inventory balance invariant",
        ));
    }
    balance.available = available;
    balance.borrowed = borrowed;
    balance.damaged = damaged;
    balance.other_unavailable = other_unavailable;
    balance.owned = owned;

    sqlx::query(
        "UPDATE inventory_balances SET available = $2, borrowed = $3, damaged = $4, \
         other_unavailable = $5, owned = $6 WHERE component_id = $1",
    )
    .bind(component_id)
    .bind(available)
    .bind(borrowed)
    .bind(damaged)
    .bind(other_unavailable)
    .bind(owned)
    .execute(&mut **tx)
    .await
    .map_err(db_error)?;
    sqlx::query(
        "INSERT INTO stock_movements (id, component_id, movement_type, available_delta, borrowed_delta, \
         damaged_delta, other_unavailable_delta, owned_delta, actor_type, actor_id, reason) \
         VALUES ($1, $2, $3::movement_type, $4, $5, $6, $7, $8, 'ADMIN', $9, $10)",
    )
    .bind(Uuid::new_v4())
    .bind(component_id)
    .bind(movement_type)
    .bind(deltas.available)
    .bind(deltas.borrowed)
    .bind(deltas.damaged)
    .bind(deltas.other_unavailable)
    .bind(deltas.owned)
    .bind(actor_id.to_string())
    .bind(reason.trim())
    .execute(&mut **tx)
    .await
    .map_err(db_error)?;
    sqlx::query(
        "INSERT INTO audit_logs (id, actor_type, actor_id, action, target, reason, metadata) \
         VALUES ($1, 'ADMIN', $2, $3, $4, $5, $6)",
    )
    .bind(Uuid::new_v4())
    .bind(actor_id.to_string())
    .bind(audit_action)
    .bind(format!("components:{component_id}"))
    .bind(reason.trim())
    .bind(json!({ "movementType": movement_type, "balance": balance }))
    .execute(&mut **tx)
    .await
    .map_err(db_error)?;
    Ok(balance)
}

fn checked_bucket(current: i32, delta: i32) -> Result<i32, AppError> {
    let result = current.checked_add(delta).ok_or_else(stock_conflict)?;
    if result < 0 {
        return Err(stock_conflict());
    }
    Ok(result)
}

fn add_deltas(target: &mut Deltas, other: Deltas) -> Result<(), AppError> {
    target.available = target
        .available
        .checked_add(other.available)
        .ok_or_else(stock_conflict)?;
    target.damaged = target
        .damaged
        .checked_add(other.damaged)
        .ok_or_else(stock_conflict)?;
    target.other_unavailable = target
        .other_unavailable
        .checked_add(other.other_unavailable)
        .ok_or_else(stock_conflict)?;
    target.owned = target
        .owned
        .checked_add(other.owned)
        .ok_or_else(stock_conflict)?;
    Ok(())
}

fn validate_quantity_and_reason(quantity: i32, reason: &str) -> Result<(), AppError> {
    if quantity <= 0 {
        return Err(validation("Quantity must be greater than zero"));
    }
    validate_reason(reason)
}

fn validate_reason(reason: &str) -> Result<(), AppError> {
    if reason.trim().is_empty() || reason.chars().count() > 500 {
        return Err(validation("Reason must be between 1 and 500 characters"));
    }
    Ok(())
}

fn stock_conflict() -> AppError {
    AppError::new(
        StatusCode::CONFLICT,
        "STOCK_CONFLICT",
        "Adjustment would make a stock bucket negative or exceed its supported range",
    )
}

fn validation(message: impl Into<String>) -> AppError {
    AppError::new(StatusCode::BAD_REQUEST, "VALIDATION_ERROR", message)
}

fn state_conflict(message: impl Into<String>) -> AppError {
    AppError::new(StatusCode::CONFLICT, "STATE_CONFLICT", message)
}

fn not_found(message: impl Into<String>) -> AppError {
    AppError::new(StatusCode::NOT_FOUND, "NOT_FOUND", message)
}

fn db_error(_: impl std::fmt::Display) -> AppError {
    AppError::unavailable("Database operation failed")
}
