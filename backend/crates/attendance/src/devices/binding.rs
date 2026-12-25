//! A binding request for a new phone (card T-0242 slice 3, security S3-5, S3-6): the employee asks from the new phone;
//! the request goes through the approvals engine as built-in type [`BINDING_TYPE_CODE`] and the company's chain for that
//! type decides (T-0236 designer). No approver is assumed here, and the engine never lets the requester decide his own
//! request, even when he is his own manager.
//!
//! - The key hash comes from the request's own [`super::DEVICE_KEY_HEADER`], never from the body. Refused at creation
//!   when that key is ACTIVE for another employee (409 DEVICE_BOUND_TO_OTHER, nobody named) or already his (409
//!   ALREADY_BOUND); one open request per employee (409 REQUEST_OPEN).
//! - The request carries the platform and label as facts; never the key or its hash.
//! - Decided ([`decide`], job of [`crate::decision`]): approved → re-checked under a row lock; the key ACTIVE elsewhere
//!   meanwhile → FAILED, nothing else changes; otherwise his ACTIVE phone becomes REPLACED and this one ACTIVE. Rejected
//!   or cancelled → REJECTED / CANCELLED, nothing else changes.

use access::Caller;
use approvals::chain::{OnTimeout, StepActor, StepSpec};
use approvals::config::BuiltinType;
use approvals::requests::{CancelInput, SubmitInput};
use audit::{Action, Actor, AuditEvent, RequestMeta};
use db::TenantTx;
use kernel::{AppError, ErrorCode, FieldError};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{
    DEVICE_KEY_FIELD, Device, DeviceKey, DeviceOrigin, DevicePlatform, DeviceStatus, MAX_LABEL,
    device_columns, to_device,
};
use crate::{
    Attendance, MODULE, PUNCH_SELF, ensure_setup, field_error, query_failed, require_on_employee,
};

/// The approvals request type of a new phone.
pub const BINDING_TYPE_CODE: &str = "time.device_binding";
/// A binding request was sent (ids, platform; never the key).
pub const REQUESTED: Action = Action::new("time.device.request");
/// A binding request was withdrawn by its requester.
pub const WITHDRAWN: Action = Action::new("time.device.withdraw");
/// The decision of a binding request was applied (the job).
pub const DECIDED: Action = Action::new("time.device.decide");
const ENTITY_TYPE: &str = "time_device";

/// The built-in type. Default path: the direct manager (2 days, then escalate). The company changes it like any other
/// type; nothing here depends on who approves.
pub fn binding_type() -> BuiltinType {
    BuiltinType {
        code: BINDING_TYPE_CODE,
        module: MODULE,
        name_ar: "ربط جوال جديد",
        name_en: "New phone binding",
        default_steps: vec![StepSpec {
            actor: StepActor::DirectManager,
            membership_id: None,
            role_code: None,
            manager_level: Some(1),
            sla_days: 2,
            on_timeout: OnTimeout::Escalate,
            if_no_actor: None,
            reassign_to_membership_id: None,
        }],
    }
}

/// A binding request from the new phone. The key is the request's header, never a body field.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct BindingRequestInput {
    /// The phone's model name, e.g. "iPhone 15" (1–60 characters).
    pub label: String,
    pub platform: DevicePlatform,
}

fn conflict(field: &str, code: &str, message: &str) -> AppError {
    AppError {
        code: ErrorCode::Conflict,
        message: message.to_owned(),
        details: vec![field_error(field, code)],
    }
}

/// The key of the request: 400 `x_device_key` REQUIRED / INVALID_VALUE (never echoed).
pub fn required_key(header: Option<&str>) -> Result<DeviceKey, AppError> {
    let text = header.ok_or_else(|| {
        AppError::validation(vec![FieldError {
            field: DEVICE_KEY_FIELD.to_owned(),
            code: "REQUIRED".to_owned(),
        }])
    })?;
    DeviceKey::parse(text).ok_or_else(|| {
        AppError::validation(vec![FieldError {
            field: DEVICE_KEY_FIELD.to_owned(),
            code: "INVALID_VALUE".to_owned(),
        }])
    })
}

