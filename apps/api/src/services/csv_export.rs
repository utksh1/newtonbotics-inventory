use csv::Writer;
use sqlx::PgPool;
use uuid::Uuid;

use crate::error::AppError;

pub fn sanitize_csv_cell(value: &str) -> String {
    if value
        .as_bytes()
        .first()
        .is_some_and(|byte| matches!(byte, b'=' | b'+' | b'-' | b'@' | b'\t' | b'\r'))
    {
        format!("'{value}")
    } else {
        value.to_owned()
    }
}

pub async fn inventory(pool: &PgPool) -> Result<Vec<u8>, AppError> {
    let rows: Vec<(
        Uuid,
        String,
        String,
        String,
        String,
        String,
        String,
        String,
        i32,
        i32,
        i32,
        i32,
        i32,
        i32,
        bool,
    )> = sqlx::query_as(
        "SELECT c.id, cat.name, c.name, c.description, c.location, c.unit, \
         c.tracking_mode::text, c.storage_type::text, COALESCE(b.available, 0), \
         COALESCE(b.borrowed, 0), COALESCE(b.damaged, 0), COALESCE(b.other_unavailable, 0), \
         COALESCE(b.owned, 0), c.low_stock_threshold, c.active \
         FROM components c JOIN categories cat ON cat.id = c.category_id \
         LEFT JOIN inventory_balances b ON b.component_id = c.id \
         ORDER BY cat.name, c.name, c.id",
    )
    .fetch_all(pool)
    .await
    .map_err(db_error)?;
    let mut writer = csv_writer();
    writer
        .write_record([
            "component_id",
            "category",
            "name",
            "description",
            "location",
            "unit",
            "tracking_mode",
            "storage_type",
            "available",
            "borrowed",
            "damaged",
            "other_unavailable",
            "owned",
            "low_stock_threshold",
            "active",
        ])
        .map_err(csv_error)?;
    for (
        id,
        category,
        name,
        description,
        location,
        unit,
        tracking_mode,
        storage_type,
        available,
        borrowed,
        damaged,
        other_unavailable,
        owned,
        low_stock_threshold,
        active,
    ) in rows
    {
        write_row(
            &mut writer,
            [
                id.to_string(),
                sanitize_csv_cell(&category),
                sanitize_csv_cell(&name),
                sanitize_csv_cell(&description),
                sanitize_csv_cell(&location),
                sanitize_csv_cell(&unit),
                sanitize_csv_cell(&tracking_mode),
                sanitize_csv_cell(&storage_type),
                available.to_string(),
                borrowed.to_string(),
                damaged.to_string(),
                other_unavailable.to_string(),
                owned.to_string(),
                low_stock_threshold.to_string(),
                active.to_string(),
            ],
        )?;
    }
    finish(writer)
}

pub async fn transactions(pool: &PgPool) -> Result<Vec<u8>, AppError> {
    let rows: Vec<(
        Uuid,
        chrono::DateTime<chrono::Utc>,
        Uuid,
        String,
        String,
        i32,
        i32,
        i32,
        i32,
        i32,
        String,
        String,
        Option<String>,
    )> = sqlx::query_as(
        "SELECT m.id, m.created_at, m.component_id, c.name, m.movement_type::text, \
         m.available_delta, m.borrowed_delta, m.damaged_delta, m.other_unavailable_delta, \
         m.owned_delta, m.actor_type, m.actor_id, m.reason \
         FROM stock_movements m JOIN components c ON c.id = m.component_id \
         ORDER BY m.created_at, m.id",
    )
    .fetch_all(pool)
    .await
    .map_err(db_error)?;
    let mut writer = csv_writer();
    writer
        .write_record([
            "movement_id",
            "created_at",
            "component_id",
            "component",
            "movement_type",
            "available_delta",
            "borrowed_delta",
            "damaged_delta",
            "other_unavailable_delta",
            "owned_delta",
            "actor_type",
            "actor_id",
            "reason",
        ])
        .map_err(csv_error)?;
    for (
        id,
        created_at,
        component_id,
        component,
        movement_type,
        available_delta,
        borrowed_delta,
        damaged_delta,
        other_unavailable_delta,
        owned_delta,
        actor_type,
        actor_id,
        reason,
    ) in rows
    {
        write_row(
            &mut writer,
            [
                id.to_string(),
                sanitize_csv_cell(&created_at.to_rfc3339()),
                component_id.to_string(),
                sanitize_csv_cell(&component),
                sanitize_csv_cell(&movement_type),
                available_delta.to_string(),
                borrowed_delta.to_string(),
                damaged_delta.to_string(),
                other_unavailable_delta.to_string(),
                owned_delta.to_string(),
                sanitize_csv_cell(&actor_type),
                sanitize_csv_cell(&actor_id),
                sanitize_csv_cell(reason.as_deref().unwrap_or_default()),
            ],
        )?;
    }
    finish(writer)
}

pub async fn overdue(pool: &PgPool) -> Result<Vec<u8>, AppError> {
    let rows: Vec<(
        String,
        String,
        Option<String>,
        String,
        String,
        i32,
        chrono::DateTime<chrono::Utc>,
        i32,
    )> = sqlx::query_as(
        "SELECT m.name, m.student_id, m.email, co.reference, c.name, \
         (ci.checked_out_quantity - ci.returned_working_quantity - ci.returned_damaged_quantity \
          - ci.written_off_quantity)::int, co.due_at, (now()::date - co.due_at::date)::int \
         FROM checkout_items ci JOIN checkouts co ON co.id = ci.checkout_id \
         JOIN members m ON m.id = co.member_id JOIN components c ON c.id = ci.component_id \
         WHERE co.status = 'OPEN' AND co.due_at < now() \
         AND ci.checked_out_quantity > ci.returned_working_quantity + ci.returned_damaged_quantity \
             + ci.written_off_quantity \
         ORDER BY co.due_at, m.name, c.name, ci.id",
    )
    .fetch_all(pool)
    .await
    .map_err(db_error)?;
    let mut writer = csv_writer();
    writer
        .write_record([
            "member",
            "student_id",
            "email",
            "checkout_reference",
            "component",
            "outstanding_qty",
            "due_at",
            "days_overdue",
        ])
        .map_err(csv_error)?;
    for (name, student_id, email, reference, component, quantity, due_at, days) in rows {
        write_row(
            &mut writer,
            [
                sanitize_csv_cell(&name),
                sanitize_csv_cell(&student_id),
                sanitize_csv_cell(email.as_deref().unwrap_or_default()),
                sanitize_csv_cell(&reference),
                sanitize_csv_cell(&component),
                quantity.to_string(),
                sanitize_csv_cell(&due_at.to_rfc3339()),
                days.to_string(),
            ],
        )?;
    }
    finish(writer)
}

fn csv_writer() -> Writer<Vec<u8>> {
    csv::WriterBuilder::new()
        .terminator(csv::Terminator::CRLF)
        .from_writer(Vec::new())
}

fn write_row<const N: usize>(
    writer: &mut Writer<Vec<u8>>,
    values: [String; N],
) -> Result<(), AppError> {
    writer.write_record(values).map_err(csv_error)
}

fn finish(mut writer: Writer<Vec<u8>>) -> Result<Vec<u8>, AppError> {
    writer.flush().map_err(csv_error)?;
    writer
        .into_inner()
        .map_err(|error| csv_error(error.into_error()))
}

fn csv_error(_: impl std::fmt::Display) -> AppError {
    AppError::internal("CSV export could not be generated")
}

fn db_error(_: sqlx::Error) -> AppError {
    AppError::internal("CSV export could not be generated")
}
