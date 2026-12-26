//! Education and professional licences of an employee (T-0200). Part of the ordinary file
//! (`people.employee.*`).

use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::NaiveDate;
use db::TenantTx;
use kernel::{AppError, CivilDate};
use serde::{Deserialize, Serialize};
use sqlx::Row;
use uuid::Uuid;

use crate::common::{
    Check, conflict, db_text, is_country, query_failed, today, trimmed, write_failed,
};
use crate::employees::{ensure_exists, lock};
use crate::{Ctx, EMPLOYEE_READ, EMPLOYEE_WRITE};

pub const QUALIFICATION_CREATE: Action = Action::new("people.qualification.create");
pub const QUALIFICATION_UPDATE: Action = Action::new("people.qualification.update");
pub const QUALIFICATION_DELETE: Action = Action::new("people.qualification.delete");
/// Qualifications of one employee.
pub const MAX_QUALIFICATIONS: i64 = 50;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum QualificationLevel {
    Secondary,
    Diploma,
    Bachelor,
    HigherDiploma,
    Master,
    Doctorate,
    ProfessionalLicense,
    Training,
    Other,
}

db_text!(QualificationLevel {
    Secondary => "SECONDARY",
    Diploma => "DIPLOMA",
    Bachelor => "BACHELOR",
    HigherDiploma => "HIGHER_DIPLOMA",
    Master => "MASTER",
    Doctorate => "DOCTORATE",
    ProfessionalLicense => "PROFESSIONAL_LICENSE",
    Training => "TRAINING",
    Other => "OTHER",
});

/// The writable fields of a qualification (create and full replace).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct QualificationInput {
    pub level: QualificationLevel,
    /// What was studied or licensed, 1–200 characters.
    pub subject: String,
    /// 1–200 characters.
    pub institution: Option<String>,
    /// ISO 3166-1 alpha-3.
    pub country: Option<String>,
    /// Not in the future.
    pub obtained_on: Option<CivilDate>,
    /// When a licence ends; not before `obtained_on`.
    pub expires_on: Option<CivilDate>,
}

/// A qualification of an employee.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Qualification {
    pub id: Uuid,
    pub level: QualificationLevel,
    pub subject: String,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub institution: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub country: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub obtained_on: Option<CivilDate>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub expires_on: Option<CivilDate>,
}

/// An employee's qualifications, latest first (without a date last).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct QualificationList {
    pub items: Vec<Qualification>,
}

/// Needs `people.employee.read`. 404 for an unknown employee.
pub async fn list(ctx: &Ctx<'_>, employee_id: Uuid) -> Result<QualificationList, AppError> {
    let mut tx = ctx.begin(EMPLOYEE_READ).await?;
    ensure_exists(&mut tx, employee_id).await?;
    let items = read(&mut tx, employee_id, None).await?;
    tx.commit().await?;
    Ok(QualificationList { items })
}

/// Needs `people.employee.write`. 409 LIMIT_REACHED at [`MAX_QUALIFICATIONS`]. Audited.
pub async fn create(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
    input: &QualificationInput,
) -> Result<Qualification, AppError> {
    let mut tx = ctx.begin(EMPLOYEE_WRITE).await?;
    let after = create_in(&mut tx, ctx, meta, employee_id, input).await?;
    tx.commit().await?;
    Ok(after)
}

/// [`create`] in the caller's transaction, after his check of `people.employee.write` (T-0264 S2: publishing a new hire's file).
pub(crate) async fn create_in(
    tx: &mut TenantTx,
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
    input: &QualificationInput,
) -> Result<Qualification, AppError> {
    let input = validate(tx, input).await?;
    lock(tx, employee_id).await?;
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM employee_qualifications WHERE tenant_id = $1 AND employee_id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("count qualifications"))?;
    if count >= MAX_QUALIFICATIONS {
        return Err(conflict(
            "qualifications",
            "LIMIT_REACHED",
            "The employee already has the maximum number of qualifications.",
        ));
    }
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO employee_qualifications (tenant_id, employee_id, level, subject, institution, \
           country, obtained_on, expires_on) VALUES ($1, $2, $3, $4, $5, $6, $7, $8) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(input.level.db_value())
    .bind(&input.subject)
    .bind(&input.institution)
    .bind(&input.country)
    .bind(input.obtained_on.map(|date| date.as_naive()))
    .bind(input.expires_on.map(|date| date.as_naive()))
    .fetch_one(&mut **tx)
    .await
    .map_err(write_failed("create qualification", &[]))?;
    let after = find(tx, employee_id, id).await?;
    let values = (None, Some(snapshot(employee_id, &after)));
    record(tx, ctx, meta, QUALIFICATION_CREATE, id, values).await?;
    Ok(after)
}