fn checked_label(label: &str) -> Result<&str, AppError> {
    let label = label.trim();
    if (1..=MAX_LABEL).contains(&label.chars().count()) && !label.chars().any(char::is_control) {
        Ok(label)
    } else {
        Err(AppError::validation(vec![field_error(
            "label",
            "INVALID_VALUE",
        )]))
    }
}

/// The caller's own employee with `time.punch.self` on him: 403 without the right, 404 when not linked.
pub(crate) async fn own_employee(tx: &mut TenantTx, caller: &Caller<'_>) -> Result<Uuid, AppError> {
    caller.grants(tx, PUNCH_SELF).await?;
    let employee = people::directory::employee_of_membership(tx, caller.principal.membership_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    require_on_employee(tx, caller, PUNCH_SELF, employee).await?;
    Ok(employee)
}

const KEY_OWNER: &str = "SELECT employee_id FROM time_devices WHERE tenant_id = $1 AND key_hash = $2 AND status = 'ACTIVE'";
const HAS_PENDING: &str = "SELECT EXISTS (SELECT 1 FROM time_devices \
     WHERE tenant_id = $1 AND employee_id = $2 AND status = 'PENDING')";
const INSERT_PENDING: &str = "INSERT INTO time_devices (tenant_id, employee_id, key_hash, platform, label, status, \
     origin) VALUES ($1, $2, $3, $4, $5, 'PENDING', 'REQUEST') RETURNING id";
const SET_APPROVAL: &str = "UPDATE time_devices SET approval_request_id = $3 \
     WHERE tenant_id = $1 AND id = $2 AND status = 'PENDING' AND approval_request_id IS NULL";
const LOAD: &str = concat!(
    "SELECT ",
    device_columns!(),
    " FROM time_devices d WHERE d.tenant_id = $1 AND d.id = $2"
);

pub(crate) async fn load(tx: &mut TenantTx, id: Uuid) -> Result<Option<Device>, AppError> {
    let row = sqlx::query(LOAD)
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(query_failed("read a phone"))?;
    row.as_ref()
        .map(to_device)
        .transpose()
        .map_err(query_failed("read a phone"))
}

async fn record(
    tx: &mut TenantTx,
    actor: &Actor,
    meta: &RequestMeta,
    action: Action,
    id: Uuid,
    (before, after): (Option<Value>, Value),
) -> Result<(), AppError> {
    audit::record(
        tx,
        actor,
        meta,
        AuditEvent {
            action,
            entity_type: ENTITY_TYPE,
            entity_id: Some(id),
            before,
            after: Some(after),
        },
    )
    .await?;
    Ok(())
}

/// `POST /v1/me/devices/binding-requests`: needs `time.punch.self` on himself (a member with no employee: 404) and the
/// approvals submit right. `key` = the raw header value. Answers the PENDING row.
pub async fn request(
    module: &Attendance,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    key: Option<&str>,
    input: &BindingRequestInput,
) -> Result<Device, AppError> {
    let key = required_key(key)?;
    let label = checked_label(&input.label)?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let employee = own_employee(&mut tx, caller).await?;
    ensure_setup(&mut tx).await?;
    // His requests are counted one after the other.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('time.device:' || $1::text, 0))")
        .bind(employee)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("lock the phones of an employee"))?;
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let hash = key.hash_in(tenant);
    let owner: Option<Uuid> = sqlx::query_scalar(KEY_OWNER)
        .bind(tenant)
        .bind(hash.as_slice())
        .fetch_optional(&mut *tx)
        .await
        .map_err(query_failed("read the owner of a phone key"))?;
    match owner {
        Some(owner) if owner == employee => {
            return Err(conflict(
                DEVICE_KEY_FIELD,
                "ALREADY_BOUND",
                "This phone is already bound to you.",
            ));
        }
        Some(_) => {
            return Err(conflict(
                DEVICE_KEY_FIELD,
                "DEVICE_BOUND_TO_OTHER",
                "This phone is linked to another account.",
            ));
        }
        None => {}
    }
    let pending: bool = sqlx::query_scalar(HAS_PENDING)
        .bind(tenant)
        .bind(employee)
        .fetch_one(&mut *tx)
        .await
        .map_err(query_failed("check open binding requests"))?;
    if pending {
        return Err(conflict(
            "status",
            "REQUEST_OPEN",
            "A binding request is already waiting. Withdraw it first.",
        ));
    }
    // The row first (the database makes its id), then the approval request naming it, then the row names the request.
    let id: Uuid = sqlx::query_scalar(INSERT_PENDING)
        .bind(tenant)
        .bind(employee)
        .bind(hash.as_slice())
        .bind(input.platform.db_value())
        .bind(label)
        .fetch_one(&mut *tx)
        .await
        .map_err(query_failed("insert a binding request"))?;
    let approval = approvals::requests::submit_in(
        &module.approvals,
        &mut tx,
        caller,
        meta,
        &SubmitInput {
            request_type_code: BINDING_TYPE_CODE.to_owned(),
            subject_ref: Some(employee),
            entity_ref: Some(id),
            facts: Some(json!({ "platform": input.platform.db_value(), "label": label })),
        },
    )
    .await?;
    sqlx::query(SET_APPROVAL)
        .bind(tenant)
        .bind(id)
        .bind(approval.id)
        .execute(&mut *tx)
        .await
        .map_err(query_failed(
            "link a binding request to its approval request",
        ))?;
    let after = json!({
        "employee_id": employee, "platform": input.platform.db_value(), "approval_request_id": approval.id,
        "origin": DeviceOrigin::Request.db_value(),
    });
    let actor = Actor::from_principal(&caller.principal);
    record(&mut tx, &actor, meta, REQUESTED, id, (None, after)).await?;
    let created = load(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    tx.commit().await?;
    Ok(created)
}

/// `DELETE /v1/me/devices/binding-requests/{request_id}`: the requester withdraws his PENDING request; its approval
/// request is cancelled (the type's cancel rules apply). Someone else's or unknown: 404; no longer pending: 409
/// NOT_PENDING. The approvals event moves the row too, so a second call answers the same.
pub async fn withdraw(
    module: &Attendance,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
) -> Result<(), AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let employee = own_employee(&mut tx, caller).await?;
    let owner: Option<Uuid> =
        sqlx::query_scalar("SELECT employee_id FROM time_devices WHERE tenant_id = $1 AND id = $2")
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(query_failed("read a binding request"))?;
    if owner != Some(employee) {
        return Err(AppError::not_found());
    }
    let device = load(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    tx.commit().await?;
    let Some(approval) = device.approval_request_id else {
        return Err(AppError::not_found());
    };
    if device.status != DeviceStatus::Pending {
        return Err(conflict(
            "status",
            "NOT_PENDING",
            "This binding request is no longer waiting.",
        ));
    }
    approvals::requests::cancel(
        &module.approvals,
        caller,
        meta,
        approval,
        &CancelInput { comment: None },
    )
    .await?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    if moved(&mut tx, id, DeviceStatus::Cancelled).await? {
        let change = (
            Some(json!({ "status": DeviceStatus::Pending.db_value() })),
            json!({ "status": DeviceStatus::Cancelled.db_value(), "employee_id": employee }),
        );
        let actor = Actor::from_principal(&caller.principal);
        record(&mut tx, &actor, meta, WITHDRAWN, id, change).await?;
    }
    tx.commit().await?;
    Ok(())
}

/// PENDING → `to` (not ACTIVE). False when it was no longer pending.
async fn moved(tx: &mut TenantTx, id: Uuid, to: DeviceStatus) -> Result<bool, AppError> {
    let moved: Option<Uuid> = sqlx::query_scalar(
        "UPDATE time_devices SET status = $3, ended_at = now() \
         WHERE tenant_id = $1 AND id = $2 AND status = 'PENDING' RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(to.db_value())
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("end a binding request"))?;
    Ok(moved.is_some())
}

/// The decision the approvals engine reached on a binding request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BindingDecision {
    Approved,
    Rejected,
    Cancelled,
}

