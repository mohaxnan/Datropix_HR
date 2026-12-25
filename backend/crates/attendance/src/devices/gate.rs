//! The check of one phone request (card T-0242 slice 3, security F2 / S3-1, S3-3, S3-4). The api's device layer calls
//! [`check_phone`] for every request of a `MOBILE_APP` session and decides from the answer; a `WEB` session never comes
//! here.
//!
//! Order: the company's mode (`OFF`: nothing is checked or bound) → the key's format (none or malformed: not bound) →
//! the caller's employee (none: not bound) → the key's ACTIVE row in this company, under RLS (his: bound; another
//! employee's: bound to other) → he has an ACTIVE phone already (not bound) → otherwise this key becomes his phone
//! (first bind). Two parallel first binds end with one ACTIVE row: the partial unique indexes of migration 0080 decide,
//! the loser reads the winner. The answer to the client never names the other employee or his phone.

use access::Principal;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use db::{Database, TenantTx};
use kernel::{AppError, ErrorCode, FieldError};
use serde_json::json;
use tenancy::settings::DeviceBindingMode;
use uuid::Uuid;

use super::{DEVICE_KEY_FIELD, DeviceKey, DeviceOrigin};
use crate::query_failed;

/// Audit action of a phone bound by itself on its first request (ids and origin only).
pub const FIRST_BOUND: Action = Action::new("time.device.bind");

/// What the gate found for one request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceVerdict {
    /// A `WEB` session, or the company's mode is `OFF`: binding does not apply.
    NotApplicable,
    /// The key is the caller's ACTIVE phone.
    Bound { device_id: Uuid },
    /// No key, a malformed key, a member with no employee, or a key that is not his ACTIVE phone while he has one.
    NotBound,
    /// The key is the ACTIVE phone of another employee of the company.
    BoundToOther,
}

/// The company's mode and the verdict of this request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeviceCheck {
    pub mode: DeviceBindingMode,
    pub verdict: DeviceVerdict,
}

impl DeviceCheck {
    /// The answer of a `WEB` session: never bound, never checked.
    pub const WEB: DeviceCheck = DeviceCheck {
        mode: DeviceBindingMode::Off,
        verdict: DeviceVerdict::NotApplicable,
    };

    /// The bound phone, when there is one.
    pub const fn device_id(&self) -> Option<Uuid> {
        match self.verdict {
            DeviceVerdict::Bound { device_id } => Some(device_id),
            _ => None,
        }
    }

    /// The refusal of a route outside the allow-list: only in `BLOCK_APP` and only for a phone that is not bound.
    pub fn blocks_app(&self) -> Option<AppError> {
        if self.mode != DeviceBindingMode::BlockApp {
            return None;
        }
        unbound_refusal(self.verdict)
    }
}

/// The 403 of a phone that is not bound (`x_device_key` DEVICE_NOT_BOUND / DEVICE_BOUND_TO_OTHER); `None` when the
/// verdict lets the request through. Names nobody.
pub fn unbound_refusal(verdict: DeviceVerdict) -> Option<AppError> {
    let (code, message) = match verdict {
        DeviceVerdict::NotApplicable | DeviceVerdict::Bound { .. } => return None,
        DeviceVerdict::NotBound => (
            "DEVICE_NOT_BOUND",
            "This phone is not bound to you. Ask for this phone to be bound.",
        ),
        DeviceVerdict::BoundToOther => (
            "DEVICE_BOUND_TO_OTHER",
            "This phone is linked to another account.",
        ),
    };
    Some(AppError {
        code: ErrorCode::Forbidden,
        message: message.to_owned(),
        details: vec![FieldError {
            field: DEVICE_KEY_FIELD.to_owned(),
            code: code.to_owned(),
        }],
    })
}

const ACTIVE_BY_KEY: &str = "SELECT id, employee_id FROM time_devices \
     WHERE tenant_id = $1 AND key_hash = $2 AND status = 'ACTIVE'";
