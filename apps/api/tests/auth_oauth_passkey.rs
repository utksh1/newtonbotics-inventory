mod common;

use serde_json::json;
use url::Url;
use webauthn_authenticator_rs::{WebauthnAuthenticator, softpasskey::SoftPasskey};
use webauthn_rs::prelude::{CreationChallengeResponse, RequestChallengeResponse};

#[tokio::test]
async fn unverified_password_signup_cannot_block_google_oauth_or_preserve_its_password() {
    let app = common::spawn_test_app().await;
    app.seed_member("Ada", "NB-20", Some("ada@nst.rishihood.edu.in"))
        .await;
    app.post(
        "/api/auth/register",
        json!({ "email": "ada@nst.rishihood.edu.in", "password": "attacker-password" }),
    )
    .await;

    app.stub_google_user(
        "google-sub-ada",
        "ada@nst.rishihood.edu.in",
        true,
        "Ada Lovelace",
    )
    .await;
    let callback = app.complete_google_oauth().await;
    assert_eq!(callback.status(), 302);
    assert!(callback.cookie("nb_session").starts_with("nb_session="));
    let me = app.get_with_jar("/api/auth/me").await;
    assert_eq!(me.json()["user"]["accountStatus"], "ACTIVE");
    assert_eq!(me.json()["member"]["studentId"], "NB-20");

    let bad_password = app
        .post(
            "/api/auth/login",
            json!({ "email": "ada@nst.rishihood.edu.in", "password": "attacker-password" }),
        )
        .await;
    assert_eq!(bad_password.status(), 401);
    app.cleanup().await.unwrap();
}

#[tokio::test]
async fn passkey_registration_start_requires_an_authenticated_user() {
    let app = common::spawn_test_app().await;
    let anonymous = app
        .post("/api/auth/passkey/register/start", json!({}))
        .await;
    assert_eq!(anonymous.status(), 401);
    let cookie = app
        .seed_active_user_session("passkey@nst.rishihood.edu.in", "Passkey Member")
        .await;
    let start = app
        .post_with_cookie(
            "/api/auth/passkey/register/start",
            json!({ "label": "MacBook Touch ID" }),
            Some(&cookie),
        )
        .await;
    assert_eq!(start.status(), 200);
    assert!(start.json()["ceremonyId"].is_string());
    assert!(start.json()["challenge"].is_object());
    app.cleanup().await.unwrap();
}

#[tokio::test]
async fn google_rejects_unverified_email_and_oauth_state_is_single_use() {
    let app = common::spawn_test_app().await;
    app.seed_member("Ada", "NB-21", Some("ada-unverified@nst.rishihood.edu.in"))
        .await;
    app.stub_google_user(
        "unverified-sub",
        "ada-unverified@nst.rishihood.edu.in",
        false,
        "Ada",
    )
    .await;
    let start = app.get("/api/auth/google/start").await;
    assert_eq!(start.status(), 302);
    let authorization = url::Url::parse(&start.location()).unwrap();
    let state = authorization
        .query_pairs()
        .find(|(key, _)| key == "state")
        .map(|(_, value)| value.to_string())
        .unwrap();
    let callback_path = format!("/api/auth/google/callback?code=test-code&state={state}");
    let binding = start.cookie("nb_oauth_state");
    let unverified = app.get_with_cookie(&callback_path, &binding).await;
    assert_eq!(unverified.status(), 302);
    assert!(
        unverified
            .location()
            .ends_with("/login?oauthError=EMAIL_UNVERIFIED")
    );
    let replay = app.get_with_cookie(&callback_path, &binding).await;
    assert_eq!(replay.status(), 302);
    assert!(
        replay
            .location()
            .ends_with("/login?oauthError=INVALID_TOKEN")
    );
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM user_accounts WHERE email = $1")
        .bind("ada-unverified@nst.rishihood.edu.in")
        .fetch_one(&app.pool)
        .await
        .unwrap();
    assert_eq!(count, 0);
    app.cleanup().await.unwrap();
}