/// Applies the decision of approval request `request` on binding request `id` (job [`crate::decision`]). `None`: no
/// pending binding request of that approval request (another record, or applied before). Otherwise the status the row
/// ended in (an approved request whose key is bound elsewhere meanwhile ends FAILED).
pub(crate) async fn decide(
    tx: &mut TenantTx,
    (id, request): (Uuid, Uuid),
    decision: BindingDecision,
) -> Result<Option<DeviceStatus>, AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let row: Option<(Uuid, Vec<u8>)> = sqlx::query_as(
        "SELECT employee_id, key_hash FROM time_devices \
         WHERE tenant_id = $1 AND id = $2 AND approval_request_id = $3 AND status = 'PENDING' FOR UPDATE",
    )
    .bind(tenant)
    .bind(id)
    .bind(request)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("lock a binding request"))?;
    let Some((employee, hash)) = row else {
        return Ok(None);
    };
    let status = match decision {
        BindingDecision::Rejected => DeviceStatus::Rejected,
        BindingDecision::Cancelled => DeviceStatus::Cancelled,
        BindingDecision::Approved => approve(tx, id, employee, &hash).await?,
    };
    if status != DeviceStatus::Active {
        moved(tx, id, status).await?;
    }
    let change = (
        Some(json!({ "status": DeviceStatus::Pending.db_value() })),
        json!({ "status": status.db_value(), "employee_id": employee }),
    );
    record(
        tx,
        &Actor::System,
        &RequestMeta::default(),
        DECIDED,
        id,
        change,
    )
    .await?;
    Ok(Some(status))
}

