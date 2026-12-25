//! The phones of one employee: his own list, and HR's list and release (card T-0242 slice 3, security S3-7).
//!
//! HR needs `time.device.manage` (403 without it anywhere) and a reach covering the employee: an employee out of reach,
//! of another company or unknown is one 404. A release needs a reason (3–300 characters, kept on the row, never logged
//! or audited) and is audited; the employee's next phone request binds again by itself.

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use db::TenantTx;
use kernel::AppError;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tenancy::settings::DeviceBindingMode;
use uuid::Uuid;

use super::binding::{load, own_employee};
use super::{Device, DeviceKey, DeviceStatus, device_columns, to_device};
use crate::{Attendance, DEVICE_MANAGE, employee_target, field_error, invalid, query_failed};

/// HR released a bound phone (ids only; the reason stays on the row).
pub const RELEASED: Action = Action::new("time.device.release");
/// At most this many rows of one employee are listed, newest first.
pub const MAX_LISTED: i64 = 50;

/// The caller's own phones and the company's mode.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct MyDevices {
    pub mode: DeviceBindingMode,
    /// The row of the phone this request came from (its key), when there is one.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub this_device_id: Option<Uuid>,
    /// Newest first, at most 50: the bound phone, a waiting request and the ended rows.
    pub items: Vec<Device>,
}

/// One phone as HR sees it: the employee's row and the release reason.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EmployeeDevice {
    pub device: Device,
    /// Why HR released it (RELEASED only).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub release_reason: Option<String>,
}

/// An employee's phones as HR sees them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EmployeeDevices {
    pub employee_id: Uuid,
    pub mode: DeviceBindingMode,
    /// Newest first, at most 50.
    pub items: Vec<EmployeeDevice>,
}

/// HR's release of a bound phone.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct DeviceReleaseInput {
    /// Why (3–300 characters). Kept on the row; never logged or audited.
    pub reason: String,
}

const OF_EMPLOYEE: &str = concat!(
    "SELECT ",
    device_columns!(),
    ", d.release_reason, (d.key_hash = $3) AS this_device FROM time_devices d \
     WHERE d.tenant_id = $1 AND d.employee_id = $2 ORDER BY d.requested_at DESC, d.id DESC LIMIT $4"
);

/// The rows of `employee`, with whether each is the phone of `hash` and its release reason.
async fn rows_of(
    tx: &mut TenantTx,
    employee: Uuid,
    hash: Option<[u8; 32]>,
) -> Result<Vec<(EmployeeDevice, bool)>, AppError> {
    let rows = sqlx::query(OF_EMPLOYEE)
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(employee)
        .bind(hash.as_ref().map(<[u8; 32]>::as_slice))
        .bind(MAX_LISTED)
        .fetch_all(&mut **tx)
        .await
        .map_err(query_failed("list the phones of an employee"))?;
    rows.iter()
        .map(|row| {
            use sqlx::Row;
            let device = to_device(row)?;
            let release_reason: Option<String> = row.try_get("release_reason")?;
            let this: Option<bool> = row.try_get("this_device")?;
            Ok((
                EmployeeDevice {
                    device,
                    release_reason,
                },
                this == Some(true),
            ))
        })
        .collect::<Result<Vec<_>, sqlx::Error>>()
        .map_err(query_failed("read a phone"))
}

/// `GET /v1/me/devices`: needs `time.punch.self` on himself (a member with no employee: 404). `key` = the raw header
/// value of this request, to mark the phone it came from.
pub async fn mine(
    module: &Attendance,
    caller: &Caller<'_>,
    key: Option<&str>,
) -> Result<MyDevices, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let employee = own_employee(&mut tx, caller).await?;
    let mode = tenancy::settings::device_binding_mode(&mut tx).await?;
    let hash = key
        .and_then(DeviceKey::parse)
        .map(|key| key.hash_in(*tx.tenant().tenant_id.as_uuid()));
    let rows = rows_of(&mut tx, employee, hash).await?;
    tx.commit().await?;
    let this_device_id = rows
        .iter()
        .find(|(row, this)| *this && row.device.status == DeviceStatus::Active)
        .or_else(|| rows.iter().find(|(_, this)| *this))
        .map(|(row, _)| row.device.id);
    Ok(MyDevices {
        mode,
        this_device_id,
        items: rows.into_iter().map(|(row, _)| row.device).collect(),
    })
}

/// `time.device.manage` covering `employee_id`: 403 without the right anywhere; unknown or out of reach: 404.
async fn reach(tx: &mut TenantTx, caller: &Caller<'_>, employee_id: Uuid) -> Result<(), AppError> {
    let grants = caller.grants(tx, DEVICE_MANAGE).await?;
    let (_, target) = employee_target(tx, employee_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    if grants.covers(&caller.principal, &target) {
        Ok(())
    } else {
        Err(AppError::not_found())
    }
}

/// `GET /v1/time/employees/{employee_id}/devices`.
pub async fn of_employee(
    module: &Attendance,
    caller: &Caller<'_>,
    employee_id: Uuid,
) -> Result<EmployeeDevices, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    reach(&mut tx, caller, employee_id).await?;
    let mode = tenancy::settings::device_binding_mode(&mut tx).await?;
    let rows = rows_of(&mut tx, employee_id, None).await?;
    tx.commit().await?;
    Ok(EmployeeDevices {
        employee_id,
        mode,
        items: rows.into_iter().map(|(row, _)| row).collect(),
    })
}

/// `POST /v1/time/employees/{employee_id}/devices/{device_id}/release`: the employee's ACTIVE phone becomes RELEASED.
/// Another employee's phone or unknown: 404; not ACTIVE: 409 `status` NOT_ACTIVE. Audited (ids only).
pub async fn release(
    module: &Attendance,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    (employee_id, device_id): (Uuid, Uuid),
    input: &DeviceReleaseInput,
) -> Result<EmployeeDevice, AppError> {
    let reason = input.reason.trim();
    if !(3..=300).contains(&reason.chars().count()) {
        return Err(invalid("reason", "INVALID_LENGTH"));
    }
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    reach(&mut tx, caller, employee_id).await?;
    let current: Option<String> = sqlx::query_scalar(
        "SELECT status FROM time_devices WHERE tenant_id = $1 AND id = $2 AND employee_id = $3 FOR UPDATE",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(device_id)
    .bind(employee_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("lock a phone"))?;
    let status = current.ok_or_else(AppError::not_found)?;
    if status != DeviceStatus::Active.db_value() {
        return Err(AppError {
            code: kernel::ErrorCode::Conflict,
            message: "Only the bound phone can be released.".to_owned(),
            details: vec![field_error("status", "NOT_ACTIVE")],
        });
    }
    sqlx::query(
        "UPDATE time_devices SET status = 'RELEASED', ended_at = now(), released_by_membership_id = $3, \
         release_reason = $4 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(device_id)
    .bind(caller.principal.membership_id)
    .bind(reason)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("release a phone"))?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: RELEASED,
            entity_type: "time_device",
            entity_id: Some(device_id),
            before: Some(json!({ "status": DeviceStatus::Active.db_value() })),
            after: Some(json!({
                "status": DeviceStatus::Released.db_value(), "employee_id": employee_id,
            })),
        },
    )
    .await?;
    let device = load(&mut tx, device_id)
        .await?
        .ok_or_else(AppError::internal)?;
    tx.commit().await?;
    Ok(EmployeeDevice {
        device,
        release_reason: Some(reason.to_owned()),
    })
}
