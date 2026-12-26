//! [`AccessChangeLog`]: the audit side of the `access` crate's [`access::ChangeLog`] port. Each
//! role / assignment change becomes its audit row and, for a change of who holds which role, a
//! security alert row (spec §9), both in the caller's transaction.

use access::{
    AccessAction, AccessChange, AccessDenial, ChangeLog, DENIAL_ALERT_CODE, ROLE_DENIAL_ALERT_CODE,
    RecordFuture,
};
use db::TenantTx;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::denial_limit::{Admit, DENIAL_WINDOW, DenialLimiter};
use crate::{Action, Actor, AuditEvent, RequestMeta, record};

const ASSIGNMENT_CREATE: Action = Action::new(AccessAction::AssignmentCreate.code());
const ASSIGNMENT_DELETE: Action = Action::new(AccessAction::AssignmentDelete.code());
const SYSTEM_ROLE_SYNC: Action = Action::new(AccessAction::SystemRoleSync.code());
const ALERT_ASSIGNMENT_CREATE: Action = Action::new("security_alert.role_assignment.create");
const ALERT_ASSIGNMENT_DELETE: Action = Action::new("security_alert.role_assignment.delete");
const ALERT_ASSIGNMENT_DENIED: Action = Action::new(DENIAL_ALERT_CODE);
// T-0145: the role editor.
const ASSIGNMENT_UPDATE: Action = Action::new(AccessAction::AssignmentUpdate.code());
const ALERT_ASSIGNMENT_UPDATE: Action = Action::new("security_alert.role_assignment.update");
const ROLE_CREATE: Action = Action::new(AccessAction::RoleCreate.code());
const ROLE_UPDATE: Action = Action::new(AccessAction::RoleUpdate.code());
const ROLE_GRANTS_UPDATE: Action = Action::new(AccessAction::RoleGrantsUpdate.code());
const ROLE_RESTORE_DEFAULTS: Action = Action::new(AccessAction::RoleRestoreDefaults.code());
const ROLE_DELETE: Action = Action::new(AccessAction::RoleDelete.code());
const ALERT_SENSITIVE_GRANT: Action = Action::new(AccessAction::SensitiveGrant.code());
const LOOKUP_EXPORT: Action = Action::new(AccessAction::LookupExport.code());
const ALERT_ROLE_DENIED: Action = Action::new(ROLE_DENIAL_ALERT_CODE);
// T-0093 part 3: membership deactivate / reactivate.
const MEMBERSHIP_DEACTIVATE: Action = Action::new(AccessAction::MembershipDeactivate.code());
const MEMBERSHIP_REACTIVATE: Action = Action::new(AccessAction::MembershipReactivate.code());
const ALERT_MEMBERSHIP_DEACTIVATE: Action = Action::new("security_alert.membership.deactivate");
const ALERT_MEMBERSHIP_REACTIVATE: Action = Action::new("security_alert.membership.reactivate");
/// Entity of a denial alert: the membership whose roles the caller tried to change.
const DENIAL_ENTITY: &str = "user_membership";

/// Records access changes as `actor`, with `meta` of the request (if any). Refusals go through
/// `limiter` (T-0107).
#[derive(Debug, Clone, Copy)]
pub struct AccessChangeLog {
    pub actor: Actor,
    pub meta: RequestMeta,
    pub limiter: &'static DenialLimiter,
}

impl AccessChangeLog {
    /// With the process-wide [`DenialLimiter::global`].
    pub fn new(actor: Actor, meta: RequestMeta) -> Self {
        Self::with_limiter(actor, meta, DenialLimiter::global())
    }

    pub fn with_limiter(actor: Actor, meta: RequestMeta, limiter: &'static DenialLimiter) -> Self {
        AccessChangeLog {
            actor,
            meta,
            limiter,
        }
    }

    /// The limiter key of the actor: the user; SYSTEM / PLATFORM share the nil key.
    fn actor_key(&self) -> Uuid {
        match self.actor {
            Actor::User { user_id, .. } => *user_id.as_uuid(),
            Actor::System | Actor::Platform => Uuid::nil(),
        }
    }
}

/// `after_data` of a denial alert: the attempted values plus outcome, reason and counts.
fn denial_data(denial: &AccessDenial, attempts: u64, unreported_before: u64) -> Value {
    let mut data = match &denial.target {
        Value::Object(map) => map.clone(),
        _ => serde_json::Map::new(),
    };
    data.insert("outcome".to_owned(), json!("denied"));
    data.insert("reason".to_owned(), json!(denial.reason.code()));
    data.insert("attempted".to_owned(), json!(denial.attempted.code()));
    data.insert("membership_id".to_owned(), json!(denial.membership_id));
    data.insert("attempts_in_window".to_owned(), json!(attempts));
    data.insert("window_seconds".to_owned(), json!(DENIAL_WINDOW.as_secs()));
    if unreported_before > 0 {
        data.insert(
            "unreported_previous_window".to_owned(),
            json!(unreported_before),
        );
    }
    Value::Object(data)
}

