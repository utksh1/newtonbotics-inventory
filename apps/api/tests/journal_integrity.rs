mod common;

use uuid::Uuid;

async fn insert_audit_row(app: &common::TestApp) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO audit_logs (id, actor_type, actor_id, action, target) \
         VALUES ($1, 'ADMIN', 'a', 'TEST', 'test:1')",
    )
    .bind(id)
    .execute(&app.pool)
    .await
    .unwrap();
    id
}

#[tokio::test]
async fn stock_movements_cannot_be_rewritten_or_deleted() {
    let app = common::spawn_test_app().await;
    let category = app.seed_category("Sensors").await;
    let component = app.seed_component_with_stock(category, "Lidar", 3).await;

    let update =
        sqlx::query("UPDATE stock_movements SET reason = 'edited' WHERE component_id = $1")
            .bind(component)
            .execute(&app.pool)
            .await;
    assert!(update.is_err(), "journal rows are immutable");
    let delete = sqlx::query("DELETE FROM stock_movements WHERE component_id = $1")
        .bind(component)
        .execute(&app.pool)
        .await;
    assert!(delete.is_err(), "journal rows cannot be deleted");
    app.cleanup().await.unwrap();
}

#[tokio::test]
async fn audit_logs_cannot_be_rewritten_or_deleted() {
    let app = common::spawn_test_app().await;
    let id = insert_audit_row(&app).await;
    assert!(
        sqlx::query("UPDATE audit_logs SET action = 'X' WHERE id = $1")
            .bind(id)
            .execute(&app.pool)
            .await
            .is_err()
    );
    assert!(
        sqlx::query("DELETE FROM audit_logs WHERE id = $1")
            .bind(id)
            .execute(&app.pool)
            .await
            .is_err()
    );
    app.cleanup().await.unwrap();
}

#[tokio::test]
async fn explicit_maintenance_mode_allows_a_deliberate_correction() {
    let app = common::spawn_test_app().await;
    let id = insert_audit_row(&app).await;
    let mut tx = app.pool.begin().await.unwrap();
    sqlx::query("SET LOCAL nb.journal_maintenance = 'on'")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("DELETE FROM audit_logs WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    // The switch is transaction-local: outside it the journal is protected again.
    let id = insert_audit_row(&app).await;
    assert!(
        sqlx::query("DELETE FROM audit_logs WHERE id = $1")
            .bind(id)
            .execute(&app.pool)
            .await
            .is_err()
    );
    app.cleanup().await.unwrap();
}

#[tokio::test]
async fn a_movement_must_balance_its_buckets_against_owned_delta() {
    let app = common::spawn_test_app().await;
    let category = app.seed_category("Sensors").await;
    let component = app.seed_component_with_stock(category, "Lidar", 1).await;
    let unbalanced = sqlx::query(
        "INSERT INTO stock_movements (id, component_id, movement_type, available_delta, owned_delta, actor_type, actor_id) \
         VALUES ($1, $2, 'RECEIVE', 5, 2, 'ADMIN', 'a')",
    )
    .bind(Uuid::new_v4())
    .bind(component)
    .execute(&app.pool)
    .await;
    assert!(unbalanced.is_err());
    app.cleanup().await.unwrap();
}
