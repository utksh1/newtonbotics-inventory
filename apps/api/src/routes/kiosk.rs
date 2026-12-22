use axum::{
    Json, Router,
    extract::{State, rejection::JsonRejection},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    AppState,
    auth::{
        kiosk::{cookie_token, kiosk_timeout, new_kiosk_session, require_kiosk_device},
        tokens::hash_token,
    },
    cache::KioskSessionData,
    error::AppError,
    services::members,
};

#[derive(Deserialize)]
struct IdentifyBody {
    identifier: String,
    mode: String,
}

#[derive(Deserialize)]
struct SimulateTapBody {
    identifier: String,
}

pub fn router(include_simulate: bool) -> Router<AppState> {
    let router = Router::new()
        .route("/api/kiosk/status", get(status))
        .route("/api/kiosk/identify", post(identify))
        .route("/api/kiosk/session/end", post(end_session));
    if include_simulate {
        router.route("/api/kiosk/simulate-tap", post(simulate_tap))
    } else {
        router
    }
}

async fn status(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match require_kiosk_device(&headers, &state.pool).await {
        Ok(device) => (
            StatusCode::OK,
            Json(json!({ "authorized": true, "deviceLabel": device.label })),
        )
            .into_response(),
        Err(error) if error.code == "KIOSK_REQUIRED" => {
            (StatusCode::OK, Json(json!({ "authorized": false }))).into_response()
        }
        Err(error) => error.into_response(),
    }
}

async fn identify(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Result<Json<IdentifyBody>, JsonRejection>,
) -> Response {
    let Json(body) = match body {
        Ok(body) => body,
        Err(_) => return validation("Invalid request body").into_response(),
    };
    identify_member(&state, &headers, body).await
}

async fn simulate_tap(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Result<Json<SimulateTapBody>, JsonRejection>,
) -> Response {
    let Json(body) = match body {
        Ok(body) => body,
        Err(_) => return validation("Invalid request body").into_response(),
    };
    identify_member(
        &state,
        &headers,
        IdentifyBody {
            identifier: body.identifier,
            mode: "card".into(),
        },
    )
    .await
}

async fn identify_member(state: &AppState, headers: &HeaderMap, body: IdentifyBody) -> Response {
    let device = match require_kiosk_device(headers, &state.pool).await {
        Ok(device) => device,
        Err(error) => return no_store(error.into_response()),
    };
    if let Err(error) = revoke_personal_session(state, headers).await {
        let mut response = error.into_response();
        append_cookie(&mut response, clear_session_cookie(state));
        append_cookie(&mut response, clear_kiosk_cookie(state));
        return no_store(response);
    }
    if let Some(raw_token) = cookie_token(headers, "nb_kiosk") {
        if state
            .redis
            .delete_kiosk_session(&hash_token(&raw_token))
            .await
            .is_err()
        {
            let mut response =
                AppError::unavailable("Kiosk session store is unavailable").into_response();
            append_cookie(&mut response, clear_session_cookie(state));
            append_cookie(&mut response, clear_kiosk_cookie(state));
            return no_store(response);
        }
    }
    if let Err(error) = state
        .redis
        .check_rate_limit("kiosk-identify", &device.device_id.to_string(), 120, 60)
        .await
    {
        let mut response = error.into_response();
        append_cookie(&mut response, clear_session_cookie(state));
        append_cookie(&mut response, clear_kiosk_cookie(state));
        return no_store(response);
    }

    let result = identify_active_member(state, device.device_id, body).await;
    let mut response = match result {
        Ok((member, raw_token, ttl)) => {
            let cookie = kiosk_cookie(state, &raw_token, ttl);
            let mut response = (
                StatusCode::OK,
                Json(json!({
                    "member": member,
                    "timeoutSeconds": ttl,
                })),
            )
                .into_response();
            append_cookie(&mut response, cookie);
            response
        }
        Err(error) => error.into_response(),
    };
    append_cookie(&mut response, clear_session_cookie(state));
    if response.status() != StatusCode::OK {
        append_cookie(&mut response, clear_kiosk_cookie(state));
    }
    no_store(response)
}

