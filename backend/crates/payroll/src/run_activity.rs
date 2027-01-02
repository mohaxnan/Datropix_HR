//! What was done with a payroll run, by whom and when (T-0280): the activity log of its page.
//!
//! The log is the only memory of it ([`audit::history`]) and the history of its approval requests
//! ([`approvals::decisions`]); nothing is stored twice. Changes of amounts are not here: they have their own history for each
//! person ([`crate::entry_history`]), and no amount of a person is in this one.

use std::collections::{BTreeSet, HashMap};

use access::Caller;
use approvals::requests::HistoryEvent;
use audit::history::{self, RecordEvent};
use audit::{AUDIT_READ, ActorKind};
use kernel::{AppError, EmployeeRef, Money, Timestamp};
use serde::Serialize;
use serde::de::DeserializeOwned;
use uuid::Uuid;

use crate::group_rights::{GroupRight, holds, on_run};
use crate::month_order::{RUN_SKIPPED, RUN_UNSKIPPED};
use crate::reopen::{BY_HAND, REOPEN_REQUESTED};
use crate::runs::{
    APPROVAL_RETURNED, RUN_CALCULATED, RUN_CREATED, RUN_LOCKED, RUN_OUT_OF_DATE, RUN_REOPENED,
    RUN_REVIEWED, load,
};
use crate::summary_pdf::SUMMARY_EXPORTED;
use crate::wps::WPS_EXPORTED;
use crate::{Payroll, RUN_REOPEN};

const ENTITY: &str = "payroll_run";

/// What was done with a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PayrollRunActivityAction {
    Created,
    Calculated,
    /// The sending was refused because the pay of somebody changed since: it asks for a new calculation.
    OutOfDate,
    /// Sent for approval.
    Sent,
    /// A step of the approval was approved.
    Approved,
    Rejected,
    /// The approver sent it back.
    Returned,
    /// The sending was taken back.
    SendCancelled,
    Locked,
    /// By hand (`reason_code` REOPENED_BY_HAND), or a lock that was refused because something changed since.
    Reopened,
    /// The month was skipped.
    Skipped,
    Unskipped,
    /// The bank file was made.
    BankFile,
    /// The report of the run was made.
    SummaryFile,
}

/// One thing that was done with a run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayrollRunActivityItem {
    pub at: Timestamp,
    pub action: PayrollRunActivityAction,
    /// USER, or SYSTEM / PLATFORM when no member of the company did it (a time limit of the approval).
    pub actor_kind: ActorKind,
    /// Who did it, by his employee record today; null when the user has none.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub by: Option<EmployeeRef>,
    /// APPROVED, REJECTED, RETURNED, SEND_CANCELLED: the step of the approval.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub step: Option<i32>,
    /// CALCULATED: people with a payslip.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub people_count: Option<i64>,
    /// CALCULATED, SENT, LOCKED: the net of the whole run then.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub net_total: Option<Money>,
    /// OUT_OF_DATE, REOPENED: why, as a code.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub reason_code: Option<String>,
    /// What was written: the reason of a skipped month or of a reopening, the comment of a decision. Null when nothing was, and for
    /// a reader who may not read it. The reason of a reopening is read with `payroll.run.reopen` or `platform.audit.read`, and by
    /// whoever wrote it; the comment of a decision by whoever took part in the request, and with `approvals.request.read` for the
    /// whole company.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub reason: Option<String>,
    /// Something was written, and this reader may not read it.
    pub reason_withheld: bool,
}

/// The activity log of a run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayrollRunActivity {
    pub run_id: Uuid,
    /// Newest first. Empty for a run whose acts were not recorded (demo data).
    pub items: Vec<PayrollRunActivityItem>,
}

