use axum::{Router, body::Body, http::Request};
use http_body_util::BodyExt;
use newtonbotics_api::{AppState, build_router};
use redis::Client;
use serde_json::Value;
use sqlx::{
    PgPool,
    postgres::{PgConnectOptions, PgPoolOptions},
};
use std::str::FromStr;
use tower::ServiceExt;

pub struct TestApp {
    router: Router,
    pub pool: PgPool,
    admin_pool: PgPool,
    schema: String,
    redis: redis::aio::ConnectionManager,
    pub redis_prefix: String,
}

pub struct TestResponse {
    pub status: axum::http::StatusCode,
    pub json: Value,
}

pub async fn spawn_test_app() -> TestApp {
    let database_url = std::env::var("DATABASE_URL")
        .unwrap_or_else(|_| "postgres://newton:newton@127.0.0.1:5432/newtonbotics".into());
    let redis_url = std::env::var("REDIS_URL").unwrap_or_else(|_| "redis://127.0.0.1:6379".into());
    let admin_pool = PgPoolOptions::new()
        .max_connections(1)
        .connect(&database_url)
        .await
        .expect("PostgreSQL test service is available");
    let schema = format!("test_{}", uuid::Uuid::new_v4().simple());
    sqlx::query(&format!("CREATE SCHEMA \"{schema}\""))
        .execute(&admin_pool)
        .await
        .expect("isolated PostgreSQL test schema can be created");
    let options = PgConnectOptions::from_str(&database_url)
        .expect("PostgreSQL test URL is valid")
        .options([("search_path", schema.as_str())]);
    let pool = PgPoolOptions::new()
        .max_connections(2)
        .connect_with(options)
        .await
        .expect("isolated PostgreSQL test pool is available");
    let redis = Client::open(redis_url.as_str())
        .expect("Redis URL is valid")
        .get_connection_manager()
        .await
        .expect("Redis test service is available");
    let redis_prefix = format!("test:{}", uuid::Uuid::new_v4().simple());
    let router = build_router(AppState {
        pool: pool.clone(),
        redis: redis.clone(),
    });
    TestApp {
        router,
        pool,
        admin_pool,
        schema,
        redis,
        redis_prefix,
    }
}

impl TestApp {
    pub fn redis_key(&self, suffix: &str) -> String {
        format!("{}:{suffix}", self.redis_prefix)
    }

    pub async fn cleanup(self) -> Result<(), Box<dyn std::error::Error>> {
        let Self {
            router,
            pool,
            admin_pool,
            schema,
            mut redis,
            redis_prefix,
        } = self;
        drop(router);
        pool.close().await;
        let mut cursor = 0_u64;
        loop {
            let (next, keys): (u64, Vec<String>) = redis::cmd("SCAN")
                .arg(cursor)
                .arg("MATCH")
                .arg(format!("{redis_prefix}:*"))
                .arg("COUNT")
                .arg(100)
                .query_async(&mut redis)
                .await?;
            if !keys.is_empty() {
                redis::cmd("DEL")
                    .arg(keys)
                    .query_async::<()>(&mut redis)
                    .await?;
            }
            if next == 0 {
                break;
            }
            cursor = next;
        }
        sqlx::query(&format!("DROP SCHEMA IF EXISTS \"{schema}\" CASCADE"))
            .execute(&admin_pool)
            .await?;
        admin_pool.close().await;
        Ok(())
    }

    pub async fn get(&self, path: &str) -> TestResponse {
        let request = Request::builder()
            .method("GET")
            .uri(path)
            .body(Body::empty())
            .expect("test request is valid");
        let response = self
            .router
            .clone()
            .oneshot(request)
            .await
            .expect("router response is valid");
        let status = response.status();
        let body = response
            .into_body()
            .collect()
            .await
            .expect("response body can be collected")
            .to_bytes();
        let json = serde_json::from_slice(&body).unwrap_or(Value::Null);
        TestResponse { status, json }
    }
}