async fn identify_active_member(
    state: &AppState,
    device_id: Uuid,
    body: IdentifyBody,
) -> Result<(Value, String, u64), AppError> {
    let member: Option<(Uuid, String, String)> = match body.mode.as_str() {
        "card" => {
            let identifier = members::normalize_card_identifier(&body.identifier)?;
            sqlx::query_as(
                "SELECT m.id, m.name, m.student_id FROM cards c JOIN members m ON m.id = c.member_id \
                 WHERE c.identifier = $1 AND c.status = 'ACTIVE' AND m.status = 'ACTIVE'",
            )
            .bind(identifier)
            .fetch_optional(&state.pool)
            .await
            .map_err(db_error)?
        }
        "studentId" => {
            let student_id = body.identifier.trim();
            if student_id.is_empty() || student_id.chars().any(char::is_control) {
                return Err(validation("Enter a valid student ID"));
            }
            sqlx::query_as(
                "SELECT id, name, student_id FROM members WHERE student_id = $1 AND status = 'ACTIVE'",
            )
            .bind(student_id)
            .fetch_optional(&state.pool)
            .await
            .map_err(db_error)?
        }
        _ => return Err(validation("Identification mode must be card or studentId")),
    };
    let Some((member_id, name, student_id)) = member else {
        return Err(AppError::new(
            StatusCode::NOT_FOUND,
            "CARD_NOT_RECOGNIZED",
            "No active member matched that identifier",
        ));
    };
    let timeout = kiosk_timeout(&state.pool).await?;
    let (raw_token, token_hash) = new_kiosk_session();
    state
        .redis
        .put_kiosk_session(
            &token_hash,
            KioskSessionData {
                member_id,
                device_id,
            },
            timeout,
        )
        .await
        .map_err(|_| AppError::unavailable("Kiosk session store is unavailable"))?;
    Ok((
        json!({ "id": member_id, "name": name, "studentId": student_id }),
        raw_token,
        timeout,
    ))
}

async fn end_session(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Some(raw_token) = cookie_token(&headers, "nb_kiosk") {
        if state
            .redis
            .delete_kiosk_session(&hash_token(&raw_token))
            .await
            .is_err()
        {
            let mut response =
                AppError::unavailable("Kiosk session store is unavailable").into_response();
            append_cookie(&mut response, clear_kiosk_cookie(&state));
            append_cookie(&mut response, clear_session_cookie(&state));
            return no_store(response);
        }
    }
    if let Err(error) = revoke_personal_session(&state, &headers).await {
        let mut response = error.into_response();
        append_cookie(&mut response, clear_kiosk_cookie(&state));
        append_cookie(&mut response, clear_session_cookie(&state));
        return no_store(response);
    }
    let mut response = (StatusCode::OK, Json(json!({ "ok": true }))).into_response();
    append_cookie(&mut response, clear_kiosk_cookie(&state));
    append_cookie(&mut response, clear_session_cookie(&state));
    no_store(response)
}

async fn revoke_personal_session(state: &AppState, headers: &HeaderMap) -> Result<(), AppError> {
    let Some(raw_token) = cookie_token(headers, "nb_session") else {
        return Ok(());
    };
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
    Ok(())
}

fn kiosk_cookie(state: &AppState, raw_token: &str, ttl: u64) -> String {
    let secure = if state.config.app_env == "production" {
        "; Secure"
    } else {
        ""
    };
    format!("nb_kiosk={raw_token}; Path=/; HttpOnly; SameSite=Strict; Max-Age={ttl}{secure}")
}

fn clear_kiosk_cookie(state: &AppState) -> String {
    let secure = if state.config.app_env == "production" {
        "; Secure"
    } else {
        ""
    };
    format!("nb_kiosk=; Path=/; HttpOnly; SameSite=Strict; Max-Age=0{secure}")
}

fn clear_session_cookie(state: &AppState) -> String {
    let secure = if state.config.app_env == "production" {
        "; Secure"
    } else {
        ""
    };
    format!("nb_session=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0{secure}")
}

fn append_cookie(response: &mut Response, value: String) {
    if let Ok(value) = HeaderValue::from_str(&value) {
        response.headers_mut().append(header::SET_COOKIE, value);
    }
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
    AppError::unavailable("Database is unavailable")
}