/// Needs `payroll.run.read`, or a role in the run's pay group. 404 unknown run, also of another company.
pub async fn of_run(
    module: &Payroll,
    caller: &Caller<'_>,
    run_id: Uuid,
) -> Result<PayrollRunActivity, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    on_run(&mut tx, caller, GroupRight::View, run_id).await?;
    load(&mut tx, run_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    let actions = [
        RUN_CREATED,
        RUN_CALCULATED,
        RUN_OUT_OF_DATE,
        RUN_REVIEWED,
        RUN_LOCKED,
        RUN_REOPENED,
        REOPEN_REQUESTED,
        RUN_SKIPPED,
        RUN_UNSKIPPED,
        WPS_EXPORTED,
        SUMMARY_EXPORTED,
    ];
    let events = history::of_records(&mut tx, ENTITY, &[run_id], &actions).await?;
    let requests: Vec<Uuid> = events
        .iter()
        .filter(|event| event.action == RUN_REVIEWED.code())
        .filter_map(|event| said(event, "approval_request_id"))
        .collect();
    let decisions = approvals::decisions::of_requests(&mut tx, caller, &requests).await?;
    let reads_reasons =
        holds(&mut tx, caller, RUN_REOPEN).await? || holds(&mut tx, caller, AUDIT_READ).await?;

    let members: Vec<Uuid> = events
        .iter()
        .map(|event| event.membership_id)
        .chain(decisions.iter().map(|decision| decision.membership_id))
        .flatten()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let org = &module.attendance.approvals.org;
    let names = org.names(&mut tx, &members).await?;
    tx.commit().await?;

    let me = caller.principal.membership_id;
    let mut items = told(&events, &names, |by| reads_reasons || by == Some(me));
    items.extend(decisions.into_iter().filter_map(|decision| {
        let action = match decision.event {
            HistoryEvent::Approve => PayrollRunActivityAction::Approved,
            HistoryEvent::Reject => PayrollRunActivityAction::Rejected,
            HistoryEvent::Return => PayrollRunActivityAction::Returned,
            HistoryEvent::Cancel => PayrollRunActivityAction::SendCancelled,
            _ => return None,
        };
        Some(PayrollRunActivityItem {
            at: decision.at,
            action,
            actor_kind: match decision.membership_id {
                Some(_) => ActorKind::User,
                None => ActorKind::System,
            },
            by: decision
                .membership_id
                .and_then(|id| names.get(&id).cloned()),
            step: decision.step,
            people_count: None,
            net_total: None,
            reason_code: None,
            reason: decision.comment,
            reason_withheld: decision.comment_withheld,
        })
    }));
    // Stable: of two things at one instant the one that was written later stays first.
    items.reverse();
    items.sort_by_key(|item| std::cmp::Reverse(item.at));
    Ok(PayrollRunActivity { run_id, items })
}

/// A field of what the event says after the change.
fn said<T: DeserializeOwned>(event: &RecordEvent, field: &str) -> Option<T> {
    let value = event.after.as_ref()?.get(field)?;
    serde_json::from_value(value.clone()).ok()
}