/// (audit action, security alert action) of a change.
fn actions(action: AccessAction) -> (Action, Option<Action>) {
    match action {
        AccessAction::AssignmentCreate => (ASSIGNMENT_CREATE, Some(ALERT_ASSIGNMENT_CREATE)),
        AccessAction::AssignmentDelete => (ASSIGNMENT_DELETE, Some(ALERT_ASSIGNMENT_DELETE)),
        AccessAction::SystemRoleSync => (SYSTEM_ROLE_SYNC, None),
        AccessAction::AssignmentUpdate => (ASSIGNMENT_UPDATE, Some(ALERT_ASSIGNMENT_UPDATE)),
        AccessAction::RoleCreate => (ROLE_CREATE, None),
        AccessAction::RoleUpdate => (ROLE_UPDATE, None),
        AccessAction::RoleGrantsUpdate => (ROLE_GRANTS_UPDATE, None),
        AccessAction::RoleRestoreDefaults => (ROLE_RESTORE_DEFAULTS, None),
        AccessAction::RoleDelete => (ROLE_DELETE, None),
        AccessAction::SensitiveGrant => (ALERT_SENSITIVE_GRANT, None),
        AccessAction::LookupExport => (LOOKUP_EXPORT, None),
        AccessAction::MembershipDeactivate => {
            (MEMBERSHIP_DEACTIVATE, Some(ALERT_MEMBERSHIP_DEACTIVATE))
        }
        AccessAction::MembershipReactivate => {
            (MEMBERSHIP_REACTIVATE, Some(ALERT_MEMBERSHIP_REACTIVATE))
        }
    }
}

impl ChangeLog for AccessChangeLog {
    fn record<'a>(&'a self, tx: &'a mut TenantTx, change: AccessChange) -> RecordFuture<'a> {
        Box::pin(async move {
            let (action, alert) = actions(change.action);
            let entity_type = change.action.entity_type();
            if let Some(alert) = alert {
                record(
                    tx,
                    &self.actor,
                    &self.meta,
                    AuditEvent {
                        action: alert,
                        entity_type,
                        entity_id: change.entity_id,
                        before: change.before.clone(),
                        after: change.after.clone(),
                    },
                )
                .await?;
            }
            record(
                tx,
                &self.actor,
                &self.meta,
                AuditEvent {
                    action,
                    entity_type,
                    entity_id: change.entity_id,
                    before: change.before,
                    after: change.after,
                },
            )
            .await?;
            Ok(())
        })
    }

    fn record_denial<'a>(&'a self, tx: &'a mut TenantTx, denial: AccessDenial) -> RecordFuture<'a> {
        Box::pin(async move {
            let tenant = *tx.tenant().tenant_id.as_uuid();
            let Admit::Record {
                attempts,
                unreported_before,
            } = self.limiter.admit(tenant, self.actor_key())
            else {
                return Ok(());
            };
            record(
                tx,
                &self.actor,
                &self.meta,
                AuditEvent {
                    action: if denial.attempted.is_role_edit() {
                        ALERT_ROLE_DENIED
                    } else {
                        ALERT_ASSIGNMENT_DENIED
                    },
                    entity_type: DENIAL_ENTITY,
                    entity_id: Some(denial.membership_id),
                    before: None,
                    after: Some(denial_data(&denial, attempts, unreported_before)),
                },
            )
            .await?;
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_access_action_has_matching_audit_codes() {
        for action in AccessAction::ALL {
            let (audit, alert) = actions(action);
            assert_eq!(audit.code(), action.code());
            assert_eq!(alert.map(|alert| alert.code()), action.alert_code());
            if let Some(alert) = alert {
                assert_eq!(alert.category(), crate::SECURITY_ALERT);
            }
        }
        assert_eq!(ALERT_ASSIGNMENT_DENIED.category(), crate::SECURITY_ALERT);
        assert_eq!(ALERT_ROLE_DENIED.category(), crate::SECURITY_ALERT);
        assert_eq!(ALERT_SENSITIVE_GRANT.category(), crate::SECURITY_ALERT);
    }

    #[test]
    fn denial_data_has_outcome_reason_and_counts() {
        let membership_id = Uuid::now_v7();
        let denial = AccessDenial {
            attempted: AccessAction::AssignmentCreate,
            reason: access::DenialReason::ExceedsHeld,
            membership_id,
            target: json!({"role_code": "hr_admin", "scope": "ALL"}),
        };
        assert_eq!(
            denial_data(&denial, 10, 0),
            json!({
                "role_code": "hr_admin",
                "scope": "ALL",
                "outcome": "denied",
                "reason": "EXCEEDS_HELD",
                "attempted": "access.role_assignment.create",
                "membership_id": membership_id,
                "attempts_in_window": 10,
                "window_seconds": 600,
            })
        );
        assert_eq!(
            denial_data(&denial, 1, 7)["unreported_previous_window"],
            json!(7)
        );
    }
}
