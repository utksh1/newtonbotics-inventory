mod common;

#[tokio::test]
async fn health_returns_ok_when_postgres_and_redis_are_reachable() {
    let app = common::spawn_test_app().await;
    assert_eq!(
        app.redis_key("probe"),
        format!("{}:probe", app.redis_prefix)
    );
    let res = app.get("/api/health").await;
    assert_eq!(res.status, axum::http::StatusCode::OK);
    assert_eq!(
        res.json,
        serde_json::json!({ "status": "ok", "db": "ok", "redis": "ok" })
    );
    app.cleanup().await.expect("test resources are removed");
}
