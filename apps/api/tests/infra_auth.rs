mod common;

use axum::{
    Router,
    http::{Request, StatusCode},
    middleware,
    routing::post,
};
use newtonbotics_api::{
    auth::{
        csrf::csrf_guard,
        password::{hash_password, verify_password},
        tokens::generate_opaque_token,
    },
    mailer::{EmailMessage, Mailer, RecordingMailer},
};
use tower::ServiceExt;
use uuid::Uuid;

#[tokio::test]
async fn redis_session_revocation_rate_limit_and_argon2_work() {
    let app = common::spawn_test_app().await;
    let uid = Uuid::new_v4();
    let (_, h1) = generate_opaque_token();
    let (_, h2) = generate_opaque_token();
    let (_, h3) = generate_opaque_token();
    app.redis.put_user_session(&h1, uid, 3600).await.unwrap();
    app.redis.put_user_session(&h2, uid, 3600).await.unwrap();
    app.redis.put_user_session(&h3, uid, 3600).await.unwrap();
    app.redis.delete_user_session(&h3, uid).await.unwrap();
    assert_eq!(app.redis.get_user_session(&h3).await.unwrap(), None);
    assert_eq!(app.redis.get_user_session(&h1).await.unwrap(), Some(uid));
    app.redis.revoke_all_user_sessions(uid).await.unwrap();
    assert_eq!(app.redis.get_user_session(&h1).await.unwrap(), None);
    assert_eq!(app.redis.get_user_session(&h2).await.unwrap(), None);

    for _ in 0..10 {
        app.redis
            .check_rate_limit("login", "a@b.com", 10, 900)
            .await
            .unwrap();
    }
    let blocked = app
        .redis
        .check_rate_limit("login", "a@b.com", 10, 900)
        .await;
    assert_eq!(blocked.unwrap_err().code, "RATE_LIMITED");

    let hash = hash_password("correct horse battery staple").unwrap();
    assert!(verify_password("correct horse battery staple", &hash));
    assert!(!verify_password("wrong password", &hash));
    app.cleanup().await.unwrap();
}

#[tokio::test]
async fn kiosk_and_single_use_ephemeral_keys_are_revocable_and_isolated() {
    let app = common::spawn_test_app().await;
    let member_id = Uuid::new_v4();
    let (_, hash) = generate_opaque_token();
    let kiosk = newtonbotics_api::cache::KioskSessionData {
        member_id,
        device_id: uuid::Uuid::new_v4(),
    };
    app.redis
        .put_kiosk_session(&hash, kiosk.clone(), 600)
        .await
        .unwrap();
    assert_eq!(
        app.redis.get_kiosk_session(&hash).await.unwrap(),
        Some(kiosk)
    );
    app.redis
        .revoke_member_kiosk_sessions(member_id)
        .await
        .unwrap();
    assert_eq!(app.redis.get_kiosk_session(&hash).await.unwrap(), None);

    app.redis
        .put_ephemeral_json("oauth:one", &serde_json::json!({"state":"x"}), 300)
        .await
        .unwrap();
    let first: Option<serde_json::Value> =
        app.redis.take_ephemeral_json("oauth:one").await.unwrap();
    let second: Option<serde_json::Value> =
        app.redis.take_ephemeral_json("oauth:one").await.unwrap();
    assert_eq!(first, Some(serde_json::json!({"state":"x"})));
    assert_eq!(second, None);

    app.redis
        .cache_set("catalog", &serde_json::json!({"components": 3}), Some(30))
        .await
        .unwrap();
    let cached: Option<serde_json::Value> = app.redis.cache_get("catalog").await.unwrap();
    assert_eq!(cached, Some(serde_json::json!({"components": 3})));
    app.redis.cache_del("catalog").await.unwrap();
    let missing: Option<serde_json::Value> = app.redis.cache_get("catalog").await.unwrap();
    assert_eq!(missing, None);
    app.cleanup().await.unwrap();
}

#[tokio::test]
async fn recording_mailer_records_messages_for_integration_tests() {
    let mailer = RecordingMailer::default();
    mailer
        .send(EmailMessage {
            to: "member@example.test".into(),
            subject: "Verify your account".into(),
            text: "Open the link".into(),
            html: "<p>Open the link</p>".into(),
        })
        .await
        .unwrap();
    let messages = mailer.messages().await;
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].to, "member@example.test");
}

#[tokio::test]
async fn csrf_guard_requires_header_only_for_cookie_authenticated_mutations() {
    let app = Router::new()
        .route("/mutate", post(|| async { StatusCode::NO_CONTENT }))
        .layer(middleware::from_fn(csrf_guard));
    let blocked = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/mutate")
                .header("cookie", "nb_session=secret")
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(blocked.status(), StatusCode::FORBIDDEN);

    let accepted = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/mutate")
                .header("cookie", "nb_session=secret")
                .header("x-requested-with", "fetch")
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(accepted.status(), StatusCode::NO_CONTENT);
}
