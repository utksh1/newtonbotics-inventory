use axum::http::StatusCode;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::{
    error::AppError,
    services::{idempotency, inventory, inventory::StockAdjustmentInput},
};

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct IssueReportInput {
    pub component_id: Uuid,
    pub checkout_item_id: Option<Uuid>,
    pub description: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct IssueReceipt {
    pub id: Uuid,
    pub component_id: Uuid,
    pub component_name: String,
    pub checkout_item_id: Option<Uuid>,
    pub description: String,
    pub status: String,
    pub resolution_notes: Value,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct IssueDecisionInput {
    pub status: String,
    pub note: String,
    pub idempotency_key: String,
}

pub async fn report_issue(
    tx: &mut Transaction<'_, Postgres>,
    member_id: Uuid,
    input: IssueReportInput,
) -> Result<IssueReceipt, AppError> {
    let description = input.description.trim();
    if description.is_empty() || description.chars().count() > 2000 {
        return Err(validation("Describe the issue in 1 to 2000 characters"));
    }
    if let Some(checkout_item_id) = input.checkout_item_id {
        let item: Option<(Uuid, Uuid, i32)> = sqlx::query_as(
            "SELECT c.member_id, ci.component_id, \
                    ci.checked_out_quantity - ci.returned_working_quantity - ci.returned_damaged_quantity - ci.written_off_quantity \
             FROM checkout_items ci JOIN checkouts c ON c.id = ci.checkout_id \
             WHERE ci.id = $1 FOR SHARE OF ci, c",
        )
        .bind(checkout_item_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_error)?;
        if !item.is_some_and(|(owner_id, component_id, outstanding)| {
            owner_id == member_id && component_id == input.component_id && outstanding > 0
        }) {
            return Err(forbidden(
                "The checkout item is not an outstanding item on your account",
            ));
        }
    }
    let component_name: Option<String> =
        sqlx::query_scalar("SELECT name FROM components WHERE id = $1")
            .bind(input.component_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(db_error)?;
    let Some(component_name) = component_name else {
        return if input.checkout_item_id.is_some() {
            Err(forbidden(
                "The checkout item does not belong to that component",
            ))
        } else {
            Err(not_found("Component not found"))
        };
    };
    let id = Uuid::new_v4();
    let row: (DateTime<Utc>, DateTime<Utc>) = sqlx::query_as(
        "INSERT INTO issue_reports (id, component_id, member_id, checkout_item_id, description) \
         VALUES ($1, $2, $3, $4, $5) RETURNING created_at, updated_at",
    )
    .bind(id)
    .bind(input.component_id)
    .bind(member_id)
    .bind(input.checkout_item_id)
    .bind(description)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_error)?;
    Ok(IssueReceipt {
        id,
        component_id: input.component_id,
        component_name,
        checkout_item_id: input.checkout_item_id,
        description: description.to_owned(),
        status: "OPEN".into(),
        resolution_notes: json!([]),
        created_at: row.0,
        updated_at: row.1,
    })
}

pub async fn member_issues(pool: &PgPool, member_id: Uuid) -> Result<Value, AppError> {
    let rows: Vec<(Uuid, Uuid, String, Option<Uuid>, String, String, Value, DateTime<Utc>, DateTime<Utc>, Option<String>)> = sqlx::query_as(
        "SELECT i.id, i.component_id, c.name, i.checkout_item_id, i.description, i.status::text, i.resolution_notes, i.created_at, i.updated_at, ch.reference \
         FROM issue_reports i JOIN components c ON c.id = i.component_id \
         LEFT JOIN checkout_items ci ON ci.id = i.checkout_item_id LEFT JOIN checkouts ch ON ch.id = ci.checkout_id \
         WHERE i.member_id = $1 ORDER BY i.created_at DESC, i.id LIMIT 500",
    )
    .bind(member_id)
    .fetch_all(pool)
    .await
    .map_err(db_error)?;
    Ok(json!({
        "issues": rows.into_iter().map(|(id, component_id, component_name, checkout_item_id, description, status, resolution_notes, created_at, updated_at, checkout_reference)| json!({
            "id": id, "componentId": component_id, "componentName": component_name, "checkoutItemId": checkout_item_id,
            "checkoutReference": checkout_reference, "description": description, "status": status,
            "resolutionNotes": resolution_notes, "createdAt": created_at, "updatedAt": updated_at,
        })).collect::<Vec<_>>()
    }))
}

pub async fn admin_issues(pool: &PgPool) -> Result<Value, AppError> {
    let rows: Vec<(Uuid, Uuid, String, String, Uuid, String, Option<Uuid>, String, String, Value, DateTime<Utc>, DateTime<Utc>)> = sqlx::query_as(
        "SELECT i.id, i.member_id, m.name, m.student_id, i.component_id, c.name, i.checkout_item_id, i.description, i.status::text, i.resolution_notes, i.created_at, i.updated_at \
         FROM issue_reports i JOIN members m ON m.id = i.member_id JOIN components c ON c.id = i.component_id \
         ORDER BY (i.status <> 'RESOLVED') DESC, i.updated_at DESC, i.id LIMIT 1000",
    )
    .fetch_all(pool)
    .await
    .map_err(db_error)?;
    Ok(json!({
        "issues": rows.into_iter().map(|(id, member_id, member_name, student_id, component_id, component_name, checkout_item_id, description, status, resolution_notes, created_at, updated_at)| json!({
            "id": id, "memberId": member_id, "memberName": member_name, "studentId": student_id,
            "componentId": component_id, "componentName": component_name, "checkoutItemId": checkout_item_id,
            "description": description, "status": status, "resolutionNotes": resolution_notes,
            "createdAt": created_at, "updatedAt": updated_at,
        })).collect::<Vec<_>>()
    }))
}

pub async fn update_issue_status(
    tx: &mut Transaction<'_, Postgres>,
    issue_id: Uuid,
    admin_id: Uuid,
    input: IssueDecisionInput,
) -> Result<IssueReceipt, AppError> {
    let scope = format!("ADMIN:{admin_id}:issues:{issue_id}:status");
    if let Some((_, receipt)) =
        idempotency::replay::<IssueReceipt>(tx, &scope, &input.idempotency_key, &input).await?
    {
        return Ok(receipt);
    }
    let status = input.status.trim().to_ascii_uppercase();
    if !matches!(status.as_str(), "OPEN" | "UNDER_REVIEW" | "RESOLVED") {
        return Err(validation(
            "Issue status must be OPEN, UNDER_REVIEW, or RESOLVED",
        ));
    }
    let note = input.note.trim();
    if note.is_empty() || note.chars().count() > 1000 {
        return Err(validation("Add a resolution note up to 1000 characters"));
    }
    let row: Option<(Uuid, Option<Uuid>, String, String, Value, DateTime<Utc>, DateTime<Utc>)> = sqlx::query_as(
        "UPDATE issue_reports SET status = $2::issue_status, updated_at = now(), \
         resolution_notes = resolution_notes || jsonb_build_array(jsonb_build_object( \
             'status', $2, 'note', $3, 'adminId', $4::text, 'createdAt', now())) \
         WHERE id = $1 RETURNING component_id, checkout_item_id, description, status::text, resolution_notes, created_at, updated_at",
    )
    .bind(issue_id)
    .bind(&status)
    .bind(note)
    .bind(admin_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_error)?;
    let Some((
        component_id,
        checkout_item_id,
        description,
        status,
        resolution_notes,
        created_at,
        updated_at,
    )) = row
    else {
        return Err(not_found("Issue report not found"));
    };
    let component_name: String = sqlx::query_scalar("SELECT name FROM components WHERE id = $1")
        .bind(component_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_error)?;
    sqlx::query(
        "INSERT INTO audit_logs (id, actor_type, actor_id, action, target, reason, metadata) \
         VALUES ($1, 'ADMIN', $2, 'ISSUE_STATUS_UPDATED', $3, $4, $5)",
    )
    .bind(Uuid::new_v4())
    .bind(admin_id.to_string())
    .bind(format!("issue_reports:{issue_id}"))
    .bind(note)
    .bind(json!({ "status": status }))
    .execute(&mut **tx)
    .await
    .map_err(db_error)?;
    let receipt = IssueReceipt {
        id: issue_id,
        component_id,
        component_name,
        checkout_item_id,
        description,
        status,
        resolution_notes,
        created_at,
        updated_at,
    };
    idempotency::store(
        tx,
        &scope,
        &input.idempotency_key,
        &input,
        StatusCode::OK,
        &receipt,
    )
    .await?;
    Ok(receipt)
}

pub async fn record_repair(
    tx: &mut Transaction<'_, Postgres>,
    component_id: Uuid,
    quantity: i32,
    admin_id: Uuid,
    note: &str,
    idempotency_key: &str,
) -> Result<inventory::InventoryBalance, AppError> {
    let input = StockAdjustmentInput::Repair {
        component_id,
        quantity,
        reason: note.trim().to_owned(),
        idempotency_key: idempotency_key.to_owned(),
    };
    record_adjustment(tx, admin_id, idempotency_key, &input).await
}

pub async fn record_disposal(
    tx: &mut Transaction<'_, Postgres>,
    component_id: Uuid,
    quantity: i32,
    bucket: &str,
    admin_id: Uuid,
    reason: &str,
    idempotency_key: &str,
) -> Result<inventory::InventoryBalance, AppError> {
    let input = StockAdjustmentInput::Dispose {
        component_id,
        quantity,
        bucket: bucket.trim().to_ascii_lowercase(),
        reason: reason.trim().to_owned(),
        idempotency_key: idempotency_key.to_owned(),
    };
    record_adjustment(tx, admin_id, idempotency_key, &input).await
}

async fn record_adjustment(
    tx: &mut Transaction<'_, Postgres>,
    admin_id: Uuid,
    idempotency_key: &str,
    input: &StockAdjustmentInput,
) -> Result<inventory::InventoryBalance, AppError> {
    let scope = format!("ADMIN:{admin_id}:repairs-disposals");
    if let Some((_, receipt)) =
        idempotency::replay::<inventory::InventoryBalance>(tx, &scope, idempotency_key, input)
            .await?
    {
        return Ok(receipt);
    }
    let receipt = inventory::adjust_stock(tx, input, admin_id).await?;
    idempotency::store(tx, &scope, idempotency_key, input, StatusCode::OK, &receipt).await?;
    Ok(receipt)
}

fn validation(message: impl Into<String>) -> AppError {
    AppError::new(StatusCode::BAD_REQUEST, "VALIDATION_ERROR", message)
}

fn forbidden(message: impl Into<String>) -> AppError {
    AppError::new(StatusCode::FORBIDDEN, "FORBIDDEN", message)
}

fn not_found(message: impl Into<String>) -> AppError {
    AppError::new(StatusCode::NOT_FOUND, "NOT_FOUND", message)
}

fn db_error(_: impl std::fmt::Display) -> AppError {
    AppError::unavailable("Issue operation could not be completed")
}