#[tokio::test]
async fn passkey_challenge_is_consumed_once_and_users_can_only_delete_their_own_keys() {
    let app = common::spawn_test_app().await;
    let first_cookie = app
        .seed_active_user_session("first@nst.rishihood.edu.in", "First Member")
        .await;
    let second_cookie = app
        .seed_active_user_session("second@nst.rishihood.edu.in", "Second Member")
        .await;
    let start = app
        .post_with_cookie(
            "/api/auth/passkey/register/start",
            json!({ "label": "Key" }),
            Some(&first_cookie),
        )
        .await;
    assert_eq!(start.status(), 200);
    let ceremony_id = start.json()["ceremonyId"].as_str().unwrap();
    let invalid_finish = json!({ "ceremonyId": ceremony_id, "credential": {} });
    assert_eq!(
        app.post_with_cookie(
            "/api/auth/passkey/register/finish",
            invalid_finish.clone(),
            Some(&first_cookie),
        )
        .await
        .status(),
        400
    );
    assert_eq!(
        app.post_with_cookie(
            "/api/auth/passkey/register/finish",
            invalid_finish,
            Some(&first_cookie),
        )
        .await
        .status(),
        400
    );

    let owner_id: uuid::Uuid = sqlx::query_scalar(
        "SELECT id FROM user_accounts WHERE email = 'first@nst.rishihood.edu.in'",
    )
    .fetch_one(&app.pool)
    .await
    .unwrap();
    let foreign_key_id = uuid::Uuid::new_v4();
    sqlx::query(
        "INSERT INTO passkey_credentials (id, user_id, credential_id, public_key_cbor, label) \
         VALUES ($1, $2, $3, $4, 'Owner key')",
    )
    .bind(foreign_key_id)
    .bind(owner_id)
    .bind(vec![1_u8, 2, 3])
    .bind(vec![4_u8, 5, 6])
    .execute(&app.pool)
    .await
    .unwrap();
    let forbidden = app
        .delete_with_cookie(
            &format!("/api/auth/passkey/{foreign_key_id}"),
            &second_cookie,
        )
        .await;
    assert_eq!(forbidden.status(), 404);
    let renamed = app
        .patch_with_cookie(
            &format!("/api/auth/passkey/{foreign_key_id}"),
            &first_cookie,
            json!({ "label": "My primary key" }),
        )
        .await;
    assert_eq!(renamed.status(), 204);
    let deleted = app
        .delete_with_cookie(
            &format!("/api/auth/passkey/{foreign_key_id}"),
            &first_cookie,
        )
        .await;
    assert_eq!(deleted.status(), 204);
    app.cleanup().await.unwrap();
}

#[tokio::test]
async fn soft_authenticator_can_register_sign_in_rename_and_delete_a_passkey() {
    let app = common::spawn_test_app().await;
    let cookie = app
        .seed_active_user_session("webauthn@nst.rishihood.edu.in", "WebAuthn Member")
        .await;
    let origin = Url::parse("http://localhost:5173").unwrap();
    let mut authenticator = SoftPasskey::new(true);

    let start = app
        .post_with_cookie(
            "/api/auth/passkey/register/start",
            json!({ "label": "Test authenticator" }),
            Some(&cookie),
        )
        .await;
    assert_eq!(start.status(), 200);
    let registration_options: CreationChallengeResponse =
        serde_json::from_value(start.json()["challenge"].clone()).unwrap();
    let credential = authenticator
        .do_registration(origin.clone(), registration_options)
        .unwrap();
    let registered = app
        .post_with_cookie(
            "/api/auth/passkey/register/finish",
            json!({
                "ceremonyId": start.json()["ceremonyId"],
                "credential": credential,
                "label": "Lab laptop"
            }),
            Some(&cookie),
        )
        .await;
    assert_eq!(registered.status(), 200, "{:?}", registered.json());
    let passkey_id = registered.json()["id"].as_str().unwrap();

    sqlx::query("UPDATE user_accounts SET account_status = 'PENDING_APPROVAL' WHERE email = 'webauthn@nst.rishihood.edu.in'")
        .execute(&app.pool)
        .await
        .unwrap();

    let login_start = app
        .post(
            "/api/auth/passkey/login/start",
            json!({ "email": "webauthn@nst.rishihood.edu.in" }),
        )
        .await;
    assert_eq!(login_start.status(), 200);
    let authentication_options: RequestChallengeResponse =
        serde_json::from_value(login_start.json()["challenge"].clone()).unwrap();
    let assertion = authenticator
        .do_authentication(origin, authentication_options)
        .unwrap();
    let logged_in = app
        .post(
            "/api/auth/passkey/login/finish",
            json!({
                "ceremonyId": login_start.json()["ceremonyId"],
                "credential": assertion
            }),
        )
        .await;
    assert_eq!(logged_in.status(), 200, "{:?}", logged_in.json());
    let session = logged_in.cookie("nb_session");
    let me = app.get_with_cookie("/api/auth/me", &session).await;
    assert_eq!(me.status(), 200);
    assert_eq!(me.json()["user"]["accountStatus"], "PENDING_APPROVAL");

    let renamed = app
        .patch_with_cookie(
            &format!("/api/auth/passkey/{passkey_id}"),
            &session,
            json!({ "label": "Updated key name" }),
        )
        .await;
    assert_eq!(renamed.status(), 204);
    let removed = app
        .delete_with_cookie(&format!("/api/auth/passkey/{passkey_id}"), &session)
        .await;
    assert_eq!(removed.status(), 204);
    app.cleanup().await.unwrap();
}
