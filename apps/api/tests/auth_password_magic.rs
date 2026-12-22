mod common;

use serde_json::json;

#[tokio::test]
async fn password_registration_requires_verification_and_links_pre_enrolled_member() {
    let app = common::spawn_test_app().await;
    app.seed_member("Ada", "NB-10", Some("ada@nst.rishihood.edu.in"))
        .await;

    let registered = app
        .post(
            "/api/auth/register",
            json!({ "email": "ada@nst.rishihood.edu.in", "password": "correct horse battery staple" }),
        )
        .await;
    assert_eq!(registered.status(), 201);
    let before_verify = app
        .post(
            "/api/auth/login",
            json!({ "email": "ada@nst.rishihood.edu.in", "password": "correct horse battery staple" }),
        )
        .await;
    assert_eq!(before_verify.status(), 401);

    let token = app.last_email_token("/verify-email?token=").await;
    let verified = app
        .post(
            "/api/auth/verify-email",
            json!({ "token": token, "password": "correct horse battery staple" }),
        )
        .await;
    assert_eq!(verified.status(), 200);
    assert_eq!(verified.json()["user"]["accountStatus"], "ACTIVE");
    assert!(verified.json()["user"]["memberId"].is_string());
    assert!(verified.cookie("nb_session").starts_with("nb_session="));
    let after_verify = app
        .post(
            "/api/auth/login",
            json!({ "email": "ada@nst.rishihood.edu.in", "password": "correct horse battery staple" }),
        )
        .await;
    assert_eq!(after_verify.status(), 200);
    app.cleanup().await.unwrap();
}

#[tokio::test]
async fn magic_link_activates_member_and_password_reset_revokes_old_sessions() {
    let app = common::spawn_test_app().await;
    app.seed_member("Grace", "NB-11", Some("grace@nst.rishihood.edu.in"))
        .await;
    app.post(
        "/api/auth/magic-link",
        json!({ "email": "grace@nst.rishihood.edu.in" }),
    )
    .await;
    let token = app.last_email_token("/auth/magic?token=").await;
    let redeemed = app
        .post("/api/auth/magic-link/redeem", json!({ "token": token }))
        .await;
    assert_eq!(redeemed.status(), 200);
    assert_eq!(redeemed.json()["user"]["accountStatus"], "ACTIVE");
    let cookie = redeemed.cookie("nb_session");

    app.post(
        "/api/auth/forgot-password",
        json!({ "email": "grace@nst.rishihood.edu.in" }),
    )
    .await;
    let reset_token = app.last_email_token("/auth/reset-password?token=").await;
    let reset = app
        .post(
            "/api/auth/reset-password",
            json!({ "token": reset_token, "newPassword": "new strong password 123" }),
        )
        .await;
    assert_eq!(reset.status(), 200);
    assert_eq!(
        app.get_with_cookie("/api/auth/me", &cookie).await.status(),
        401
    );
    app.cleanup().await.unwrap();
}

#[tokio::test]
async fn verified_magic_link_replaces_unverified_password_signup() {
    let app = common::spawn_test_app().await;
    app.post(
        "/api/auth/register",
        json!({ "email": "member@nst.rishihood.edu.in", "password": "attacker chosen password" }),
    )
    .await;
    app.post(
        "/api/auth/magic-link",
        json!({ "email": "member@nst.rishihood.edu.in" }),
    )
    .await;
    let token = app.last_email_token("/auth/magic?token=").await;
    let redeemed = app
        .post("/api/auth/magic-link/redeem", json!({ "token": token }))
        .await;
    assert_eq!(redeemed.status(), 200);
    assert_eq!(redeemed.json()["user"]["accountStatus"], "ONBOARDING");
    let login = app
        .post(
            "/api/auth/login",
            json!({ "email": "member@nst.rishihood.edu.in", "password": "attacker chosen password" }),
        )
        .await;
    assert_eq!(login.status(), 401);
    app.cleanup().await.unwrap();
}