/// Replaces every field. Needs `people.employee.write`. Audited when something changes.
pub async fn update(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
    id: Uuid,
    input: &QualificationInput,
) -> Result<Qualification, AppError> {
    let mut tx = ctx.begin(EMPLOYEE_WRITE).await?;
    let input = validate(&mut tx, input).await?;
    lock(&mut tx, employee_id).await?;
    let before = find(&mut tx, employee_id, id).await?;
    sqlx::query(
        "UPDATE employee_qualifications SET level = $3, subject = $4, institution = $5, country = $6, \
           obtained_on = $7, expires_on = $8 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(input.level.db_value())
    .bind(&input.subject)
    .bind(&input.institution)
    .bind(&input.country)
    .bind(input.obtained_on.map(|date| date.as_naive()))
    .bind(input.expires_on.map(|date| date.as_naive()))
    .execute(&mut *tx)
    .await
    .map_err(write_failed("update qualification", &[]))?;
    let after = find(&mut tx, employee_id, id).await?;
    if before != after {
        let values = (
            Some(snapshot(employee_id, &before)),
            Some(snapshot(employee_id, &after)),
        );
        record(&mut tx, ctx, meta, QUALIFICATION_UPDATE, id, values).await?;
    }
    tx.commit().await?;
    Ok(after)
}

/// Needs `people.employee.write`. Audited.
pub async fn delete(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
    id: Uuid,
) -> Result<(), AppError> {
    let mut tx = ctx.begin(EMPLOYEE_WRITE).await?;
    let before = find(&mut tx, employee_id, id).await?;
    sqlx::query("DELETE FROM employee_qualifications WHERE tenant_id = $1 AND id = $2")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(write_failed("delete qualification", &[]))?;
    let values = (Some(snapshot(employee_id, &before)), None);
    record(&mut tx, ctx, meta, QUALIFICATION_DELETE, id, values).await?;
    tx.commit().await?;
    Ok(())
}

pub(crate) async fn validate(
    tx: &mut TenantTx,
    input: &QualificationInput,
) -> Result<QualificationInput, AppError> {
    let today = today(tx).await?;
    let mut check = Check::default();
    let obtained = input.obtained_on.map(|date| date.as_naive());
    let expires = input.expires_on.map(|date| date.as_naive());
    if obtained.is_some_and(|date| date > today) {
        check.fail("obtained_on", "IN_FUTURE");
    }
    if let (Some(obtained), Some(expires)) = (obtained, expires)
        && expires < obtained
    {
        check.fail("expires_on", "BEFORE_OBTAINED_ON");
    }
    let validated = QualificationInput {
        level: input.level,
        subject: check.text("subject", &input.subject, 200),
        institution: check.opt_text("institution", &input.institution, 200),
        country: check.opt_format("country", &input.country, trimmed, is_country),
        obtained_on: input.obtained_on,
        expires_on: input.expires_on,
    };
    check.finish()?;
    Ok(validated)
}

async fn find(tx: &mut TenantTx, employee_id: Uuid, id: Uuid) -> Result<Qualification, AppError> {
    read(tx, employee_id, Some(id))
        .await?
        .pop()
        .ok_or_else(AppError::not_found)
}

async fn read(
    tx: &mut TenantTx,
    employee_id: Uuid,
    id: Option<Uuid>,
) -> Result<Vec<Qualification>, AppError> {
    let rows = sqlx::query(
        "SELECT id, level, subject, institution, country, obtained_on, expires_on \
         FROM employee_qualifications \
         WHERE tenant_id = $1 AND employee_id = $2 AND ($3::uuid IS NULL OR id = $3) \
         ORDER BY obtained_on DESC NULLS LAST, created_at DESC, id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read qualifications"))?;
    rows.iter()
        .map(to_qualification)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("read qualification"))
}

fn to_qualification(row: &sqlx::postgres::PgRow) -> Result<Qualification, sqlx::Error> {
    let level: String = row.try_get("level")?;
    let obtained_on: Option<NaiveDate> = row.try_get("obtained_on")?;
    let expires_on: Option<NaiveDate> = row.try_get("expires_on")?;
    Ok(Qualification {
        id: row.try_get("id")?,
        level: QualificationLevel::from_db(&level)?,
        subject: row.try_get("subject")?,
        institution: row.try_get("institution")?,
        country: row.try_get("country")?,
        obtained_on: obtained_on.map(CivilDate::from_naive),
        expires_on: expires_on.map(CivilDate::from_naive),
    })
}

fn snapshot(employee_id: Uuid, value: &Qualification) -> serde_json::Value {
    serde_json::json!({
        "employee_id": employee_id,
        "level": value.level,
        "subject": value.subject,
        "institution": value.institution,
        "country": value.country,
        "obtained_on": value.obtained_on,
        "expires_on": value.expires_on,
    })
}

async fn record(
    tx: &mut TenantTx,
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    action: Action,
    id: Uuid,
    (before, after): (Option<serde_json::Value>, Option<serde_json::Value>),
) -> Result<(), AppError> {
    let event = AuditEvent {
        action,
        entity_type: "employee_qualification",
        entity_id: Some(id),
        before,
        after,
    };
    audit::record(
        tx,
        &Actor::from_principal(&ctx.caller.principal),
        meta,
        event,
    )
    .await?;
    Ok(())
}
