use axum::{
    Json, Router,
    extract::{State, rejection::JsonRejection},
    http::StatusCode,
    routing::post,
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{AppState, auth::sessions::require_auth, error::AppError};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct OnboardingBody {
    name: String,
    student_id: String,
}

pub fn router() -> Router<AppState> {
    Router::new().route("/api/onboarding", post(submit))
}

async fn submit(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
    body: Result<Json<OnboardingBody>, JsonRejection>,
) -> Result<Json<Value>, AppError> {
    let Json(body) = body.map_err(|_| validation("Invalid request body"))?;
    let actor = require_auth(&headers, &state.pool, &state.redis).await?;
    let name = body.name.trim();
    let student_id = body.student_id.trim();
    if name.is_empty() || name.chars().count() > 120 {
        return Err(validation("Name must be between 1 and 120 characters"));
    }
    if student_id.is_empty() || student_id.chars().count() > 128 {
        return Err(validation(
            "Student ID must be between 1 and 128 characters",
        ));
    }

    let mut tx = state.pool.begin().await.map_err(db_error)?;
    let status: Option<String> = sqlx::query_scalar(
        "SELECT account_status::text FROM user_accounts WHERE id = $1 FOR UPDATE",
    )
    .bind(actor.user_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_error)?;
    match status.as_deref() {
        Some("ONBOARDING" | "REJECTED") => {}
        Some("PENDING_APPROVAL") => {
            return Err(AppError::new(
                StatusCode::CONFLICT,
                "STATE_CONFLICT",
                "This onboarding request is already waiting for approval",
            ));
        }
        _ => {
            return Err(AppError::new(
                StatusCode::FORBIDDEN,
                "FORBIDDEN",
                "This account cannot submit onboarding details",
            ));
        }
    }

    // A submitted student ID is evidence for an administrator to review. It never links
    // the account to a member row on its own.
    sqlx::query(
        "UPDATE user_accounts SET pending_name = $2, pending_student_id = $3, \
         rejection_reason = NULL, account_status = 'PENDING_APPROVAL', updated_at = now() \
         WHERE id = $1",
    )
    .bind(actor.user_id)
    .bind(name)
    .bind(student_id)
    .execute(&mut *tx)
    .await
    .map_err(db_error)?;
    tx.commit().await.map_err(db_error)?;
    // The overview shows the pending-signup count; the submission is already committed, so a
    // cache failure only means the count refreshes when the entry expires.
    if state.redis.cache_del("admin:overview").await.is_err() {
        tracing::warn!("admin overview cache could not be invalidated after onboarding");
    }
    Ok(Json(json!({ "accountStatus": "PENDING_APPROVAL" })))
}

fn validation(message: impl Into<String>) -> AppError {
    AppError::new(StatusCode::BAD_REQUEST, "VALIDATION_ERROR", message)
}

fn db_error(_: impl std::fmt::Display) -> AppError {
    AppError::unavailable("Database operation failed")
}
