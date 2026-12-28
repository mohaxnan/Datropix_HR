//! Business contact data of an employee (T-0200): work e-mail, phone and extension. Part of the
//! ordinary file (`people.employee.*`). The work e-mail is unique among the ACTIVE employees.

use audit::{Action, Actor, AuditEvent, RequestMeta};
use db::TenantTx;
use kernel::AppError;
use serde::{Deserialize, Serialize};
use sqlx::Row;
use uuid::Uuid;

use crate::common::{
    Check, compact_upper, email_form, is_email, is_extension, is_mobile, query_failed, trimmed,
    write_failed,
};
use crate::employees::lock;
use crate::personal::changed;
use crate::{Ctx, EMPLOYEE_READ, EMPLOYEE_WRITE};

pub const CONTACT_UPDATE: Action = Action::new("people.employee_contact.update");

/// Business contact data of an employee; every field may be unknown (null).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EmployeeContact {
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub work_email: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub work_phone: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub work_phone_extension: Option<String>,
}

/// Full replace of the business contact data; a missing field is cleared.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct EmployeeContactInput {
    /// Stored in lower case. 409 DUPLICATE when another active employee has it.
    pub work_email: Option<String>,
    /// 8–15 digits, optionally starting with `+`.
    pub work_phone: Option<String>,
    /// 1–6 digits; needs a work phone.
    pub work_phone_extension: Option<String>,
}

/// Needs `people.employee.read`. 404 when the employee is not one of the company's.
pub async fn get(ctx: &Ctx<'_>, employee_id: Uuid) -> Result<EmployeeContact, AppError> {
    let mut tx = ctx.begin(EMPLOYEE_READ).await?;
    let contact = find(&mut tx, employee_id).await?;
    tx.commit().await?;
    Ok(contact)
}

/// Needs `people.employee.write`. Audited (names of the changed fields).
pub async fn update(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
    input: &EmployeeContactInput,
) -> Result<EmployeeContact, AppError> {
    let mut tx = ctx.begin(EMPLOYEE_WRITE).await?;
    let after = update_in(&mut tx, ctx, meta, employee_id, input).await?;
    tx.commit().await?;
    Ok(after)
}

/// [`update`] in the caller's transaction, after his check of `people.employee.write` (T-0151: many files from
/// one Excel file).
pub(crate) async fn update_in(
    tx: &mut TenantTx,
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
    input: &EmployeeContactInput,
) -> Result<EmployeeContact, AppError> {
    let mut check = Check::default();
    let after = EmployeeContact {
        work_email: check.opt_format("work_email", &input.work_email, email_form, is_email),
        work_phone: check.opt_format("work_phone", &input.work_phone, compact_upper, is_mobile),
        work_phone_extension: check.opt_format(
            "work_phone_extension",
            &input.work_phone_extension,
            trimmed,
            is_extension,
        ),
    };
    if after.work_phone_extension.is_some() && after.work_phone.is_none() {
        check.fail("work_phone", "REQUIRED");
    }
    check.finish()?;
    lock(tx, employee_id).await?;
    let before = find(tx, employee_id).await?;
    let fields = changed(&[
        ("work_email", before.work_email != after.work_email),
        ("work_phone", before.work_phone != after.work_phone),
        (
            "work_phone_extension",
            before.work_phone_extension != after.work_phone_extension,
        ),
    ]);
    if !fields.is_empty() {
        sqlx::query(
            "UPDATE employees SET work_email = $3, work_phone = $4, work_phone_extension = $5 \
             WHERE tenant_id = $1 AND id = $2",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(employee_id)
        .bind(&after.work_email)
        .bind(&after.work_phone)
        .bind(&after.work_phone_extension)
        .execute(&mut **tx)
        .await
        .map_err(write_failed(
            "update employee contact",
            &[("work_email", "work_email")],
        ))?;
        audit::record(
            tx,
            &Actor::from_principal(&ctx.caller.principal),
            meta,
            AuditEvent {
                action: CONTACT_UPDATE,
                entity_type: "employee",
                entity_id: Some(employee_id),
                before: None,
                after: Some(serde_json::json!({ "changed_fields": fields })),
            },
        )
        .await?;
    }
    Ok(after)
}

/// The stored contact data; 404 unless the employee is one of the company's.
pub(crate) async fn find(
    tx: &mut TenantTx,
    employee_id: Uuid,
) -> Result<EmployeeContact, AppError> {
    let row = sqlx::query(
        "SELECT work_email, work_phone, work_phone_extension FROM employees \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find employee contact"))?
    .ok_or_else(AppError::not_found)?;
    let read = || -> Result<EmployeeContact, sqlx::Error> {
        Ok(EmployeeContact {
            work_email: row.try_get("work_email")?,
            work_phone: row.try_get("work_phone")?,
            work_phone_extension: row.try_get("work_phone_extension")?,
        })
    };
    read().map_err(query_failed("read employee contact"))
}
