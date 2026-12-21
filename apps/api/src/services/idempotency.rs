use axum::http::StatusCode;
use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{Postgres, Transaction};

use crate::error::AppError;

pub async fn replay<T: DeserializeOwned>(
    tx: &mut Transaction<'_, Postgres>,
    scope: &str,
    key: &str,
    payload: &impl Serialize,
) -> Result<Option<(StatusCode, T)>, AppError> {
    validate_key(key)?;
    let payload_hash = payload_hash(payload)?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1 || ':' || $2, 0))")
        .bind(scope)
        .bind(key)
        .execute(&mut **tx)
        .await
        .map_err(db_error)?;
    let stored: Option<(String, i16, Value)> = sqlx::query_as(
        "SELECT payload_hash, status_code, response_json FROM idempotency_keys \
         WHERE scope = $1 AND key = $2 FOR UPDATE",
    )
    .bind(scope)
    .bind(key)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_error)?;
    let Some((stored_hash, status, response)) = stored else {
        return Ok(None);
    };
    if stored_hash != payload_hash {
        return Err(AppError::new(
            StatusCode::CONFLICT,
            "IDEMPOTENCY_CONFLICT",
            "This idempotency key was already used with a different payload",
        ));
    }
    let status = StatusCode::from_u16(u16::try_from(status).unwrap_or(500))
        .map_err(|_| AppError::internal("Stored idempotency response status is invalid"))?;
    let response = serde_json::from_value(response)
        .map_err(|_| AppError::internal("Stored idempotency response is invalid"))?;
    Ok(Some((status, response)))
}

pub async fn store<T: Serialize>(
    tx: &mut Transaction<'_, Postgres>,
    scope: &str,
    key: &str,
    payload: &impl Serialize,
    status: StatusCode,
    response: &T,
) -> Result<(), AppError> {
    let payload_hash = payload_hash(payload)?;
    let response = serde_json::to_value(response)
        .map_err(|_| AppError::internal("Mutation receipt could not be serialized"))?;
    sqlx::query(
        "INSERT INTO idempotency_keys (scope, key, payload_hash, status_code, response_json) \
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(scope)
    .bind(key)
    .bind(payload_hash)
    .bind(i16::try_from(status.as_u16()).unwrap_or(500))
    .bind(response)
    .execute(&mut **tx)
    .await
    .map_err(db_error)?;
    Ok(())
}

fn validate_key(key: &str) -> Result<(), AppError> {
    let key = key.trim();
    if key.is_empty() || key.trim() != key || key.len() > 128 || key.chars().any(char::is_control) {
        return Err(AppError::new(
            StatusCode::BAD_REQUEST,
            "VALIDATION_ERROR",
            "Idempotency key must contain 1 to 128 valid characters",
        ));
    }
    Ok(())
}

fn payload_hash(payload: &impl Serialize) -> Result<String, AppError> {
    let bytes = serde_json::to_vec(payload)
        .map_err(|_| AppError::internal("Mutation payload could not be serialized"))?;
    Ok(hex::encode(Sha256::digest(bytes)))
}

fn db_error(_: impl std::fmt::Display) -> AppError {
    AppError::unavailable("Database operation failed")
}
