use axum::{
    Json, Router,
    extract::{Path, State, rejection::JsonRejection},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::{
    AppState,
    auth::{
        kiosk::cookie_token,
        rbac::{Role, require_role},
        sessions::require_auth,
        tokens::{generate_opaque_token, hash_token},
    },
    error::AppError,
};

#[derive(Deserialize)]
struct DeviceBody {
    label: String,
}

type DeviceRow = (
    Uuid,
    String,
    DateTime<Utc>,
    Option<DateTime<Utc>>,
    Option<DateTime<Utc>>,
);

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/api/admin/kiosk-devices",
            get(list_devices).post(authorize_device),
        )
        .route(
            "/api/admin/kiosk-devices/{id}",
            axum::routing::delete(revoke_device),
        )
}

async fn list_devices(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, AppError> {
    let actor = require_auth(&headers, &state.pool, &state.redis).await?;
    require_role(&actor, Role::Admin)?;
    let rows: Vec<DeviceRow> = sqlx::query_as(
        "SELECT id, label, created_at, last_seen_at, revoked_at FROM kiosk_devices ORDER BY created_at DESC, id LIMIT 1000",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(db_error)?;
    Ok(Json(
        json!({ "devices": rows.into_iter().map(|(id, label, created_at, last_seen_at, revoked_at)| json!({
        "id": id,
        "label": label,
        "createdAt": created_at,
        "lastSeenAt": last_seen_at,
        "revokedAt": revoked_at,
        "active": revoked_at.is_none(),
    })).collect::<Vec<_>>() }),
    ))
}

async fn authorize_device(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Result<Json<DeviceBody>, JsonRejection>,
) -> Response {
    let Json(body) = match body {
        Ok(body) => body,
        Err(_) => return validation("Invalid request body").into_response(),
    };
    let actor = match require_auth(&headers, &state.pool, &state.redis).await {
        Ok(actor) => actor,
        Err(error) => return error.into_response(),
    };
    if let Err(error) = require_role(&actor, Role::Admin) {
        return error.into_response();
    }
    let label = body.label.trim();
    if label.is_empty() || label.chars().count() > 120 || label.chars().any(char::is_control) {
        return validation("Device label must contain 1 to 120 valid characters").into_response();
    }
    let (raw_token, token_hash) = generate_opaque_token();
    let device_id = Uuid::new_v4();
    let mut tx = match state.pool.begin().await {
        Ok(tx) => tx,
        Err(error) => return db_error(error).into_response(),
    };
    if let Err(error) = sqlx::query(
        "INSERT INTO kiosk_devices (id, label, token_hash, authorized_by_admin_id) VALUES ($1, $2, $3, $4)",
    )
    .bind(device_id)
    .bind(label)
    .bind(token_hash)
    .bind(actor.user_id)
    .execute(&mut *tx)
    .await
    {
        return db_error(error).into_response();
    }
    if let Err(error) = write_audit(
        &mut tx,
        actor.user_id,
        "KIOSK_DEVICE_AUTHORIZED",
        device_id,
        json!({ "label": label }),
    )
    .await
    {
        return error.into_response();
    }
    if let Err(error) = tx.commit().await {
        return db_error(error).into_response();
    }
    let secure = if state.config.app_env == "production" {
        "; Secure"
    } else {
        ""
    };
    let cookie = format!(
        "nb_kiosk_device={raw_token}; Path=/; HttpOnly; SameSite=Strict; Max-Age=31536000{secure}"
    );
    response_with_cookie(
        StatusCode::CREATED,
        json!({ "id": device_id, "label": label }),
        cookie,
    )
}

async fn revoke_device(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(device_id): Path<Uuid>,
) -> Response {
    let actor = match require_auth(&headers, &state.pool, &state.redis).await {
        Ok(actor) => actor,
        Err(error) => return error.into_response(),
    };
    if let Err(error) = require_role(&actor, Role::Admin) {
        return error.into_response();
    }
    let mut tx = match state.pool.begin().await {
        Ok(tx) => tx,
        Err(error) => return db_error(error).into_response(),
    };
    let stored_hash: Option<String> = match sqlx::query_scalar(
        "UPDATE kiosk_devices SET revoked_at = COALESCE(revoked_at, now()) WHERE id = $1 RETURNING token_hash",
    )
    .bind(device_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(hash) => hash,
        Err(error) => return db_error(error).into_response(),
    };
    let Some(stored_hash) = stored_hash else {
        return not_found("Kiosk device not found").into_response();
    };
    if let Err(error) = write_audit(
        &mut tx,
        actor.user_id,
        "KIOSK_DEVICE_REVOKED",
        device_id,
        json!({}),
    )
    .await
    {
        return error.into_response();
    }
    if let Err(error) = tx.commit().await {
        return db_error(error).into_response();
    }
    let mut response = StatusCode::NO_CONTENT.into_response();
    if cookie_token(&headers, "nb_kiosk_device").is_some_and(|raw| hash_token(&raw) == stored_hash)
    {
        if let Ok(cookie) = HeaderValue::from_str(&clear_device_cookie(&state)) {
            response.headers_mut().append(header::SET_COOKIE, cookie);
        }
    }
    response
}

fn response_with_cookie(status: StatusCode, body: Value, cookie: String) -> Response {
    let mut response = (status, Json(body)).into_response();
    if let Ok(cookie) = HeaderValue::from_str(&cookie) {
        response.headers_mut().append(header::SET_COOKIE, cookie);
    }
    response
}

fn clear_device_cookie(state: &AppState) -> String {
    let secure = if state.config.app_env == "production" {
        "; Secure"
    } else {
        ""
    };
    format!("nb_kiosk_device=; Path=/; HttpOnly; SameSite=Strict; Max-Age=0{secure}")
}

async fn write_audit(
    tx: &mut Transaction<'_, Postgres>,
    actor_id: Uuid,
    action: &str,
    device_id: Uuid,
    metadata: Value,
) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO audit_logs (id, actor_type, actor_id, action, target, metadata) VALUES ($1, 'ADMIN', $2, $3, $4, $5)",
    )
    .bind(Uuid::new_v4())
    .bind(actor_id.to_string())
    .bind(action)
    .bind(format!("kiosk_devices:{device_id}"))
    .bind(metadata)
    .execute(&mut **tx)
    .await
    .map_err(db_error)?;
    Ok(())
}

fn validation(message: &str) -> AppError {
    AppError::new(StatusCode::BAD_REQUEST, "VALIDATION_ERROR", message)
}

fn not_found(message: &str) -> AppError {
    AppError::new(StatusCode::NOT_FOUND, "NOT_FOUND", message)
}

fn db_error(_: impl std::fmt::Display) -> AppError {
    AppError::unavailable("Database is unavailable")
}