/// The events of the run itself, in their order. `reads` = may the caller read what this member wrote?
fn told(
    events: &[RecordEvent],
    names: &HashMap<Uuid, EmployeeRef>,
    reads: impl Fn(Option<Uuid>) -> bool,
) -> Vec<PayrollRunActivityItem> {
    // The reason of a reopening that was queued stands with its request.
    let asked: HashMap<Uuid, (Option<Uuid>, String)> = events
        .iter()
        .filter(|event| event.action == REOPEN_REQUESTED.code())
        .filter_map(|event| {
            let reason = said(event, "written_reason")?;
            Some((said(event, "operation_id")?, (event.membership_id, reason)))
        })
        .collect();
    let code = |event: &RecordEvent| said::<String>(event, "reason");
    events
        .iter()
        .filter_map(|event| {
            use PayrollRunActivityAction as Did;
            let action = match event.action.as_str() {
                a if a == RUN_CREATED.code() => Did::Created,
                a if a == RUN_CALCULATED.code() => Did::Calculated,
                a if a == RUN_OUT_OF_DATE.code() => Did::OutOfDate,
                a if a == RUN_REVIEWED.code() => Did::Sent,
                a if a == RUN_LOCKED.code() => Did::Locked,
                // The return itself is told by the approval.
                a if a == RUN_REOPENED.code()
                    && code(event).as_deref() == Some(APPROVAL_RETURNED) =>
                {
                    return None;
                }
                a if a == RUN_REOPENED.code() => Did::Reopened,
                a if a == RUN_SKIPPED.code() => Did::Skipped,
                a if a == RUN_UNSKIPPED.code() => Did::Unskipped,
                a if a == WPS_EXPORTED.code() => Did::BankFile,
                a if a == SUMMARY_EXPORTED.code() => Did::SummaryFile,
                _ => return None,
            };
            let written = match action {
                // Whoever sees the run reads it there too.
                Did::Skipped => code(event).map(|reason| (true, reason)),
                Did::Reopened if code(event).as_deref() == Some(BY_HAND) => {
                    match said::<String>(event, "written_reason") {
                        Some(reason) => Some((reads(event.membership_id), reason)),
                        None => said::<Uuid>(event, "reason_asked_with_operation")
                            .and_then(|operation| asked.get(&operation))
                            .map(|(by, reason)| (reads(*by), reason.clone())),
                    }
                }
                _ => None,
            };
            Some(PayrollRunActivityItem {
                at: event.at,
                action,
                actor_kind: event.actor_kind,
                by: event.membership_id.and_then(|id| names.get(&id).cloned()),
                step: None,
                people_count: said(event, "employee_count").filter(|_| action == Did::Calculated),
                net_total: said(event, "net_total"),
                reason_code: code(event)
                    .filter(|_| matches!(action, Did::OutOfDate | Did::Reopened)),
                reason_withheld: written.as_ref().is_some_and(|(reads, _)| !reads),
                reason: written
                    .filter(|(reads, _)| *reads)
                    .map(|(_, reason)| reason),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use chrono::{DateTime, Duration, Utc};
    use serde_json::{Value, json};

    use super::*;

    fn event(minute: i64, action: &audit::Action, by: Option<Uuid>, after: Value) -> RecordEvent {
        let at = DateTime::<Utc>::UNIX_EPOCH + Duration::minutes(minute);
        RecordEvent {
            entity_id: Uuid::nil(),
            action: action.code().to_owned(),
            at: Timestamp::from_datetime(at),
            actor_kind: ActorKind::User,
            membership_id: by,
            before: None,
            after: Some(after),
        }
    }

    #[test]
    fn a_reason_is_told_only_to_whoever_may_read_it() {
        let (writer, operation) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let events = [
            event(
                1,
                &REOPEN_REQUESTED,
                Some(writer),
                json!({ "operation_id": operation, "written_reason": "first" }),
            ),
            event(
                2,
                &RUN_REOPENED,
                Some(writer),
                json!({ "reason": BY_HAND, "reason_asked_with_operation": operation }),
            ),
            event(
                3,
                &RUN_REOPENED,
                Some(writer),
                json!({ "reason": BY_HAND, "written_reason": "second" }),
            ),
            // Its approval tells of it.
            event(
                4,
                &RUN_REOPENED,
                None,
                json!({ "reason": APPROVAL_RETURNED }),
            ),
            event(
                5,
                &RUN_REOPENED,
                None,
                json!({ "reason": "INPUTS_CHANGED" }),
            ),
        ];
        let read = |reads: bool| -> Vec<(Option<String>, bool, Option<String>)> {
            told(&events, &HashMap::new(), |_| reads)
                .into_iter()
                .map(|item| (item.reason, item.reason_withheld, item.reason_code))
                .collect()
        };
        let by_hand = || Some(BY_HAND.to_owned());
        let changed = (None, false, Some("INPUTS_CHANGED".to_owned()));
        assert_eq!(
            read(true),
            [
                (Some("first".to_owned()), false, by_hand()),
                (Some("second".to_owned()), false, by_hand()),
                changed.clone(),
            ]
        );
        assert_eq!(
            read(false),
            [(None, true, by_hand()), (None, true, by_hand()), changed]
        );
    }

    #[test]
    fn a_calculation_says_people_and_net() {
        let after = json!({ "employee_count": 3, "net_total": Money::from_halalas(900), "warning_count": 0 });
        let items = told(
            &[event(1, &RUN_CALCULATED, None, after)],
            &HashMap::new(),
            |_| false,
        );
        assert_eq!(items[0].action, PayrollRunActivityAction::Calculated);
        assert_eq!(items[0].people_count, Some(3));
        assert_eq!(items[0].net_total, Some(Money::from_halalas(900)));
        assert_eq!((&items[0].reason, items[0].reason_withheld), (&None, false));
    }
}