const HAS_ACTIVE: &str = "SELECT EXISTS (SELECT 1 FROM time_devices \
     WHERE tenant_id = $1 AND employee_id = $2 AND status = 'ACTIVE')";
const FIRST_BIND: &str = "INSERT INTO time_devices (tenant_id, employee_id, key_hash, status, origin, bound_at, \
     last_seen_on) VALUES ($1, $2, $3, 'ACTIVE', 'FIRST_BIND', now(), (now() AT TIME ZONE 'Asia/Riyadh')::date) \
     ON CONFLICT DO NOTHING RETURNING id";
/// At most one write a day: `last_seen_on` is a date, so no movement history is built from it.
const SEEN_TODAY: &str = "UPDATE time_devices SET last_seen_on = (now() AT TIME ZONE 'Asia/Riyadh')::date \
     WHERE tenant_id = $1 AND id = $2 AND status = 'ACTIVE' \
       AND last_seen_on IS DISTINCT FROM (now() AT TIME ZONE 'Asia/Riyadh')::date";

/// The gate's phone, re-read inside the transaction that writes it (hardening s639-3 / d0080-1). `FOR SHARE` waits for
/// a release or a replace that holds the row (`FOR UPDATE` in `manage` and the binding decision) and then sees
/// its new status; once taken, no such move can commit before this transaction ends.
const STILL_ACTIVE: &str = "SELECT id FROM time_devices \
     WHERE tenant_id = $1 AND id = $2 AND employee_id = $3 AND status = 'ACTIVE' FOR SHARE";

/// Is `device_id` still the ACTIVE phone of `employee`? Locks the row (`FOR SHARE`) until `tx` ends, so the phone the
/// gate found cannot be released or replaced between this check and the write that names it.
pub(crate) async fn still_active(
    tx: &mut TenantTx,
    device_id: Uuid,
    employee: Uuid,
) -> Result<bool, AppError> {
    let found: Option<Uuid> = sqlx::query_scalar(STILL_ACTIVE)
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(device_id)
        .bind(employee)
        .fetch_optional(&mut **tx)
        .await
        .map_err(query_failed("re-check the bound phone"))?;
    Ok(found.is_some())
}

/// Checks (and on the first phone request, binds) the phone of one `MOBILE_APP` request. `key` = the raw
/// [`super::DEVICE_KEY_HEADER`] value, if any. Runs in its own tenant transaction.
pub async fn check_phone(
    database: &Database,
    principal: &Principal,
    meta: &RequestMeta,
    key: Option<&str>,
) -> Result<DeviceCheck, AppError> {
    let mut tx = database.begin_tenant(&principal.tenant).await?;
    let mode = tenancy::settings::device_binding_mode(&mut tx).await?;
    if mode == DeviceBindingMode::Off {
        tx.commit().await?;
        return Ok(DeviceCheck {
            mode,
            verdict: DeviceVerdict::NotApplicable,
        });
    }
    let key = key.and_then(DeviceKey::parse);
    let employee =
        people::directory::employee_of_membership(&mut tx, principal.membership_id).await?;
    let verdict = match (key, employee) {
        (Some(key), Some(employee)) => {
            let hash = key.hash_in(*principal.tenant.tenant_id.as_uuid());
            verdict_of(&mut tx, principal, meta, employee, &hash).await?
        }
        _ => DeviceVerdict::NotBound,
    };
    tx.commit().await?;
    Ok(DeviceCheck { mode, verdict })
}

async fn active_by_key(
    tx: &mut TenantTx,
    hash: &[u8; 32],
) -> Result<Option<(Uuid, Uuid)>, AppError> {
    sqlx::query_as(ACTIVE_BY_KEY)
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(hash.as_slice())
        .fetch_optional(&mut **tx)
        .await
        .map_err(query_failed("read a phone by its key"))
}

fn verdict_for(employee: Uuid, active: Option<(Uuid, Uuid)>) -> Option<DeviceVerdict> {
    active.map(|(device_id, owner)| {
        if owner == employee {
            DeviceVerdict::Bound { device_id }
        } else {
            DeviceVerdict::BoundToOther
        }
    })
}

