mod common;

use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use serde_json::json;

#[tokio::test]
async fn kiosk_identification_requires_device_and_revokes_shared_browser_login() {
    let app = common::spawn_test_app().await;
    let member = app.seed_member("Sam", "NB-40", None).await;
    let admin = app.login_seeded_admin().await;
    let card = app
        .post_with_cookie(
            &format!("/api/admin/members/{member}/cards"),
            json!({ "identifier": "04AABBCC" }),
            Some(&admin),
        )
        .await;
    assert_eq!(card.status(), StatusCode::CREATED);

    let unauth = app
        .post(
            "/api/kiosk/identify",
            json!({ "identifier": "04AABBCC", "mode": "card" }),
        )
        .await;
    assert_eq!(unauth.status(), StatusCode::FORBIDDEN);
    assert_eq!(unauth.json()["error"]["code"], "KIOSK_REQUIRED");

    let authorized = app
        .post_with_cookie(
            "/api/admin/kiosk-devices",
            json!({ "label": "Lab PC" }),
            Some(&admin),
        )
        .await;
    assert_eq!(authorized.status(), StatusCode::CREATED);
    let device_cookie = authorized.cookie("nb_kiosk_device");
    let other_authorized = app
        .post_with_cookie(
            "/api/admin/kiosk-devices",
            json!({ "label": "Second lab PC" }),
            Some(&admin),
        )
        .await;
    let other_device_cookie = other_authorized.cookie("nb_kiosk_device");
    let kiosk_browser = format!("{admin}; {device_cookie}");

    let tap = app
        .post_with_cookie(
            "/api/kiosk/identify",
            json!({ "identifier": "04:AA BB:CC", "mode": "card" }),
            Some(&kiosk_browser),
        )
        .await;
    assert_eq!(tap.status(), StatusCode::OK);
    assert_eq!(tap.json()["member"]["studentId"], "NB-40");
    assert_eq!(tap.header("cache-control"), Some("no-store"));
    let kiosk_cookie = tap.cookie("nb_kiosk");
    let mut custody_headers = HeaderMap::new();
    custody_headers.insert(
        header::COOKIE,
        HeaderValue::from_str(&format!("{device_cookie}; {kiosk_cookie}")).unwrap(),
    );
    let physical_actor = newtonbotics_api::auth::kiosk::require_physical_custody_actor(
        &custody_headers,
        &app.pool,
        &app.redis,
    )
    .await
    .expect("the identified member has physical custody on this device");
    assert_eq!(physical_actor.member_id, member);
    assert!(physical_actor.via_kiosk_tap);
    let mut copied_session_headers = HeaderMap::new();
    copied_session_headers.insert(
        header::COOKIE,
        HeaderValue::from_str(&format!("{other_device_cookie}; {kiosk_cookie}")).unwrap(),
    );
    assert_eq!(
        newtonbotics_api::auth::kiosk::require_physical_custody_actor(
            &copied_session_headers,
            &app.pool,
            &app.redis,
        )
        .await
        .unwrap_err()
        .code,
        "UNAUTHENTICATED"
    );
    assert_eq!(
        app.get_with_cookie("/api/admin/overview", &admin)
            .await
            .status(),
        StatusCode::UNAUTHORIZED
    );

    let unknown = app
        .post_with_cookie(
            "/api/kiosk/identify",
            json!({ "identifier": "GHOST", "mode": "card" }),
            Some(&device_cookie),
        )
        .await;
    assert_eq!(unknown.status(), StatusCode::NOT_FOUND);
    assert_eq!(unknown.json()["error"]["code"], "CARD_NOT_RECOGNIZED");

    let replacement_admin_id = app
        .seed_admin_user("replacement-admin@club.edu", "Replacement Admin")
        .await;
    let (replacement_admin_token, replacement_admin_hash) =
        newtonbotics_api::auth::tokens::generate_opaque_token();
    app.redis
        .put_user_session(&replacement_admin_hash, replacement_admin_id, 3600)
        .await
        .unwrap();
    let card_id = card.json()["id"].as_str().unwrap();
    let replaced = app
        .post_with_cookie(
            &format!("/api/admin/cards/{card_id}/replace"),
            json!({ "identifier": "11223344" }),
            Some(&format!("nb_session={replacement_admin_token}")),
        )
        .await;
    assert_eq!(replaced.status(), StatusCode::OK);
    let old_card = app
        .post_with_cookie(
            "/api/kiosk/identify",
            json!({ "identifier": "04AABBCC", "mode": "card" }),
            Some(&device_cookie),
        )
        .await;
    assert_eq!(old_card.status(), StatusCode::NOT_FOUND);
    sqlx::query("UPDATE members SET status = 'INACTIVE' WHERE id = $1")
        .bind(member)
        .execute(&app.pool)
        .await
        .unwrap();
    let inactive_card = app
        .post_with_cookie(
            "/api/kiosk/identify",
            json!({ "identifier": "11223344", "mode": "card" }),
            Some(&device_cookie),
        )
        .await;
    assert_eq!(inactive_card.status(), StatusCode::NOT_FOUND);

    let status = app
        .get_with_cookie("/api/kiosk/status", &device_cookie)
        .await;
    assert_eq!(status.status(), StatusCode::OK);
    assert_eq!(status.header("cache-control"), Some("no-store"));
    let page = app.get("/kiosk").await;
    assert_eq!(page.header("cache-control"), Some("no-store"));
    app.cleanup().await.expect("test schema is removed");
}

