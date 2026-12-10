//! [`AccessChangeLog`]: the audit side of the `access` crate's [`access::ChangeLog`] port. Each
//! role / assignment change becomes its audit row and, for a change of who holds which role, a
//! security alert row (spec §9), both in the caller's transaction.

use access::{AccessAction, AccessChange, ChangeLog, RecordFuture};
use db::TenantTx;

use crate::{Action, Actor, AuditEvent, RequestMeta, record};

const ASSIGNMENT_CREATE: Action = Action::new(AccessAction::AssignmentCreate.code());
const ASSIGNMENT_DELETE: Action = Action::new(AccessAction::AssignmentDelete.code());
const SYSTEM_ROLE_SYNC: Action = Action::new(AccessAction::SystemRoleSync.code());
const ALERT_ASSIGNMENT_CREATE: Action = Action::new("security_alert.role_assignment.create");
const ALERT_ASSIGNMENT_DELETE: Action = Action::new("security_alert.role_assignment.delete");

/// Records access changes as `actor`, with `meta` of the request (if any).
#[derive(Debug, Clone, Copy)]
pub struct AccessChangeLog {
    pub actor: Actor,
    pub meta: RequestMeta,
}

impl AccessChangeLog {
    pub fn new(actor: Actor, meta: RequestMeta) -> Self {
        AccessChangeLog { actor, meta }
    }
}

/// (audit action, security alert action) of a change.
fn actions(action: AccessAction) -> (Action, Option<Action>) {
    match action {
        AccessAction::AssignmentCreate => (ASSIGNMENT_CREATE, Some(ALERT_ASSIGNMENT_CREATE)),
        AccessAction::AssignmentDelete => (ASSIGNMENT_DELETE, Some(ALERT_ASSIGNMENT_DELETE)),
        AccessAction::SystemRoleSync => (SYSTEM_ROLE_SYNC, None),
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
    }
}
