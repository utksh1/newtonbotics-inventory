use axum::{
    Json, Router,
    extract::{Path, State, rejection::JsonRejection},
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
    routes::catalog,
    services::issues::{self, IssueDecisionInput, IssueReportInput},
};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RepairInput {
    component_id: Uuid,
    quantity: i32,
    note: String,
    idempotency_key: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DisposalInput {
    component_id: Uuid,
    quantity: i32,
    bucket: String,
    reason: String,
    idempotency_key: String,
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/issues", post(report_issue))
        .route("/api/me/issues", get(member_issue_list))
        .route("/api/admin/issues", get(admin_issue_list))
        .route("/api/admin/issues/{id}/status", post(update_issue_status))
        .route("/api/admin/repairs", post(record_repair))
        .route("/api/admin/disposals", post(record_disposal))
}

async fn report_issue(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Result<Json<IssueReportInput>, JsonRejection>,
) -> Result<Response, AppError> {
    let member_id = catalog::require_member_id(&headers, &state.pool, &state.redis).await?;
    let Json(input) = body.map_err(|_| validation("Invalid issue report"))?;
    let mut tx = state.pool.begin().await.map_err(db_error)?;
    let receipt = issues::report_issue(&mut tx, member_id, input).await?;
    tx.commit().await.map_err(db_error)?;
    invalidate_overview(&state).await?;
    Ok(no_store(
        (StatusCode::CREATED, Json(receipt)).into_response(),
    ))
}

async fn member_issue_list(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let member_id = match catalog::require_member_id(&headers, &state.pool, &state.redis).await {
        Ok(member_id) => member_id,
        Err(error) => return no_store(error.into_response()),
    };
    match issues::member_issues(&state.pool, member_id).await {
        Ok(value) => no_store((StatusCode::OK, Json(value)).into_response()),
        Err(error) => no_store(error.into_response()),
    }
}

async fn admin_issue_list(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let actor = match require_auth(&headers, &state.pool, &state.redis).await {
        Ok(actor) => actor,
        Err(error) => return no_store(error.into_response()),
    };
    if let Err(error) = require_role(&actor, Role::Admin) {
        return no_store(error.into_response());
    }
    match issues::admin_issues(&state.pool).await {
        Ok(value) => no_store((StatusCode::OK, Json(value)).into_response()),
        Err(error) => no_store(error.into_response()),
    }
}

async fn update_issue_status(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(issue_id): Path<Uuid>,
    body: Result<Json<IssueDecisionInput>, JsonRejection>,
) -> Result<Response, AppError> {
    let actor = require_auth(&headers, &state.pool, &state.redis).await?;
    require_role(&actor, Role::Admin)?;
    let Json(input) = body.map_err(|_| validation("Invalid issue decision"))?;
    let mut tx = state.pool.begin().await.map_err(db_error)?;
    let receipt = issues::update_issue_status(&mut tx, issue_id, actor.user_id, input).await?;
    tx.commit().await.map_err(db_error)?;
    invalidate_overview(&state).await?;
    Ok(no_store(Json(receipt).into_response()))
}

async fn record_repair(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Result<Json<RepairInput>, JsonRejection>,
) -> Result<Response, AppError> {
    let actor = require_auth(&headers, &state.pool, &state.redis).await?;
    require_role(&actor, Role::Admin)?;
    let Json(input) = body.map_err(|_| validation("Invalid repair request"))?;
    let mut tx = state.pool.begin().await.map_err(db_error)?;
    let balance = issues::record_repair(
        &mut tx,
        input.component_id,
        input.quantity,
        actor.user_id,
        &input.note,
        &input.idempotency_key,
    )
    .await?;
    tx.commit().await.map_err(db_error)?;
    invalidate_inventory(&state).await?;
    Ok(no_store(Json(balance).into_response()))
}

async fn record_disposal(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Result<Json<DisposalInput>, JsonRejection>,
) -> Result<Response, AppError> {
    let actor = require_auth(&headers, &state.pool, &state.redis).await?;
    require_role(&actor, Role::Admin)?;
    let Json(input) = body.map_err(|_| validation("Invalid disposal request"))?;
    let mut tx = state.pool.begin().await.map_err(db_error)?;
    let balance = issues::record_disposal(
        &mut tx,
        input.component_id,
        input.quantity,
        &input.bucket,
        actor.user_id,
        &input.reason,
        &input.idempotency_key,
    )
    .await?;
    tx.commit().await.map_err(db_error)?;
    invalidate_inventory(&state).await?;
    Ok(no_store(Json(balance).into_response()))
}

async fn invalidate_overview(state: &AppState) -> Result<(), AppError> {
    state
        .redis
        .cache_del("admin:overview")
        .await
        .map_err(|_| AppError::unavailable("Overview cache is unavailable"))?;
    Ok(())
}

async fn invalidate_inventory(state: &AppState) -> Result<(), AppError> {
    state
        .redis
        .cache_del("catalog")
        .await
        .map_err(|_| AppError::unavailable("Catalog cache is unavailable"))?;
    invalidate_overview(state).await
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
    AppError::unavailable("Issue operation could not be completed")
}
