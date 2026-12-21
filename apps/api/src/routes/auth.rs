use axum::{
    Json, Router,
    extract::{State, rejection::JsonRejection},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::{
    AppState,
    auth::{
        password::{hash_password, verify_password},
        sessions::{require_active_auth, require_auth},
        tokens::{generate_opaque_token, hash_token},
    },
    error::AppError,
    mailer::EmailMessage,
};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/auth/register", post(register))
        .route("/api/auth/verify-email", post(verify_email))
        .route("/api/auth/login", post(login))
        .route("/api/auth/logout", post(logout))
        .route("/api/auth/me", get(me))
        .route("/api/auth/magic-link", post(magic_link))
        .route("/api/auth/magic-link/redeem", post(redeem_magic_link))
        .route("/api/auth/forgot-password", post(forgot_password))
        .route("/api/auth/reset-password", post(reset_password))
        .route("/api/auth/change-password", post(change_password))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RegisterBody {
    email: String,
    password: String,
}

#[derive(Deserialize)]
struct TokenBody {
    token: String,
}

#[derive(Deserialize)]
struct LoginBody {
    email: String,
    password: String,
}

#[derive(Deserialize)]
struct EmailBody {
    email: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ResetPasswordBody {
    token: String,
    new_password: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChangePasswordBody {
    current_password: Option<String>,
    new_password: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct PublicUser {
    id: Uuid,
    email: String,
    name: String,
    role: String,
    account_status: String,
    member_id: Option<Uuid>,
}

type UserRow = (Uuid, String, String, String, String, Option<Uuid>);

async fn register(
    State(state): State<AppState>,
    body: Result<Json<RegisterBody>, JsonRejection>,
) -> Result<impl axum::response::IntoResponse, AppError> {
    let Json(body) = body.map_err(|_| validation("Invalid request body"))?;
    let email = normalize_email(&body.email)?;
    validate_password(&body.password)?;
    let password_hash = hash_password(&body.password)?;
    let (raw_token, token_hash) = generate_opaque_token();

    let mut tx = state.pool.begin().await.map_err(db_unavailable)?;
    let existing = sqlx::query_as::<_, (Uuid, String, bool)>(
        "SELECT id, account_status::text, email_verified FROM user_accounts WHERE email = $1 FOR UPDATE",
    )
    .bind(&email)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_unavailable)?;

    let user_id = match existing {
        None => {
            let id = Uuid::new_v4();
            let inserted = sqlx::query_scalar::<_, Uuid>(
                "INSERT INTO user_accounts (id, email, email_verified, name, role, account_status, password_hash) \
                 VALUES ($1, $2, false, '', 'MEMBER', 'UNVERIFIED', $3) \
                 ON CONFLICT (email) DO NOTHING RETURNING id",
            )
            .bind(id)
            .bind(&email)
            .bind(password_hash)
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_unavailable)?;
            inserted
        }
        Some((id, status, false)) if status == "UNVERIFIED" => {
            sqlx::query(
                "UPDATE user_accounts SET password_hash = $2, updated_at = now() WHERE id = $1",
            )
            .bind(id)
            .bind(password_hash)
            .execute(&mut *tx)
            .await
            .map_err(db_unavailable)?;
            Some(id)
        }
        _ => None,
    };

    if let Some(user_id) = user_id {
        insert_auth_token(&mut tx, &email, Some(user_id), "EMAIL_VERIFY", &token_hash).await?;
    }
    tx.commit().await.map_err(db_unavailable)?;

    if user_id.is_some() {
        send_token_email(
            &state,
            &email,
            "Verify your NewtonBotics account",
            "/verify-email?token=",
            &raw_token,
            "Verify your email address",
        )
        .await?;
    }
    Ok((StatusCode::CREATED, Json(json!({ "ok": true }))))
}

async fn verify_email(
    State(state): State<AppState>,
    body: Result<Json<TokenBody>, JsonRejection>,
) -> Result<impl axum::response::IntoResponse, AppError> {
    let Json(body) = body.map_err(|_| validation("Invalid request body"))?;
    let token_hash = hash_token(&body.token);
    let mut tx = state.pool.begin().await.map_err(db_unavailable)?;
    let (token_id, email, user_id) = lock_token(&mut tx, &token_hash, "EMAIL_VERIFY").await?;
    let user_id = user_id.ok_or_else(invalid_token)?;
    let account = sqlx::query_as::<_, (String, Option<Uuid>)>(
        "SELECT account_status::text, member_id FROM user_accounts WHERE id = $1 FOR UPDATE",
    )
    .bind(user_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_unavailable)?
    .ok_or_else(invalid_token)?;
    if account.0 == "DISABLED" {
        return Err(forbidden("This account is disabled"));
    }
    let matching_member: Option<Uuid> = sqlx::query_scalar(
        "SELECT m.id FROM members m WHERE m.email = $1 AND m.status = 'ACTIVE' \
         AND NOT EXISTS (SELECT 1 FROM user_accounts ua WHERE ua.member_id = m.id AND ua.id <> $2)",
    )
    .bind(&email)
    .bind(user_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_unavailable)?;
    let member_id = account.1.or(matching_member);
    let account_status = if account.0 == "UNVERIFIED" {
        if member_id.is_some() {
            "ACTIVE"
        } else {
            "ONBOARDING"
        }
    } else {
        &account.0
    };
    sqlx::query(
        "UPDATE user_accounts SET email_verified = true, member_id = COALESCE(member_id, $2), \
         account_status = $3::account_status, updated_at = now() WHERE id = $1",
    )
    .bind(user_id)
    .bind(matching_member)
    .bind(account_status)
    .execute(&mut *tx)
    .await
    .map_err(db_unavailable)?;
    consume_token(&mut tx, token_id).await?;
    tx.commit().await.map_err(db_unavailable)?;

    let (user, cookie) = create_session(&state, user_id).await?;
    let mut headers = HeaderMap::new();
    headers.insert(header::SET_COOKIE, header_value(&cookie)?);
    Ok((
        StatusCode::OK,
        headers,
        Json(json!({ "accountStatus": user.account_status, "user": user })),
    ))
}

async fn login(
    State(state): State<AppState>,
    body: Result<Json<LoginBody>, JsonRejection>,
) -> Result<impl axum::response::IntoResponse, AppError> {
    let Json(body) = body.map_err(|_| validation("Invalid request body"))?;
    let email = normalize_email(&body.email)?;
    state
        .redis
        .check_rate_limit("login", &email, 10, 900)
        .await?;
    let row = sqlx::query_as::<_, (Uuid, Option<String>, bool, String)>(
        "SELECT id, password_hash, email_verified, account_status::text \
         FROM user_accounts WHERE email = $1",
    )
    .bind(&email)
    .fetch_optional(&state.pool)
    .await
    .map_err(db_unavailable)?;
    let Some((user_id, password_hash, email_verified, account_status)) = row else {
        return Err(invalid_credentials());
    };
    if !email_verified
        || account_status == "DISABLED"
        || !password_hash
            .as_deref()
            .is_some_and(|hash| verify_password(&body.password, hash))
    {
        return Err(invalid_credentials());
    }
    let (user, cookie) = create_session(&state, user_id).await?;
    let mut headers = HeaderMap::new();
    headers.insert(header::SET_COOKIE, header_value(&cookie)?);
    Ok((StatusCode::OK, headers, Json(json!({ "user": user }))))
}

async fn logout(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<impl axum::response::IntoResponse, AppError> {
    if let Some(raw_token) = crate::auth::sessions::session_token(&headers) {
        let token_hash = hash_token(&raw_token);
        if let Some(user_id) = state
            .redis
            .get_user_session(&token_hash)
            .await
            .map_err(|_| AppError::unavailable("Session store is unavailable"))?
        {
            state
                .redis
                .delete_user_session(&token_hash, user_id)
                .await
                .map_err(|_| AppError::unavailable("Session store is unavailable"))?;
        }
    }
    Ok((
        StatusCode::OK,
        [(header::SET_COOKIE, clear_session_cookie(&state))],
        Json(json!({ "ok": true })),
    ))
}

async fn me(State(state): State<AppState>, headers: HeaderMap) -> Result<Json<Value>, AppError> {
    let actor = require_auth(&headers, &state.pool, &state.redis).await?;
    let user = user_by_id(&state, actor.user_id).await?;
    let member = if let Some(member_id) = actor.member_id {
        sqlx::query_as::<_, (Uuid, String, String, Option<String>, String)>(
            "SELECT id, name, student_id, email, status::text FROM members WHERE id = $1",
        )
        .bind(member_id)
        .fetch_optional(&state.pool)
        .await
        .map(|row| {
            row.map(|(id, name, student_id, email, status)| json!({
            "id": id, "name": name, "studentId": student_id, "email": email, "status": status
        }))
        })
        .map_err(db_unavailable)?
    } else {
        None
    };
    let passkeys = sqlx::query_as::<_, (Uuid, String)>(
        "SELECT id, label FROM passkey_credentials WHERE user_id = $1 ORDER BY created_at",
    )
    .bind(actor.user_id)
    .fetch_all(&state.pool)
    .await
    .map_err(db_unavailable)?
    .into_iter()
    .map(|(id, label)| json!({ "id": id, "label": label }))
    .collect::<Vec<_>>();
    Ok(Json(
        json!({ "user": user, "member": member, "passkeys": passkeys }),
    ))
}

async fn magic_link(
    State(state): State<AppState>,
    body: Result<Json<EmailBody>, JsonRejection>,
) -> Result<impl axum::response::IntoResponse, AppError> {
    let Json(body) = body.map_err(|_| validation("Invalid request body"))?;
    let email = normalize_email(&body.email)?;
    state
        .redis
        .check_rate_limit("magic", &email, 10, 900)
        .await?;
    let user_id: Option<Uuid> = sqlx::query_scalar("SELECT id FROM user_accounts WHERE email = $1")
        .bind(&email)
        .fetch_optional(&state.pool)
        .await
        .map_err(db_unavailable)?;
    let (raw_token, token_hash) = generate_opaque_token();
    let mut tx = state.pool.begin().await.map_err(db_unavailable)?;
    insert_auth_token(&mut tx, &email, user_id, "LOGIN", &token_hash).await?;
    tx.commit().await.map_err(db_unavailable)?;
    send_token_email(
        &state,
        &email,
        "Your NewtonBotics sign-in link",
        "/auth/magic?token=",
        &raw_token,
        "Sign in to NewtonBotics",
    )
    .await?;
    Ok((StatusCode::OK, Json(json!({ "ok": true }))))
}

async fn redeem_magic_link(
    State(state): State<AppState>,
    body: Result<Json<TokenBody>, JsonRejection>,
) -> Result<impl axum::response::IntoResponse, AppError> {
    let Json(body) = body.map_err(|_| validation("Invalid request body"))?;
    let token_hash = hash_token(&body.token);
    let mut tx = state.pool.begin().await.map_err(db_unavailable)?;
    let (token_id, email, _) = lock_token(&mut tx, &token_hash, "LOGIN").await?;
    let matching_member: Option<Uuid> = sqlx::query_scalar(
        "SELECT m.id FROM members m WHERE m.email = $1 AND m.status = 'ACTIVE' \
         AND NOT EXISTS (SELECT 1 FROM user_accounts ua WHERE ua.member_id = m.id AND ua.email <> $1)",
    )
    .bind(&email)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_unavailable)?;
    let status = if matching_member.is_some() {
        "ACTIVE"
    } else {
        "ONBOARDING"
    };
    let user_id: Uuid = sqlx::query_scalar(
        "INSERT INTO user_accounts (id, email, email_verified, name, role, account_status, member_id) \
         VALUES ($1, $2, true, '', 'MEMBER', $3::account_status, $4) \
         ON CONFLICT (email) DO UPDATE SET \
             email_verified = true, \
             password_hash = CASE WHEN user_accounts.account_status = 'UNVERIFIED' THEN NULL ELSE user_accounts.password_hash END, \
             member_id = COALESCE(user_accounts.member_id, EXCLUDED.member_id), \
             account_status = CASE WHEN user_accounts.account_status = 'UNVERIFIED' THEN EXCLUDED.account_status ELSE user_accounts.account_status END, \
             updated_at = now() \
         RETURNING id",
    )
    .bind(Uuid::new_v4())
    .bind(&email)
    .bind(status)
    .bind(matching_member)
    .fetch_one(&mut *tx)
    .await
    .map_err(db_unavailable)?;
    consume_token(&mut tx, token_id).await?;
    let account_status: String =
        sqlx::query_scalar("SELECT account_status::text FROM user_accounts WHERE id = $1")
            .bind(user_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(db_unavailable)?;
    if account_status == "DISABLED" {
        return Err(forbidden("This account is disabled"));
    }
    tx.commit().await.map_err(db_unavailable)?;
    let (user, cookie) = create_session(&state, user_id).await?;
    let mut headers = HeaderMap::new();
    headers.insert(header::SET_COOKIE, header_value(&cookie)?);
    Ok((StatusCode::OK, headers, Json(json!({ "user": user }))))
}

async fn forgot_password(
    State(state): State<AppState>,
    body: Result<Json<EmailBody>, JsonRejection>,
) -> Result<impl axum::response::IntoResponse, AppError> {
    let Json(body) = body.map_err(|_| validation("Invalid request body"))?;
    let email = normalize_email(&body.email)?;
    state
        .redis
        .check_rate_limit("password-reset", &email, 5, 900)
        .await?;
    let user: Option<(Uuid, bool, String)> = sqlx::query_as(
        "SELECT id, email_verified, account_status::text FROM user_accounts WHERE email = $1",
    )
    .bind(&email)
    .fetch_optional(&state.pool)
    .await
    .map_err(db_unavailable)?;
    if let Some((user_id, true, status)) = user {
        if status != "DISABLED" {
            let (raw_token, token_hash) = generate_opaque_token();
            let mut tx = state.pool.begin().await.map_err(db_unavailable)?;
            insert_auth_token(
                &mut tx,
                &email,
                Some(user_id),
                "PASSWORD_RESET",
                &token_hash,
            )
            .await?;
            tx.commit().await.map_err(db_unavailable)?;
            send_token_email(
                &state,
                &email,
                "Reset your NewtonBotics password",
                "/auth/reset-password?token=",
                &raw_token,
                "Reset your password",
            )
            .await?;
        }
    }
    Ok((StatusCode::OK, Json(json!({ "ok": true }))))
}

async fn reset_password(
    State(state): State<AppState>,
    body: Result<Json<ResetPasswordBody>, JsonRejection>,
) -> Result<impl axum::response::IntoResponse, AppError> {
    let Json(body) = body.map_err(|_| validation("Invalid request body"))?;
    validate_password(&body.new_password)?;
    let password_hash = hash_password(&body.new_password)?;
    let token_hash = hash_token(&body.token);
    let mut tx = state.pool.begin().await.map_err(db_unavailable)?;
    let (token_id, _, user_id) = lock_token(&mut tx, &token_hash, "PASSWORD_RESET").await?;
    let user_id = user_id.ok_or_else(invalid_token)?;
    sqlx::query("UPDATE user_accounts SET password_hash = $2, email_verified = true, updated_at = now() WHERE id = $1")
        .bind(user_id).bind(password_hash).execute(&mut *tx).await.map_err(db_unavailable)?;
    consume_token(&mut tx, token_id).await?;
    state
        .redis
        .revoke_all_user_sessions(user_id)
        .await
        .map_err(|_| AppError::unavailable("Session store is unavailable"))?;
    tx.commit().await.map_err(db_unavailable)?;
    Ok((
        StatusCode::OK,
        [(header::SET_COOKIE, clear_session_cookie(&state))],
        Json(json!({ "ok": true })),
    ))
}

async fn change_password(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Result<Json<ChangePasswordBody>, JsonRejection>,
) -> Result<impl axum::response::IntoResponse, AppError> {
    let Json(body) = body.map_err(|_| validation("Invalid request body"))?;
    validate_password(&body.new_password)?;
    let actor = require_auth(&headers, &state.pool, &state.redis).await?;
    require_active_auth(&actor)?;
    let mut tx = state.pool.begin().await.map_err(db_unavailable)?;
    let current_hash: Option<String> =
        sqlx::query_scalar("SELECT password_hash FROM user_accounts WHERE id = $1 FOR UPDATE")
            .bind(actor.user_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(db_unavailable)?;
    if let Some(current_hash) = current_hash {
        if !body
            .current_password
            .as_deref()
            .is_some_and(|password| verify_password(password, &current_hash))
        {
            return Err(invalid_credentials());
        }
    }
    let new_hash = hash_password(&body.new_password)?;
    sqlx::query("UPDATE user_accounts SET password_hash = $2, updated_at = now() WHERE id = $1")
        .bind(actor.user_id)
        .bind(new_hash)
        .execute(&mut *tx)
        .await
        .map_err(db_unavailable)?;
    state
        .redis
        .revoke_all_user_sessions(actor.user_id)
        .await
        .map_err(|_| AppError::unavailable("Session store is unavailable"))?;
    tx.commit().await.map_err(db_unavailable)?;
    Ok((
        StatusCode::OK,
        [(header::SET_COOKIE, clear_session_cookie(&state))],
        Json(json!({ "ok": true })),
    ))
}

async fn create_session(state: &AppState, user_id: Uuid) -> Result<(PublicUser, String), AppError> {
    let user = user_by_id(state, user_id).await?;
    let ttl = if user.role == "ADMIN" {
        8 * 60 * 60
    } else {
        7 * 24 * 60 * 60
    };
    let (raw_token, token_hash) = generate_opaque_token();
    state
        .redis
        .put_user_session(&token_hash, user_id, ttl)
        .await
        .map_err(|_| AppError::unavailable("Session store is unavailable"))?;
    let secure = if state.config.app_env == "production" {
        "; Secure"
    } else {
        ""
    };
    let cookie =
        format!("nb_session={raw_token}; Path=/; HttpOnly; SameSite=Lax; Max-Age={ttl}{secure}");
    Ok((user, cookie))
}

async fn user_by_id(state: &AppState, user_id: Uuid) -> Result<PublicUser, AppError> {
    let row = sqlx::query_as::<_, UserRow>(
        "SELECT id, email, name, role::text, account_status::text, member_id \
         FROM user_accounts WHERE id = $1",
    )
    .bind(user_id)
    .fetch_optional(&state.pool)
    .await
    .map_err(db_unavailable)?
    .ok_or_else(invalid_credentials)?;
    Ok(PublicUser {
        id: row.0,
        email: row.1,
        name: row.2,
        role: row.3,
        account_status: row.4,
        member_id: row.5,
    })
}

async fn insert_auth_token(
    tx: &mut Transaction<'_, Postgres>,
    email: &str,
    user_id: Option<Uuid>,
    purpose: &str,
    token_hash: &str,
) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO auth_tokens (id, purpose, email, user_id, token_hash, expires_at) \
         VALUES ($1, $2::token_purpose, $3, $4, $5, now() + interval '15 minutes')",
    )
    .bind(Uuid::new_v4())
    .bind(purpose)
    .bind(email)
    .bind(user_id)
    .bind(token_hash)
    .execute(&mut **tx)
    .await
    .map_err(db_unavailable)?;
    Ok(())
}

async fn lock_token(
    tx: &mut Transaction<'_, Postgres>,
    token_hash: &str,
    purpose: &str,
) -> Result<(Uuid, String, Option<Uuid>), AppError> {
    sqlx::query_as::<_, (Uuid, String, Option<Uuid>)>(
        "SELECT id, email, user_id FROM auth_tokens WHERE token_hash = $1 \
         AND purpose = $2::token_purpose AND used_at IS NULL AND expires_at > now() FOR UPDATE",
    )
    .bind(token_hash)
    .bind(purpose)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_unavailable)?
    .ok_or_else(invalid_token)
}

async fn consume_token(tx: &mut Transaction<'_, Postgres>, token_id: Uuid) -> Result<(), AppError> {
    sqlx::query("UPDATE auth_tokens SET used_at = now() WHERE id = $1 AND used_at IS NULL")
        .bind(token_id)
        .execute(&mut **tx)
        .await
        .map_err(db_unavailable)?;
    Ok(())
}

async fn send_token_email(
    state: &AppState,
    email: &str,
    subject: &str,
    path_prefix: &str,
    raw_token: &str,
    action: &str,
) -> Result<(), AppError> {
    let link = format!(
        "{}{}{}",
        state.config.app_base_url.trim_end_matches('/'),
        path_prefix,
        raw_token
    );
    state.mailer.send(EmailMessage {
        to: email.to_owned(),
        subject: subject.to_owned(),
        text: format!("{action}: {link}\n\nThis link expires in 15 minutes. If you did not request it, you can ignore this email."),
        html: format!("<p>{action}:</p><p><a href=\"{link}\">Continue to NewtonBotics</a></p><p>This link expires in 15 minutes.</p>"),
    }).await.map_err(|_| AppError::unavailable("Email delivery is unavailable"))
}

fn normalize_email(email: &str) -> Result<String, AppError> {
    let value = email.trim().to_lowercase();
    if value.is_empty() || !value.contains('@') || value.starts_with('@') || value.ends_with('@') {
        return Err(validation("Enter a valid email address"));
    }
    Ok(value)
}

fn validate_password(password: &str) -> Result<(), AppError> {
    if password.chars().count() < 8 {
        return Err(validation("Password must contain at least 8 characters"));
    }
    Ok(())
}

fn header_value(value: &str) -> Result<HeaderValue, AppError> {
    HeaderValue::from_str(value).map_err(|_| AppError::internal("Cookie could not be created"))
}

fn clear_session_cookie(state: &AppState) -> String {
    let secure = if state.config.app_env == "production" {
        "; Secure"
    } else {
        ""
    };
    format!("nb_session=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0{secure}")
}

fn validation(message: impl Into<String>) -> AppError {
    AppError::new(StatusCode::BAD_REQUEST, "VALIDATION_ERROR", message)
}

fn invalid_token() -> AppError {
    AppError::new(
        StatusCode::BAD_REQUEST,
        "INVALID_TOKEN",
        "This link is invalid or has expired",
    )
}

fn invalid_credentials() -> AppError {
    AppError::new(
        StatusCode::UNAUTHORIZED,
        "INVALID_CREDENTIALS",
        "Email or password is incorrect",
    )
}

fn forbidden(message: impl Into<String>) -> AppError {
    AppError::new(StatusCode::FORBIDDEN, "FORBIDDEN", message)
}

fn db_unavailable(_: impl std::fmt::Display) -> AppError {
    AppError::unavailable("Database operation failed")
}
