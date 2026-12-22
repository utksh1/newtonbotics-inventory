use axum::{
    Router,
    body::Body,
    extract::{DefaultBodyLimit, Multipart, Path, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::Response,
    routing::{get, post},
};
use uuid::Uuid;

use crate::{
    AppState,
    auth::{
        rbac::{Role, require_role},
        sessions::require_auth,
    },
    error::AppError,
    services::{
        csv_export,
        history::{self, TransactionFilters},
        images,
    },
};

const MULTIPART_LIMIT: usize = images::MAX_IMAGE_BYTES + 64 * 1024;

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/api/admin/components/{id}/image",
            post(upload_image)
                .delete(delete_image)
                .layer(DefaultBodyLimit::max(MULTIPART_LIMIT)),
        )
        .route("/api/components/{id}/image", get(get_image))
        .route("/api/admin/export/inventory.csv", get(export_inventory))
        .route(
            "/api/admin/export/transactions.csv",
            get(export_transactions),
        )
        .route("/api/admin/export/overdue.csv", get(export_overdue))
}

async fn upload_image(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(component_id): Path<Uuid>,
    mut multipart: Multipart,
) -> Result<(StatusCode, axum::Json<images::ImageMeta>), AppError> {
    let actor = require_auth(&headers, &state.pool, &state.redis).await?;
    require_role(&actor, Role::Admin)?;
    let mut bytes = None;
    while let Some(field) = multipart.next_field().await.map_err(upload_error)? {
        if field.name() != Some("file") || bytes.is_some() {
            return Err(bad_image_request());
        }
        let field_bytes = field.bytes().await.map_err(upload_error)?;
        if field_bytes.len() > images::MAX_IMAGE_BYTES {
            return Err(AppError::new(
                StatusCode::PAYLOAD_TOO_LARGE,
                "IMAGE_TOO_LARGE",
                "Image must be 2 MB or smaller",
            ));
        }
        bytes = Some(field_bytes);
    }
    let bytes = bytes.ok_or_else(bad_image_request)?;
    let meta = images::validate_and_store_image(&state.pool, component_id, &bytes).await?;
    invalidate_catalog(&state).await;
    Ok((StatusCode::OK, axum::Json(meta)))
}

/// The catalog payload exposes `hasImage`; the write is already committed, so a cache
/// failure must not turn a successful change into an error (the entry expires on its own).
async fn invalidate_catalog(state: &AppState) {
    if state.redis.cache_del("catalog").await.is_err() {
        tracing::warn!("catalog cache could not be invalidated after an image change");
    }
}

fn upload_error(error: axum::extract::multipart::MultipartError) -> AppError {
    if error.status() == StatusCode::PAYLOAD_TOO_LARGE {
        return AppError::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            "IMAGE_TOO_LARGE",
            "Image must be 2 MB or smaller",
        );
    }
    bad_image_request()
}

async fn delete_image(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(component_id): Path<Uuid>,
) -> Result<StatusCode, AppError> {
    let actor = require_auth(&headers, &state.pool, &state.redis).await?;
    require_role(&actor, Role::Admin)?;
    let result = sqlx::query("DELETE FROM component_images WHERE component_id = $1")
        .bind(component_id)
        .execute(&state.pool)
        .await
        .map_err(|_| AppError::internal("Image could not be deleted"))?;
    if result.rows_affected() == 0 {
        return Err(AppError::new(
            StatusCode::NOT_FOUND,
            "NOT_FOUND",
            "Component image not found",
        ));
    }
    invalidate_catalog(&state).await;
    Ok(StatusCode::NO_CONTENT)
}

async fn get_image(
    State(state): State<AppState>,
    Path(component_id): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Response, AppError> {
    let row: Option<(String, Vec<u8>, String)> = sqlx::query_as(
        "SELECT mime_type, bytes, sha256 FROM component_images WHERE component_id = $1",
    )
    .bind(component_id)
    .fetch_optional(&state.pool)
    .await
    .map_err(|_| AppError::internal("Image could not be loaded"))?;
    let Some((mime_type, bytes, sha256)) = row else {
        return Err(AppError::new(
            StatusCode::NOT_FOUND,
            "NOT_FOUND",
            "Component image not found",
        ));
    };
    let etag = format!("\"{}\"", sha256.trim());
    let cache_control = HeaderValue::from_static("private, max-age=300");
    let etag_header = HeaderValue::from_str(&etag)
        .map_err(|_| AppError::internal("Image metadata is invalid"))?;
    let not_modified = headers
        .get(header::IF_NONE_MATCH)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| {
            value == "*" || value.split(',').any(|candidate| candidate.trim() == etag)
        });
    let status = if not_modified {
        StatusCode::NOT_MODIFIED
    } else {
        StatusCode::OK
    };
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, mime_type)
        .header(header::ETAG, etag_header)
        .header(header::CACHE_CONTROL, cache_control)
        .header("x-content-type-options", "nosniff")
        .body(if not_modified {
            Body::empty()
        } else {
            Body::from(bytes)
        })
        .map_err(|_| AppError::internal("Image response could not be built"))
}

async fn export_inventory(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Response, AppError> {
    authorize_admin(&headers, &state).await?;
    csv_response(csv_export::inventory(&state.pool).await?, "inventory.csv")
}

/// Same implementation as `/api/admin/transactions.csv`, so the spec'd export path and the
/// UI's filtered export can never drift apart (member, overdue flag, filters, one line ending).
async fn export_transactions(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(filters): Query<TransactionFilters>,
) -> Result<Response, AppError> {
    authorize_admin(&headers, &state).await?;
    csv_response(
        history::transactions_csv(&state.pool, filters).await?,
        "transactions.csv",
    )
}

async fn export_overdue(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Response, AppError> {
    authorize_admin(&headers, &state).await?;
    csv_response(csv_export::overdue(&state.pool).await?, "overdue.csv")
}

async fn authorize_admin(headers: &HeaderMap, state: &AppState) -> Result<(), AppError> {
    let actor = require_auth(headers, &state.pool, &state.redis).await?;
    require_role(&actor, Role::Admin)
}

fn csv_response(bytes: Vec<u8>, filename: &str) -> Result<Response, AppError> {
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "text/csv; charset=utf-8")
        .header(
            header::CONTENT_DISPOSITION,
            format!("attachment; filename=\"{filename}\""),
        )
        .body(Body::from(bytes))
        .map_err(|_| AppError::internal("CSV response could not be built"))
}

fn bad_image_request() -> AppError {
    AppError::new(
        StatusCode::BAD_REQUEST,
        "INVALID_IMAGE_UPLOAD",
        "Upload one image in the file field",
    )
}