async fn verdict_of(
    tx: &mut TenantTx,
    principal: &Principal,
    meta: &RequestMeta,
    employee: Uuid,
    hash: &[u8; 32],
) -> Result<DeviceVerdict, AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    if let Some(verdict) = verdict_for(employee, active_by_key(tx, hash).await?) {
        if let DeviceVerdict::Bound { device_id } = verdict {
            seen_today(tx, device_id).await?;
        }
        return Ok(verdict);
    }
    let has_active: bool = sqlx::query_scalar(HAS_ACTIVE)
        .bind(tenant)
        .bind(employee)
        .fetch_one(&mut **tx)
        .await
        .map_err(query_failed("check the bound phone of an employee"))?;
    if has_active {
        return Ok(DeviceVerdict::NotBound);
    }
    let bound: Option<Uuid> = sqlx::query_scalar(FIRST_BIND)
        .bind(tenant)
        .bind(employee)
        .bind(hash.as_slice())
        .fetch_optional(&mut **tx)
        .await
        .map_err(query_failed("bind a first phone"))?;
    let Some(device_id) = bound else {
        // A parallel request bound a phone first (his, or this key for someone else): read what won.
        return Ok(verdict_for(employee, active_by_key(tx, hash).await?)
            .unwrap_or(DeviceVerdict::NotBound));
    };
    audit::record(
        tx,
        &Actor::from_principal(principal),
        meta,
        AuditEvent {
            action: FIRST_BOUND,
            entity_type: "time_device",
            entity_id: Some(device_id),
            before: None,
            after: Some(json!({
                "employee_id": employee,
                "origin": DeviceOrigin::FirstBind.db_value(),
            })),
        },
    )
    .await?;
    tracing::info!(device_id = %device_id, "first phone bound");
    Ok(DeviceVerdict::Bound { device_id })
}

async fn seen_today(tx: &mut TenantTx, device_id: Uuid) -> Result<(), AppError> {
    sqlx::query(SEEN_TODAY)
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(device_id)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("note the day a phone was seen"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_block_app_refuses_routes_and_only_unbound_phones() {
        let device_id = Uuid::now_v7();
        for mode in [DeviceBindingMode::Off, DeviceBindingMode::BlockPunch] {
            for verdict in [DeviceVerdict::NotBound, DeviceVerdict::BoundToOther] {
                assert!(DeviceCheck { mode, verdict }.blocks_app().is_none());
            }
        }
        let app = |verdict| DeviceCheck {
            mode: DeviceBindingMode::BlockApp,
            verdict,
        };
        assert!(
            app(DeviceVerdict::Bound { device_id })
                .blocks_app()
                .is_none()
        );
        assert!(app(DeviceVerdict::NotApplicable).blocks_app().is_none());
        let refused = app(DeviceVerdict::NotBound).blocks_app().unwrap();
        assert_eq!(refused.code, ErrorCode::Forbidden);
        assert_eq!(refused.details[0].field, "x_device_key");
        assert_eq!(refused.details[0].code, "DEVICE_NOT_BOUND");
        let other = app(DeviceVerdict::BoundToOther).blocks_app().unwrap();
        assert_eq!(other.details[0].code, "DEVICE_BOUND_TO_OTHER");
        assert_eq!(
            app(DeviceVerdict::Bound { device_id }).device_id(),
            Some(device_id)
        );
        assert_eq!(DeviceCheck::WEB.device_id(), None);
    }

    #[test]
    fn the_key_owner_decides_bound_or_bound_to_other() {
        let (me, other, device) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
        assert_eq!(
            verdict_for(me, Some((device, me))),
            Some(DeviceVerdict::Bound { device_id: device })
        );
        assert_eq!(
            verdict_for(me, Some((device, other))),
            Some(DeviceVerdict::BoundToOther)
        );
        assert_eq!(verdict_for(me, None), None);
    }
}