/// The approved phone becomes his ACTIVE one, unless its key is ACTIVE already (for anyone): then FAILED.
async fn approve(
    tx: &mut TenantTx,
    id: Uuid,
    employee: Uuid,
    hash: &[u8],
) -> Result<DeviceStatus, AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    // Every ACTIVE row of this key or of this employee, locked: nothing binds them while the decision is applied.
    let active: Vec<(Uuid, Uuid, bool)> = sqlx::query_as(
        "SELECT id, employee_id, key_hash = $3 FROM time_devices \
         WHERE tenant_id = $1 AND status = 'ACTIVE' AND (key_hash = $3 OR employee_id = $2) FOR UPDATE",
    )
    .bind(tenant)
    .bind(employee)
    .bind(hash)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("lock the bound phones"))?;
    if active.iter().any(|(_, _, same_key)| *same_key) {
        return Ok(DeviceStatus::Failed);
    }
    for (old, _, _) in &active {
        sqlx::query(
            "UPDATE time_devices SET status = 'REPLACED', ended_at = now() WHERE tenant_id = $1 AND id = $2",
        )
        .bind(tenant)
        .bind(old)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("replace a bound phone"))?;
    }
    sqlx::query(
        "UPDATE time_devices SET status = 'ACTIVE', bound_at = now(), \
         last_seen_on = (now() AT TIME ZONE 'Asia/Riyadh')::date WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tenant)
    .bind(id)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("bind an approved phone"))?;
    Ok(DeviceStatus::Active)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_path_is_valid_and_names_nobody() {
        let builtin = binding_type();
        assert!(approvals::chain::validate_steps(&builtin.default_steps).is_ok());
        assert!(
            builtin
                .default_steps
                .iter()
                .all(|step| step.membership_id.is_none())
        );
        assert_eq!(builtin.code, BINDING_TYPE_CODE);
        assert_eq!(builtin.module, MODULE);
    }

    #[test]
    fn the_key_header_is_required_and_never_echoed() {
        let missing = required_key(None).unwrap_err();
        assert_eq!(missing.details[0].field, "x_device_key");
        assert_eq!(missing.details[0].code, "REQUIRED");
        let bad = required_key(Some("short-key")).unwrap_err();
        assert_eq!(bad.details[0].code, "INVALID_VALUE");
        assert!(!bad.message.contains("short-key"));
    }

    #[test]
    fn a_label_has_1_to_60_visible_characters() {
        assert_eq!(checked_label("  iPhone 15 ").unwrap(), "iPhone 15");
        assert!(checked_label("").is_err());
        assert!(checked_label("   ").is_err());
        assert!(checked_label(&"x".repeat(61)).is_err());
        assert!(checked_label(&"ج".repeat(60)).is_ok());
        assert!(checked_label("a\u{0007}b").is_err());
    }
}
