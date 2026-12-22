mod common;

#[tokio::test]
async fn client_routes_serve_the_app_shell_and_unknown_api_paths_stay_json_404() {
    let dir = std::env::temp_dir().join(format!("nb-spa-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("index.html"),
        "<!doctype html><title>shell</title>",
    )
    .unwrap();
    let static_dir = dir.clone();
    let app = common::spawn_test_app_with_config("test", move |config| {
        config.static_dir = static_dir;
    })
    .await;

    let deep_link = app.get("/admin/members").await;
    assert_eq!(deep_link.status(), 200);
    assert!(deep_link.text().contains("<title>shell</title>"));

    let missing_api = app.get("/api/does-not-exist").await;
    assert_eq!(missing_api.status(), 404);
    assert_eq!(missing_api.json()["error"]["code"], "NOT_FOUND");

    std::fs::remove_dir_all(&dir).ok();
    app.cleanup().await.unwrap();
}
