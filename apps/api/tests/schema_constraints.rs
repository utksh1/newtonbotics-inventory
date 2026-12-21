mod common;

use uuid::Uuid;

#[tokio::test]
async fn enforces_active_card_uniqueness_and_allows_relink_after_replacement() {
    let app = common::spawn_test_app().await;
    let m1 = app.seed_member("Ada", "NB-01", None).await;
    let m2 = app.seed_member("Bob", "NB-02", None).await;
    sqlx::query(
        "INSERT INTO cards (id, member_id, identifier, status) VALUES ($1, $2, 'CARD-1', 'ACTIVE')",
    )
    .bind(Uuid::new_v4())
    .bind(m1)
    .execute(&app.pool)
    .await
    .unwrap();
    let dup = sqlx::query(
        "INSERT INTO cards (id, member_id, identifier, status) VALUES ($1, $2, 'CARD-1', 'ACTIVE')",
    )
    .bind(Uuid::new_v4())
    .bind(m2)
    .execute(&app.pool)
    .await;
    assert!(dup.is_err());
    sqlx::query(
        "UPDATE cards SET status = 'REPLACED', replaced_at = now() WHERE identifier = 'CARD-1'",
    )
    .execute(&app.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO cards (id, member_id, identifier, status) VALUES ($1, $2, 'CARD-1', 'ACTIVE')",
    )
    .bind(Uuid::new_v4())
    .bind(m2)
    .execute(&app.pool)
    .await
    .unwrap();
    app.cleanup().await.expect("test resources are removed");
}

#[tokio::test]
async fn enforces_consumable_open_only_and_inventory_bucket_invariants() {
    let app = common::spawn_test_app().await;
    let category_id = app.seed_category("Batteries").await;
    let locked_consumable = sqlx::query(
        "INSERT INTO components (id, category_id, name, description, location, unit, tracking_mode, storage_type, low_stock_threshold, consumption_threshold) \
         VALUES ($1, $2, 'LiPo', '', 'Cab A', 'pieces', 'CONSUMABLE', 'LOCKED', 2, 1)",
    )
    .bind(Uuid::new_v4()).bind(category_id).execute(&app.pool).await;
    assert!(locked_consumable.is_err());

    let component_id = app.seed_component_with_stock(category_id, "IMU", 5).await;
    let bad_balance = sqlx::query(
        "UPDATE inventory_balances SET available = 2, borrowed = 1, owned = 5 WHERE component_id = $1",
    )
    .bind(component_id).execute(&app.pool).await;
    assert!(bad_balance.is_err());
    app.cleanup().await.expect("test resources are removed");
}

#[tokio::test]
async fn rejects_checkout_lines_with_zero_quantity() {
    let app = common::spawn_test_app().await;
    let member_id = app.seed_member("Ada", "NB-03", None).await;
    let category_id = app.seed_category("Sensors").await;
    let component_id = app
        .seed_component(category_id, "IMU", "RETURNABLE", "OPEN", 0, None)
        .await;
    let checkout_id = app.seed_checkout(member_id).await;
    let bad_line = sqlx::query(
        "INSERT INTO checkout_items (id, checkout_id, component_id, checked_out_quantity) VALUES ($1, $2, $3, 0)",
    )
    .bind(Uuid::new_v4()).bind(checkout_id).bind(component_id).execute(&app.pool).await;
    assert!(bad_line.is_err());
    app.cleanup().await.expect("test resources are removed");
}

#[tokio::test]
async fn seeds_loan_and_kiosk_defaults() {
    let app = common::spawn_test_app().await;
    let loan_days: String =
        sqlx::query_scalar("SELECT value FROM app_settings WHERE key = 'default_loan_days'")
            .fetch_one(&app.pool)
            .await
            .unwrap();
    let kiosk_timeout: String =
        sqlx::query_scalar("SELECT value FROM app_settings WHERE key = 'kiosk_timeout_seconds'")
            .fetch_one(&app.pool)
            .await
            .unwrap();
    assert_eq!(loan_days, "14");
    assert_eq!(kiosk_timeout, "120");
    app.cleanup().await.expect("test resources are removed");
}