#[tokio::test]
async fn student_id_fallback_and_device_revocation_are_enforced() {
    let app = common::spawn_test_app().await;
    let member = app.seed_member("Tara", "NB-41", None).await;
    let admin = app.login_seeded_admin().await;
    let authorized = app
        .post_with_cookie(
            "/api/admin/kiosk-devices",
            json!({ "label": "Robotics lab PC" }),
            Some(&admin),
        )
        .await;
    assert_eq!(authorized.status(), StatusCode::CREATED);
    let device_cookie = authorized.cookie("nb_kiosk_device");

    let identified = app
        .post_with_cookie(
            "/api/kiosk/identify",
            json!({ "identifier": " NB-41 ", "mode": "studentId" }),
            Some(&device_cookie),
        )
        .await;
    assert_eq!(identified.status(), StatusCode::OK);
    assert_eq!(identified.json()["member"]["id"], member.to_string());
    let kiosk_cookie = identified.cookie("nb_kiosk");

    let linked_user_id = uuid::Uuid::new_v4();
    sqlx::query(
        "INSERT INTO user_accounts (id, email, email_verified, name, role, account_status, member_id) VALUES ($1, 'tara@club.edu', true, 'Tara', 'MEMBER', 'ACTIVE', $2)",
    )
    .bind(linked_user_id)
    .bind(member)
    .execute(&app.pool)
    .await
    .unwrap();
    let (member_token, member_token_hash) = newtonbotics_api::auth::tokens::generate_opaque_token();
    app.redis
        .put_user_session(&member_token_hash, linked_user_id, 3600)
        .await
        .unwrap();
    let member_cookie = format!("nb_session={member_token}");
    let mut fallback_headers = HeaderMap::new();
    fallback_headers.insert(
        header::COOKIE,
        HeaderValue::from_str(&format!("{device_cookie}; {member_cookie}")).unwrap(),
    );
    let fallback_actor = newtonbotics_api::auth::kiosk::require_physical_custody_actor(
        &fallback_headers,
        &app.pool,
        &app.redis,
    )
    .await
    .expect("an active linked account can be used on the authorized device");
    assert_eq!(fallback_actor.member_id, member);
    assert!(!fallback_actor.via_kiosk_tap);

    let ended = app
        .post_with_cookie(
            "/api/kiosk/session/end",
            json!({}),
            Some(&format!("{device_cookie}; {kiosk_cookie}; {member_cookie}")),
        )
        .await;
    assert_eq!(ended.status(), StatusCode::OK);
    assert!(ended.cookie("nb_kiosk").starts_with("nb_kiosk="));
    assert!(ended.cookie("nb_session").starts_with("nb_session="));
    assert_eq!(
        app.get_with_cookie("/api/auth/me", &member_cookie)
            .await
            .status(),
        StatusCode::UNAUTHORIZED
    );

    let listed = app
        .get_with_cookie("/api/admin/kiosk-devices", &admin)
        .await;
    assert_eq!(listed.status(), StatusCode::OK);
    let device_id = listed.json()["devices"][0]["id"].as_str().unwrap();
    assert_eq!(listed.json()["devices"][0]["label"], "Robotics lab PC");
    let revoked = app
        .delete_with_cookie(&format!("/api/admin/kiosk-devices/{device_id}"), &admin)
        .await;
    assert_eq!(revoked.status(), StatusCode::NO_CONTENT);
    assert_eq!(
        app.post_with_cookie(
            "/api/kiosk/identify",
            json!({ "identifier": "NB-41", "mode": "studentId" }),
            Some(&device_cookie),
        )
        .await
        .status(),
        StatusCode::FORBIDDEN
    );
    app.cleanup().await.expect("test schema is removed");
}

#[tokio::test]
async fn simulated_tap_is_not_registered_in_production() {
    let app = common::spawn_test_app_with_env("production").await;
    let response = app
        .post(
            "/api/kiosk/simulate-tap",
            json!({ "identifier": "04AABBCC" }),
        )
        .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    app.cleanup().await.expect("test schema is removed");

    let app = common::spawn_test_app().await;
    let member = app.seed_member("Dev Sam", "NB-DEV", None).await;
    let admin = app.login_seeded_admin().await;
    let card = app
        .post_with_cookie(
            &format!("/api/admin/members/{member}/cards"),
            json!({ "identifier": "04AABBCC" }),
            Some(&admin),
        )
        .await;
    assert_eq!(card.status(), StatusCode::CREATED);
    let authorized = app
        .post_with_cookie(
            "/api/admin/kiosk-devices",
            json!({ "label": "Developer kiosk" }),
            Some(&admin),
        )
        .await;
    let device_cookie = authorized.cookie("nb_kiosk_device");
    let simulated = app
        .post_with_cookie(
            "/api/kiosk/simulate-tap",
            json!({ "identifier": "04AABBCC" }),
            Some(&device_cookie),
        )
        .await;
    assert_eq!(simulated.status(), StatusCode::OK);
    assert_eq!(simulated.json()["member"]["studentId"], "NB-DEV");
    app.cleanup().await.expect("test schema is removed");
}
