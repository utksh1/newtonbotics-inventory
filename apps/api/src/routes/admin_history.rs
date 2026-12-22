use axum::{
    Json, Router,
    extract::{Path, Query, State, rejection::JsonRejection},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::Deserialize;
use uuid::Uuid;

use crate::{
    AppState,
    auth::{
        rbac::{Role, require_role},
        sessions::require_auth,
    },
    error::AppError,
    services::history::{self, TransactionFilters, WriteOffInput},
};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct OverdueNoteInput {
    member_id: Uuid,
    note: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WriteOffBody {
    quantity: i32,
    reason: String,
    idempotency_key: String,
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/admin/transactions", get(list_transactions))
        .route("/api/admin/transactions.csv", get(export_transactions))
        .route(
            "/api/admin/reconciliation/{component_id}",
            get(reconcile_component),
        )
        .route("/api/admin/overdue", get(list_overdue))
        .route("/api/admin/overdue/notes", post(add_overdue_note))
        .route(
            "/api/admin/checkouts/{checkout_item_id}/write-off",
            post(write_off_loan),
        )
}

async fn list_transactions(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(filters): Query<TransactionFilters>,
) -> Response {
    if let Err(error) = require_admin(&state, &headers).await {
        return no_store(error.into_response());
    }
    match history::list_transactions(&state.pool, &filters).await {
        Ok(value) => no_store((StatusCode::OK, Json(value)).into_response()),
        Err(error) => no_store(error.into_response()),
    }
}

async fn export_transactions(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(filters): Query<TransactionFilters>,
) -> Response {
    if let Err(error) = require_admin(&state, &headers).await {
        return no_store(error.into_response());
    }
    match history::transactions_csv(&state.pool, filters).await {
        Ok(bytes) => {
            let mut response = (StatusCode::OK, bytes).into_response();
            response.headers_mut().insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("text/csv; charset=utf-8"),
            );
            response.headers_mut().insert(
                header::CONTENT_DISPOSITION,
                HeaderValue::from_static("attachment; filename=transactions.csv"),
            );
            no_store(response)
        }
        Err(error) => no_store(error.into_response()),
    }
}

async fn reconcile_component(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(component_id): Path<Uuid>,
) -> Response {
    if let Err(error) = require_admin(&state, &headers).await {
        return no_store(error.into_response());
    }
    match history::reconcile_component(&state.pool, component_id).await {
        Ok(value) => no_store((StatusCode::OK, Json(value)).into_response()),
        Err(error) => no_store(error.into_response()),
    }
}

async fn list_overdue(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(error) = require_admin(&state, &headers).await {
        return no_store(error.into_response());
    }
    match history::list_overdue(&state.pool).await {
        Ok(value) => no_store((StatusCode::OK, Json(value)).into_response()),
        Err(error) => no_store(error.into_response()),
    }
}

async fn add_overdue_note(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Result<Json<OverdueNoteInput>, JsonRejection>,
) -> Result<Response, AppError> {
    let actor = require_admin(&state, &headers).await?;
    let Json(input) = body.map_err(|_| validation("Invalid overdue contact note"))?;
    let mut tx = state.pool.begin().await.map_err(db_error)?;
    let receipt =
        history::add_overdue_contact_note(&mut tx, input.member_id, actor.user_id, &input.note)
            .await?;
    tx.commit().await.map_err(db_error)?;
    state
        .redis
        .cache_del("admin:overview")
        .await
        .map_err(|_| AppError::unavailable("Overview cache is unavailable"))?;
    Ok(no_store(
        (StatusCode::CREATED, Json(receipt)).into_response(),
    ))
}

async fn write_off_loan(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(checkout_item_id): Path<Uuid>,
    body: Result<Json<WriteOffBody>, JsonRejection>,
) -> Result<Response, AppError> {
    let actor = require_admin(&state, &headers).await?;
    let Json(input) = body.map_err(|_| validation("Invalid loan write-off"))?;
    let write_off = WriteOffInput {
        quantity: input.quantity,
        reason: input.reason,
    };
    let mut tx = state.pool.begin().await.map_err(db_error)?;
    let receipt = history::write_off_loan(
        &mut tx,
        checkout_item_id,
        write_off,
        &input.idempotency_key,
        actor.user_id,
    )
    .await?;
    tx.commit().await.map_err(db_error)?;
    // Write-offs lower borrowed and owned, which the catalog also exposes.
    for key in ["admin:overview", "catalog"] {
        state
            .redis
            .cache_del(key)
            .await
            .map_err(|_| AppError::unavailable("Cache store is unavailable"))?;
    }
    Ok(no_store(Json(receipt).into_response()))
}

async fn require_admin(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<crate::auth::sessions::AuthActor, AppError> {
    let actor = require_auth(headers, &state.pool, &state.redis).await?;
    require_role(&actor, Role::Admin)?;
    Ok(actor)
}

fn no_store(mut response: Response) -> Response {
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

fn validation(message: &str) -> AppError {
    AppError::new(StatusCode::BAD_REQUEST, "VALIDATION_ERROR", message)
}

fn db_error(_: impl std::fmt::Display) -> AppError {
    AppError::unavailable("History operation could not be completed")
}
