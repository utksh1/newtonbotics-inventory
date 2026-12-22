pub mod auth;
pub mod cache;
pub mod config;
pub mod db;
pub mod error;
pub mod mailer;
pub mod routes;
pub mod services;

use axum::{Json, Router, extract::State, middleware, routing::get};
use serde::Serialize;
use sqlx::PgPool;
use std::{sync::Arc, time::Duration};
use tower_http::{
    services::{ServeDir, ServeFile},
    trace::TraceLayer,
};

#[derive(Clone)]
pub struct AppState {
    pub config: config::Config,
    pub pool: PgPool,
    pub redis: cache::RedisStore,
    pub mailer: Arc<dyn mailer::Mailer>,
    pub google_oauth: Arc<dyn auth::oauth::GoogleOAuthClient>,
    pub webauthn: Arc<webauthn_rs::prelude::Webauthn>,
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
    tokio::time::timeout(Duration::from_secs(2), state.redis.ping())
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
        .merge(routes::auth::router())
        .merge(routes::onboarding::router())
        .merge(routes::admin_signups::router())
        .merge(routes::admin_dashboard::router())
        .merge(routes::admin_members::router())
        .merge(routes::admin_inventory::router())
        .merge(routes::media_exports::router())
        .with_state(state)
        .layer(middleware::from_fn(auth::csrf::csrf_guard))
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
