use axum::{http::HeaderMap, http::StatusCode};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{cache::RedisStore, error::AppError};

use super::{
    sessions::{AuthActor, require_active_auth, require_auth},
    tokens::{generate_opaque_token, hash_token},
};

#[derive(Clone, Debug)]
pub struct KioskDeviceActor {
    pub device_id: Uuid,
    pub label: String,
}

#[derive(Clone, Debug)]
pub struct PhysicalCustodyActor {
    pub member_id: Uuid,
    pub name: String,
    pub student_id: String,
    pub device_id: Uuid,
    pub via_kiosk_tap: bool,
}

pub fn cookie_token(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get_all(axum::http::header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|header| header.split(';'))
        .map(str::trim)
        .find_map(|cookie| {
            cookie
                .strip_prefix(&format!("{name}="))
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
        })
}

pub async fn require_kiosk_device(
    headers: &HeaderMap,
    pool: &PgPool,
) -> Result<KioskDeviceActor, AppError> {
    let Some(raw_token) = cookie_token(headers, "nb_kiosk_device") else {
        return Err(kiosk_required());
    };
    let token_hash = hash_token(&raw_token);
    let device: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT id, label FROM kiosk_devices WHERE token_hash = $1 AND revoked_at IS NULL",
    )
    .bind(token_hash)
    .fetch_optional(pool)
    .await
    .map_err(db_error)?;
    let Some((device_id, label)) = device else {
        return Err(kiosk_required());
    };
    sqlx::query("UPDATE kiosk_devices SET last_seen_at = now() WHERE id = $1")
        .bind(device_id)
        .execute(pool)
        .await
        .map_err(db_error)?;
    Ok(KioskDeviceActor { device_id, label })
}

pub async fn require_physical_custody_actor(
    headers: &HeaderMap,
    pool: &PgPool,
    redis: &RedisStore,
) -> Result<PhysicalCustodyActor, AppError> {
    let device = require_kiosk_device(headers, pool).await?;
    if let Some(raw_token) = cookie_token(headers, "nb_kiosk") {
        let token_hash = hash_token(&raw_token);
        let kiosk = redis
            .get_kiosk_session(&token_hash)
            .await
            .map_err(|_| AppError::unavailable("Kiosk session store is unavailable"))?;
        if let Some(kiosk) = kiosk.filter(|kiosk| kiosk.device_id == device.device_id) {
            if let Some((name, student_id)) = active_member(pool, kiosk.member_id).await? {
                let ttl = kiosk_timeout(pool).await?;
                redis
                    .put_kiosk_session(&token_hash, kiosk.clone(), ttl)
                    .await
                    .map_err(|_| AppError::unavailable("Kiosk session store is unavailable"))?;
                return Ok(PhysicalCustodyActor {
                    member_id: kiosk.member_id,
                    name,
                    student_id,
                    device_id: device.device_id,
                    via_kiosk_tap: true,
                });
            }
        }
    }

    let actor = require_auth(headers, pool, redis).await?;
    require_active_auth(&actor)?;
    member_actor(pool, &actor, device.device_id).await
}

pub async fn kiosk_timeout(pool: &PgPool) -> Result<u64, AppError> {
    let value: Option<String> =
        sqlx::query_scalar("SELECT value FROM app_settings WHERE key = 'kiosk_timeout_seconds'")
            .fetch_optional(pool)
            .await
            .map_err(db_error)?;
    Ok(value
        .and_then(|value| value.parse::<u64>().ok())
        .filter(|seconds| (30..=600).contains(seconds))
        .unwrap_or(120))
}

pub fn new_kiosk_session() -> (String, String) {
    generate_opaque_token()
}

async fn member_actor(
    pool: &PgPool,
    actor: &AuthActor,
    device_id: Uuid,
) -> Result<PhysicalCustodyActor, AppError> {
    let member_id = actor.member_id.ok_or_else(unauthenticated)?;
    let Some((name, student_id)) = active_member(pool, member_id).await? else {
        return Err(unauthenticated());
    };
    Ok(PhysicalCustodyActor {
        member_id,
        name,
        student_id,
        device_id,
        via_kiosk_tap: false,
    })
}

async fn active_member(
    pool: &PgPool,
    member_id: Uuid,
) -> Result<Option<(String, String)>, AppError> {
    sqlx::query_as("SELECT name, student_id FROM members WHERE id = $1 AND status = 'ACTIVE'")
        .bind(member_id)
        .fetch_optional(pool)
        .await
        .map_err(db_error)
}

fn kiosk_required() -> AppError {
    AppError::new(
        StatusCode::FORBIDDEN,
        "KIOSK_REQUIRED",
        "This action requires an authorized lab kiosk browser",
    )
}

fn unauthenticated() -> AppError {
    AppError::new(
        StatusCode::UNAUTHORIZED,
        "UNAUTHENTICATED",
        "Identify an active member on the authorized kiosk first",
    )
}

fn db_error(_: impl std::fmt::Display) -> AppError {
    AppError::unavailable("Database is unavailable")
}
