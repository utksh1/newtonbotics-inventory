pub mod config;
pub mod db;
pub mod error;

use axum::{Json, Router, extract::State, routing::get};
use redis::aio::ConnectionManager;
use serde::Serialize;
use sqlx::PgPool;
use std::time::Duration;
use tower_http::{
    services::{ServeDir, ServeFile},
    trace::TraceLayer,
};

#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub redis: ConnectionManager,
}

#[derive(Serialize)]
struct HealthResponse {
    status: &'static str,
    db: &'static str,
    redis: &'static str,
}

async fn health(State(state): State<AppState>) -> Result<Json<HealthResponse>, error::AppError> {
    tokio::time::timeout(
        Duration::from_secs(2),
        sqlx::query("SELECT 1").execute(&state.pool),
    )
    .await
    .map_err(|_| error::AppError::unavailable("PostgreSQL health check timed out"))?
    .map_err(|_| error::AppError::unavailable("PostgreSQL health check failed"))?;
    let mut connection = state.redis.clone();
    tokio::time::timeout(
        Duration::from_secs(2),
        redis::cmd("PING").query_async::<String>(&mut connection),
    )
    .await
    .map_err(|_| error::AppError::unavailable("Redis health check timed out"))?
    .map_err(|_| error::AppError::unavailable("Redis health check failed"))?;
    Ok(Json(HealthResponse {
        status: "ok",
        db: "ok",
        redis: "ok",
    }))
}

pub fn build_router(state: AppState) -> Router {
    let api = Router::new()
        .route("/api/health", get(health))
        .with_state(state)
        .layer(TraceLayer::new_for_http());
    let dist = std::path::Path::new("apps/web/dist");
    if dist.join("index.html").is_file() {
        api.fallback_service(
            ServeDir::new(dist).not_found_service(ServeFile::new(dist.join("index.html"))),
        )
    } else {
        api
    }
}
