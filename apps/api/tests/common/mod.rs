#![allow(dead_code)] // Shared fixture helpers are used by different integration-test binaries.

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
    newtonbotics_api::db::migrate_pool(&pool)
        .await
        .expect("isolated PostgreSQL test schema is migrated");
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
    pub async fn seed_member(
        &self,
        name: &str,
        student_id: &str,
        email: Option<&str>,
    ) -> uuid::Uuid {
        let id = uuid::Uuid::new_v4();
        sqlx::query("INSERT INTO members (id, name, student_id, email) VALUES ($1, $2, $3, $4)")
            .bind(id)
            .bind(name)
            .bind(student_id)
            .bind(email)
            .execute(&self.pool)
            .await
            .expect("member fixture can be inserted");
        id
    }

    pub async fn seed_category(&self, name: &str) -> uuid::Uuid {
        let id = uuid::Uuid::new_v4();
        sqlx::query("INSERT INTO categories (id, name) VALUES ($1, $2)")
            .bind(id)
            .bind(name)
            .execute(&self.pool)
            .await
            .expect("category fixture can be inserted");
        id
    }

    pub async fn seed_component(
        &self,
        category_id: uuid::Uuid,
        name: &str,
        tracking_mode: &str,
        storage_type: &str,
        low_stock_threshold: i32,
        consumption_threshold: Option<i32>,
    ) -> uuid::Uuid {
        let id = uuid::Uuid::new_v4();
        sqlx::query(
            "INSERT INTO components (id, category_id, name, description, location, unit, tracking_mode, storage_type, low_stock_threshold, consumption_threshold) \
             VALUES ($1, $2, $3, '', 'Cab A', 'pieces', $4::tracking_mode, $5::storage_type, $6, $7)",
        )
        .bind(id).bind(category_id).bind(name).bind(tracking_mode).bind(storage_type)
        .bind(low_stock_threshold).bind(consumption_threshold).execute(&self.pool).await
        .expect("component fixture can be inserted");
        id
    }

    pub async fn seed_admin_user(&self, email: &str, name: &str) -> uuid::Uuid {
        let id = uuid::Uuid::new_v4();
        sqlx::query(
            "INSERT INTO user_accounts (id, email, email_verified, name, role, account_status) \
             VALUES ($1, $2, true, $3, 'ADMIN', 'ACTIVE')",
        )
        .bind(id)
        .bind(email)
        .bind(name)
        .execute(&self.pool)
        .await
        .expect("admin fixture can be inserted");
        id
    }

    pub async fn seed_checkout(&self, member_id: uuid::Uuid) -> uuid::Uuid {
        let id = uuid::Uuid::new_v4();
        let reference = format!("CHK-{}", &id.simple().to_string()[..12]);
        sqlx::query(
            "INSERT INTO checkouts (id, reference, member_id, status, due_at) \
             VALUES ($1, $2, $3, 'OPEN', now() + interval '14 days')",
        )
        .bind(id)
        .bind(reference)
        .bind(member_id)
        .execute(&self.pool)
        .await
        .expect("checkout fixture can be inserted");
        id
    }

    pub async fn seed_component_with_stock(
        &self,
        category_id: uuid::Uuid,
        name: &str,
        quantity: i32,
    ) -> uuid::Uuid {
        let component_id = self
            .seed_component(category_id, name, "RETURNABLE", "OPEN", 0, None)
            .await;
        let mut tx = self.pool.begin().await.expect("fixture transaction begins");
        sqlx::query(
            "INSERT INTO inventory_balances (component_id, available, borrowed, damaged, other_unavailable, owned) \
             VALUES ($1, $2, 0, 0, 0, $2)",
        )
        .bind(component_id).bind(quantity).execute(&mut *tx).await
        .expect("stock balance fixture can be inserted");
        sqlx::query(
            "INSERT INTO stock_movements (id, component_id, movement_type, available_delta, borrowed_delta, damaged_delta, other_unavailable_delta, owned_delta, actor_type, actor_id, reason) \
             VALUES ($1, $2, 'RECEIVE', $3, 0, 0, 0, $3, 'TEST_FIXTURE', 'test', 'seeded test stock')",
        )
        .bind(uuid::Uuid::new_v4()).bind(component_id).bind(quantity).execute(&mut *tx).await
        .expect("stock receipt fixture can be journaled");
        tx.commit().await.expect("fixture transaction commits");
        component_id
    }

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
