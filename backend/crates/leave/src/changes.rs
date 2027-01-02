//! What follows an APPROVED leave (T-0153): cancel it, return early, extend it, confirm the return. Each is a request of its
//! own (`leave_changes`) in the approval chain of the type `leave_change`; until it is approved the leave stays as it was.
//!
//! - **Who may send what** is decided in one place, [`allowed`]: the same answer fills `follow_ups` of a leave and refuses
//!   a change that is not in it. The employee acts on his own leave (`leave.request.submit`), HR on behalf of an employee
//!   in scope (`leave.request.submit_on_behalf`). An imported leave (no approval of this system) takes none.
//! - **One at a time**: a leave has at most one change that waits. HR's direct take-back ([`crate::cancel`]) closes it.
//! - **What a change does** is computed in one place too, [`outcome`]: for the preview, when it is sent and again when it is
//!   applied ([`crate::change_decision`]), always from the leave as it stands then. An early return keeps the dates that were
//!   counted before the day of return; an extension counts only its new days, with the schedule and holidays of today.
//! - **Checks of an extension** ([`check`]): overlap, limits of the type, events, end of employment, paper and balance, when it
//!   is sent and at the last approval. A waiting extension holds its days in the balance, as a waiting request does.
//! - **Pay**: nothing of pay is written. An open month reads the leave as it is. A LOCKED month is never changed: what it took
//!   too much or too little of an unpaid leave is listed for HR (T-0294), and the days of a confirmed sheet become
//!   differences. Sick leave has no such list, so a change of its days in a locked run is refused ([`PAYROLL_LOCKED`]), as
//!   the direct take-back refuses it. Any other paid leave is on the list of T-0294 too (q1176-2): a day that was taken as an
//!   absence and is leave now, or was paid as leave and is none now. The preview says it before (`pay_may_differ`).
//!
//! - **Final settlement**: a leave that one counted, sent or confirmed, does not change ([`cancel::SETTLED`]): when it is sent, at
//!   its last approval, and when it is applied.
//!
//! Locks: the submit lock of the employee, then the leave, then its change.

use std::collections::HashMap;

use access::{Caller, Permission};
use approvals::Approvals;
use approvals::config::BuiltinType;
use approvals::requests::{RequestStatus, SubmitInput};
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Days, NaiveDate, Utc};
use db::TenantTx;
use kernel::{
    AppError, CivilDate, EmployeeRef, ErrorCode, FieldError, PageInfo, PageRequest, Timestamp,
};
use people::directory::EmployeeFacts;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use tenancy::settings::LeaveReturnPolicy;
use uuid::Uuid;

use crate::cancel::{self, LeaveBalanceChange, LeavePayRun, NOT_APPROVED, PAYROLL_LOCKED};
use crate::counting::DayCounter;
use crate::law::{self, BalanceRule, DayCount, PayTier, codes};
use crate::paper;
use crate::privacy::PrivateLeave;
use crate::requests::{self, LeaveRequest, LeaveStatus, MAX_SPAN_DAYS, hide_private, load};
use crate::types::{self, LeaveType};
use crate::{
    LEAVE_READ, Leave, REQUEST_SUBMIT, REQUEST_SUBMIT_ON_BEHALF, conflict, ensure_setup, events,
    field_error, holds_on, invalid, query_failed, require_on_employee, team_calendar,
};

pub const CHANGE_SUBMITTED: Action = Action::new("leave.change.submit");
/// The approvals request type of a change. A module of its own, so that its decisions reach its own job and the task
/// rules of an approved leave never fire for it.
pub const APPROVAL_TYPE_CODE: &str = "leave_change";
pub const MODULE: &str = "leave_change";
/// Characters of the reason (CHECK of migration 0184).
const REASON: std::ops::RangeInclusive<usize> = 10..=300;
/// The next work day is looked for at most this many days after a leave.
const NEXT_WORK_DAY_WITHIN: u64 = 31;

/// 409 detail code: a change of this leave waits already.
pub const CHANGE_OPEN: &str = "CHANGE_OPEN";
/// 409 detail code: the caller may not send this change now.
pub const NOT_OPEN: &str = "NOT_OPEN";

/// The built-in approvals type: the default chain of a leave request.
pub fn approval_type() -> BuiltinType {
    BuiltinType {
        code: APPROVAL_TYPE_CODE,
        module: MODULE,
        name_ar: "تعديل إجازة معتمدة",
        name_en: "Change of an approved leave",
        default_steps: crate::approval_type().default_steps,
    }
}

// --- shapes ---------------------------------------------------------------------------------------

/// CANCEL = the whole leave. EARLY_RETURN = back at work before the last day; the days from then on return to the
/// balance. EXTEND = a later last day. CONFIRM_RETURN = he is back (with
/// `leave.return_confirmation_required`, after a type of `leave.return_confirmation_types`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LeaveChangeKind {
    Cancel,
    EarlyReturn,
    Extend,
    ConfirmReturn,
}

impl LeaveChangeKind {
    pub const ALL: [LeaveChangeKind; 4] = [
        LeaveChangeKind::Cancel,
        LeaveChangeKind::EarlyReturn,
        LeaveChangeKind::Extend,
        LeaveChangeKind::ConfirmReturn,
    ];

    pub const fn db_value(self) -> &'static str {
        match self {
            LeaveChangeKind::Cancel => "CANCEL",
            LeaveChangeKind::EarlyReturn => "EARLY_RETURN",
            LeaveChangeKind::Extend => "EXTEND",
            LeaveChangeKind::ConfirmReturn => "CONFIRM_RETURN",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.db_value() == value)
    }
}

/// Why an approved change was not applied. PAYROLL_LOCKED = its pay was closed before it could be applied: the month of sick leave
/// was locked (correct it with an entry in the next run), or a final settlement that counted the leave was sent (settle it by
/// hand). LEAVE_CHANGED = the leave was taken back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LeaveChangeNotApplied {
    PayrollLocked,
    LeaveChanged,
}

impl LeaveChangeNotApplied {
    pub const fn code(self) -> &'static str {
        match self {
            LeaveChangeNotApplied::PayrollLocked => "PAYROLL_LOCKED",
            LeaveChangeNotApplied::LeaveChanged => "LEAVE_CHANGED",
        }
    }
}

/// The change of a leave that waits for approval.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LeaveOpenChange {
    pub id: Uuid,
    pub kind: LeaveChangeKind,
}

#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct LeaveChangeInput {
    pub kind: LeaveChangeKind,
    /// EARLY_RETURN: the first day back at work, after the first and not after the last day of the leave. CONFIRM_RETURN:
    /// the day he came back, after the last day of the leave and not in the future. Not sent for another kind.
    #[serde(default)]
    pub return_date: Option<CivilDate>,
    /// EXTEND: the new last day of the leave. Not sent for another kind.
    #[serde(default)]
    pub end_date: Option<CivilDate>,
    /// 10–300 characters. Needed for CANCEL, and for every change sent for another employee.
    #[serde(default)]
    pub reason: Option<String>,
}

/// A request to change an approved leave.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LeaveChange {
    pub id: Uuid,
    pub leave_request_id: Uuid,
    pub employee_id: Uuid,
    pub employee: EmployeeRef,
    /// `private` for a private type the reader may not see (T-0178).
    pub leave_type_code: String,
    pub kind: LeaveChangeKind,
    /// First day of the leave.
    pub start_date: CivilDate,
    /// Last day of the leave when the change was sent.
    pub end_date_before: CivilDate,
    /// Last day of the leave with the change; null for CANCEL.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub end_date_after: Option<CivilDate>,
    /// EARLY_RETURN and CONFIRM_RETURN: the first day back at work.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub return_date: Option<CivilDate>,
    /// Hundredths of a day the leave grows (above 0) or shrinks (below 0).
    pub days_change_x100: i64,
    /// Null when none was given, and for a private type the reader may not see.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub reason: Option<String>,
    /// CANCELLED = withdrawn, closed because HR took the leave back, or approved and not applied (`not_applied`).
    pub status: LeaveStatus,
    /// Set when the change was approved and then not applied: the leave stands as it was.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub not_applied: Option<LeaveChangeNotApplied>,
    /// The first punch after the leave sent it, not a person.
    pub opened_by_punch: bool,
    /// The approvals request (decide / cancel / history at `/v1/approvals/requests/{id}`).
    pub approval_request_id: Uuid,
    pub requested_by_membership_id: Uuid,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub decided_at: Option<Timestamp>,
    pub created_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LeaveChangePage {
    pub items: Vec<LeaveChange>,
    pub page: PageInfo,
}

/// The changes of one leave.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LeaveChangeSheet {
    pub leave_request_id: Uuid,
    /// What the reader may send now: exactly what the server accepts for the leave as it stands.
    pub follow_ups: Vec<LeaveChangeKind>,
    /// The first work day of the employee after the last day of the leave.
    pub expected_return_date: CivilDate,
    /// The first day back at work, once it was confirmed.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub returned_on: Option<CivilDate>,
    pub items: Vec<LeaveChange>,
}

/// What a change would do once approved. Nothing is written.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LeaveChangePreview {
    pub kind: LeaveChangeKind,
    pub start_date: CivilDate,
    pub end_date_before: CivilDate,
    /// Null for CANCEL.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub end_date_after: Option<CivilDate>,
    /// Hundredths of a day the leave takes now.
    pub days_before_x100: i64,
    /// Hundredths of a day with the change.
    pub days_after_x100: i64,
    /// Null for a type without a balance (unpaid, marriage, …).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub balance: Option<LeaveBalanceChange>,
    /// The pay runs with a changed day, oldest first. A LOCKED one is never changed.
    pub pay_runs: Vec<LeavePayRun>,
    /// A changed day is in a LOCKED run: that payslip stays as it is, and its pay may be wrong then. What no attendance sheet settles is on
    /// the list `/v1/payroll/late-unpaid-leave`.
    pub pay_may_differ: bool,
}

/// The filter of [`list`].
#[derive(Debug, Clone, Copy, Default)]
pub struct ChangeFilter {
    pub employee_id: Option<Uuid>,
    pub status: Option<LeaveStatus>,
    pub kind: Option<LeaveChangeKind>,
}

// --- who may send what ----------------------------------------------------------------------------

/// Who sends a change of a leave.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Sender {
    /// The employee, for his own leave.
    Employee,
    /// HR, for an employee in scope.
    OnBehalf,
}

/// The changes `sender` may send for `leave` on `today`. The only rule of it: the rows show this answer and a change that is
/// not in it is refused. Which change is open to whom until when is our own careful rule: change it here and nowhere else.
pub(crate) fn allowed(
    leave: &LeaveRequest,
    sender: Sender,
    policy: &LeaveReturnPolicy,
    today: NaiveDate,
) -> Vec<LeaveChangeKind> {
    let (start, end) = (leave.start_date.as_naive(), leave.end_date.as_naive());
    if leave.status != LeaveStatus::Approved
        || leave.approval_request_id.is_none()
        || leave.open_change.is_some()
    {
        return Vec::new();
    }
    let hr = sender == Sender::OnBehalf;
    let whole_days = leave.half_day.is_none();
    let away = leave.returned_on.is_none();
    let asked = policy.asks_after(&leave.leave_type_code);
    let in_follow_up = (today - end).num_days() <= policy.follow_up_days;
    LeaveChangeKind::ALL
        .into_iter()
        .filter(|kind| match kind {
            LeaveChangeKind::Cancel => hr || (away && today < start),
            LeaveChangeKind::EarlyReturn => {
                whole_days && away && start < end && start <= today && (hr || in_follow_up)
            }
            LeaveChangeKind::Extend => {
                whole_days
                    && away
                    && leave.type_enabled
                    && (hr || (leave.type_self_service && (in_follow_up || asked)))
            }
            LeaveChangeKind::ConfirmReturn => whole_days && away && asked && end < today,
        })
        .collect()
}

/// Fills `follow_ups` of leaves that are ALREADY masked ([`hide_private`]): who may not see the type of a private leave
/// may not change it either (T-0248 s592-6).
pub(crate) async fn fill_follow_ups(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    today: NaiveDate,
    leaves: &mut [LeaveRequest],
) -> Result<(), AppError> {
    if !leaves
        .iter()
        .any(|leave| leave.status == LeaveStatus::Approved)
    {
        return Ok(());
    }
    let own = people::directory::employee_of_membership(tx, caller.principal.membership_id).await?;
    let submits = holds(tx, caller, REQUEST_SUBMIT).await?;
    let on_behalf = caller
        .access
        .grants(tx, &caller.principal, REQUEST_SUBMIT_ON_BEHALF)
        .await?;
    let policy = tenancy::settings::leave_return_policy(tx).await?;
    let mut in_scope: HashMap<Uuid, bool> = HashMap::new();
    for leave in leaves
        .iter_mut()
        .filter(|leave| leave.status == LeaveStatus::Approved)
    {
        let sender = if own == Some(leave.employee_id) {
            submits.then_some(Sender::Employee)
        } else if on_behalf.is_empty() || leave.leave_type_code == codes::PRIVATE {
            None
        } else {
            let covered = match in_scope.get(&leave.employee_id) {
                Some(covered) => *covered,
                None => {
                    let covered = on_behalf.has_all()
                        || holds_on(tx, caller, REQUEST_SUBMIT_ON_BEHALF, leave.employee_id)
                            .await?;
                    in_scope.insert(leave.employee_id, covered);
                    covered
                }
            };
            covered.then_some(Sender::OnBehalf)
        };
        if let Some(sender) = sender {
            leave.follow_ups = allowed(leave, sender, &policy, today);
        }
    }
    Ok(())
}

async fn holds(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    permission: Permission,
) -> Result<bool, AppError> {
    if tx.tenant() != caller.principal.tenant {
        return Err(AppError::internal());
    }
    let grants = caller
        .access
        .grants(tx, &caller.principal, permission)
        .await?;
    Ok(!grants.is_empty())
}

// --- what a change does ---------------------------------------------------------------------------

/// The leave after a change of its dates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NewDates {
    pub end: NaiveDate,
    pub days: i32,
    /// The dates behind `days`; `None` for a leave that was sent before they were kept and is extended.
    pub counted: Option<Vec<NaiveDate>>,
    /// The dates an extension adds.
    pub added: Vec<NaiveDate>,
    pub pay: Vec<PayTier>,
}

/// What a change does to a leave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Outcome {
    /// `None` for CANCEL and CONFIRM_RETURN.
    pub dates: Option<NewDates>,
    pub return_date: Option<NaiveDate>,
    pub end_after: Option<NaiveDate>,
    /// Hundredths of a day the leave grows or shrinks by.
    pub change_x100: i64,
    /// First and last day whose leave changes; `None` = no day.
    pub touched: Option<(NaiveDate, NaiveDate)>,
    /// The pay of these days follows from tiers and they are not fully covered any more.
    pub tiers_exceeded: bool,
}

/// The dates a change asks for, checked against the leave as it stands on `today`.
fn asked_dates(
    leave: &LeaveRequest,
    kind: LeaveChangeKind,
    return_date: Option<NaiveDate>,
    end_date: Option<NaiveDate>,
    today: NaiveDate,
) -> Result<(), AppError> {
    let (start, end) = (leave.start_date.as_naive(), leave.end_date.as_naive());
    let mut problems: Vec<FieldError> = Vec::new();
    let mut refuse = |field: &str, code: &str| problems.push(field_error(field, code));
    let returns = matches!(
        kind,
        LeaveChangeKind::EarlyReturn | LeaveChangeKind::ConfirmReturn
    );
    match (returns, return_date) {
        (true, None) => refuse("return_date", "REQUIRED"),
        (false, Some(_)) => refuse("return_date", "NOT_EXPECTED"),
        (true, Some(day)) if kind == LeaveChangeKind::EarlyReturn => {
            if day <= start || day > end {
                refuse("return_date", "OUT_OF_RANGE");
            }
        }
        (true, Some(day)) => {
            if day <= end {
                refuse("return_date", "OUT_OF_RANGE");
            } else if day > today {
                refuse("return_date", "IN_FUTURE");
            }
        }
        (false, None) => {}
    }
    match (kind, end_date) {
        (LeaveChangeKind::Extend, None) => refuse("end_date", "REQUIRED"),
        (LeaveChangeKind::Extend, Some(day)) => {
            if day <= end {
                refuse("end_date", "OUT_OF_RANGE");
            } else if law::calendar_days(start, day) > MAX_SPAN_DAYS {
                refuse("end_date", "SPAN_TOO_LONG");
            }
        }
        (_, Some(_)) => refuse("end_date", "NOT_EXPECTED"),
        (_, None) => {}
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(AppError::validation(problems))
    }
}

/// What the change does to the leave as it stands (dates already checked). 400 NO_LEAVE_DAYS when an early return leaves no
/// counted day: that is a cancellation.
pub(crate) async fn outcome(
    tx: &mut TenantTx,
    employee: &EmployeeFacts,
    leave: &LeaveRequest,
    leave_type: &LeaveType,
    kind: LeaveChangeKind,
    (return_date, end_date): (Option<NaiveDate>, Option<NaiveDate>),
) -> Result<Outcome, AppError> {
    let (start, end) = (leave.start_date.as_naive(), leave.end_date.as_naive());
    let unchanged = Outcome {
        dates: None,
        return_date,
        end_after: Some(end),
        change_x100: 0,
        touched: None,
        tiers_exceeded: false,
    };
    let stored: Option<Vec<NaiveDate>> = leave
        .counted_dates
        .as_ref()
        .map(|dates| dates.iter().map(|day| day.as_naive()).collect());
    let (new_end, counted, added, days, touched) = match (kind, return_date, end_date) {
        (LeaveChangeKind::Cancel, ..) => {
            return Ok(Outcome {
                end_after: None,
                change_x100: -leave.days_x100,
                touched: Some((start, end)),
                ..unchanged
            });
        }
        (LeaveChangeKind::ConfirmReturn, Some(_), _) => return Ok(unchanged),
        (LeaveChangeKind::EarlyReturn, Some(back), _) => {
            let new_end = back.pred_opt().ok_or_else(AppError::internal)?;
            let counted: Vec<NaiveDate> = match stored {
                Some(dates) => dates.into_iter().filter(|day| *day < back).collect(),
                None => {
                    DayCounter::new(tx, Some(employee))
                        .await?
                        .count(tx, leave_type.day_count, start, new_end)
                        .await?
                        .dates
                }
            };
            if counted.is_empty() {
                return Err(invalid("return_date", "NO_LEAVE_DAYS"));
            }
            // A leave that was counted before the dates were kept never grows by coming back early.
            let days = counted_days(&counted)?.min(leave.days);
            let kept = (counted_days(&counted)? == days).then_some(counted);
            (new_end, kept, Vec::new(), days, (back, end))
        }
        (LeaveChangeKind::Extend, _, Some(new_end)) => {
            let first = end.succ_opt().ok_or_else(AppError::internal)?;
            let added = DayCounter::new(tx, Some(employee))
                .await?
                .count(tx, leave_type.day_count, first, new_end)
                .await?
                .dates;
            let days = leave
                .days
                .checked_add(counted_days(&added)?)
                .ok_or_else(AppError::internal)?;
            let counted = stored.map(|dates| dates.into_iter().chain(added.clone()).collect());
            (new_end, counted, added, days, (first, new_end))
        }
        _ => return Err(AppError::internal()),
    };
    let (pay, covered) = if leave_type.balance_rule == BalanceRule::SickTiers {
        requests::tiers_of(tx, employee.id, leave_type, start, new_end, Some(leave.id)).await?
    } else {
        let pay_bp = leave
            .pay_breakdown
            .first()
            .map_or(leave_type.pay_bp, |tier| tier.pay_bp);
        (vec![PayTier { days, pay_bp }], true)
    };
    Ok(Outcome {
        return_date,
        end_after: Some(new_end),
        change_x100: (i64::from(days) - i64::from(leave.days)) * 100,
        touched: Some(touched),
        tiers_exceeded: !covered,
        dates: Some(NewDates {
            end: new_end,
            days,
            counted,
            added,
            pay,
        }),
    })
}

fn counted_days(dates: &[NaiveDate]) -> Result<i32, AppError> {
    i32::try_from(dates.len()).map_err(|_| AppError::internal())
}

/// The rules of new dates, when a change is sent and at its last approval (`except` = the change itself, which waits then and
/// holds its days). The dates themselves were checked before.
pub(crate) async fn check(
    tx: &mut TenantTx,
    employee: &EmployeeFacts,
    leave: &LeaveRequest,
    leave_type: &LeaveType,
    outcome: &Outcome,
    except: Option<(Uuid, i64)>,
) -> Result<(), AppError> {
    let Some(dates) = &outcome.dates else {
        return Ok(());
    };
    let (start, end) = (leave.start_date.as_naive(), leave.end_date.as_naive());
    let days = i64::from(dates.days);
    let event = leave.event_date.map(|day| day.as_naive());
    let extends = dates.end > end;
    // A maternity leave never ends before the weeks the law forbids work in; its other limits hold for a longer one.
    if let Some(event) = event
        && (extends || leave.leave_type_code == codes::MATERNITY)
    {
        events::check_related(
            tx,
            employee.id,
            &leave.leave_type_code,
            event,
            start,
            dates.end,
            days,
            Some(leave.id),
        )
        .await?;
    }
    if !extends {
        return Ok(());
    }
    if dates.added.is_empty() {
        return Err(invalid("end_date", "NO_LEAVE_DAYS"));
    }
    if !employee.active || employee.end_date.is_some_and(|last| dates.end > last) {
        return Err(invalid("end_date", "AFTER_EMPLOYMENT_END"));
    }
    if leave_type.max_days.is_some_and(|max| days > i64::from(max)) {
        return Err(invalid("end_date", "ABOVE_MAX_DAYS"));
    }
    events::check_dates(
        &leave.leave_type_code,
        leave_type.event_rule,
        leave_type.event_window_days,
        event,
        start,
        dates.end,
    )
    .map_err(|(field, code)| invalid(field, code))?;
    let added_x100 = outcome.change_x100;
    if let Some(limit) = leave_type.max_days_per_year {
        let counter = DayCounter::new(tx, Some(employee)).await?;
        requests::check_yearly_limit(
            tx,
            &counter,
            employee.id,
            leave_type,
            &dates.added,
            added_x100,
            limit,
        )
        .await?;
    }
    let first = end.succ_opt().ok_or_else(AppError::internal)?;
    let this_change = except.map(|(id, _)| id);
    if requests::overlaps(tx, employee.id, first, dates.end, None, this_change).await? {
        return Err(conflict(
            "The employee already has leave in these dates.",
            "end_date",
            "OVERLAPS",
        ));
    }
    match leave_type.balance_rule {
        BalanceRule::Accrual => {
            let (balance, _) =
                requests::request_balance(tx, employee, leave_type, start, dates.end).await?;
            let available_x100 = balance.available_x100 + except.map_or(0, |(_, held)| held);
            if available_x100 < added_x100 {
                let left = law::days_text(available_x100.max(0));
                return Err(AppError {
                    code: ErrorCode::ValidationFailed,
                    message: format!("The balance leaves {left} days for a longer leave."),
                    details: vec![field_error("end_date", "INSUFFICIENT_BALANCE")],
                });
            }
        }
        BalanceRule::SickTiers if outcome.tiers_exceeded => {
            return Err(invalid("end_date", "INSUFFICIENT_BALANCE"));
        }
        BalanceRule::SickTiers | BalanceRule::None => {}
    }
    if paper::is_required(leave_type.paper_after_days, days) && leave.paper.is_none() {
        return Err(invalid("end_date", "PAPER_REQUIRED"));
    }
    Ok(())
}

/// Sick leave of a locked run has no list on which HR would see a difference, so its days there never change.
pub(crate) fn closed_by_a_locked_run(leave_type: &LeaveType) -> bool {
    leave_type.pay_tiers.is_some()
}

/// The pay runs with a changed day. 409 [`cancel::SETTLED`] when a final settlement counted the leave. Sick leave of a locked run
/// has no list on which HR would see the difference, so its days
/// there do not change (409 [`PAYROLL_LOCKED`]). With `hold` no settlement of his is sent until the transaction ends.
pub(crate) async fn pay_runs_of(
    leave: &Leave,
    tx: &mut TenantTx,
    employee: &EmployeeFacts,
    leave_type: &LeaveType,
    outcome: &Outcome,
    hold: bool,
) -> Result<Vec<LeavePayRun>, AppError> {
    let Some(days) = outcome.touched else {
        return Ok(Vec::new());
    };
    cancel::refuse_settled(leave, tx, employee, leave_type, days.0, hold).await?;
    let runs = cancel::runs_of(leave, tx, employee, days, false).await?;
    if closed_by_a_locked_run(leave_type) && cancel::any_locked(&runs) {
        return Err(conflict(
            "A changed day of this sick leave is in a locked pay run. Correct it with an entry in the next run.",
            "pay_run",
            PAYROLL_LOCKED,
        ));
    }
    Ok(runs)
}

// --- sending --------------------------------------------------------------------------------------

/// A change that may be sent: everything was checked, nothing is written.
struct Plan {
    employee: EmployeeFacts,
    leave: LeaveRequest,
    leave_type: LeaveType,
    outcome: Outcome,
    pay_runs: Vec<LeavePayRun>,
    sender: Sender,
    private: bool,
}

/// Opens leave `id` for the caller, holds it and checks the change. `hold`: the settlements too, for it is being sent.
async fn plan(
    leave: &Leave,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    id: Uuid,
    input: &LeaveChangeInput,
    hold: bool,
) -> Result<Plan, AppError> {
    // Somebody who may send no change at all hears nothing of the leave.
    let submits = holds(tx, caller, REQUEST_SUBMIT).await?;
    if !submits {
        caller.grants(tx, REQUEST_SUBMIT_ON_BEHALF).await?;
    }
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let id = standing(tx, id).await?;
    let found = load(tx, id).await?.ok_or_else(AppError::not_found)?;
    let own = people::directory::employee_of_membership(tx, caller.principal.membership_id).await?;
    let (employee, sender) = if own == Some(found.employee_id) {
        caller.grants(tx, REQUEST_SUBMIT).await?;
        let employee = people::directory::employee_facts(tx, found.employee_id)
            .await?
            .ok_or_else(AppError::internal)?;
        (employee, Sender::Employee)
    } else {
        let employee =
            require_on_employee(tx, caller, REQUEST_SUBMIT_ON_BEHALF, found.employee_id).await?;
        (employee, Sender::OnBehalf)
    };
    let mut view = PrivateLeave::load(tx).await?;
    let private = found.private_type || view.is_private(&found.leave_type_code);
    if private && !view.sees(tx, caller, employee.id).await? {
        return Err(access::AccessDenied.into());
    }
    ensure_setup(tx).await?;
    requests::lock_submits(tx, employee.id).await?;
    sqlx::query("SELECT id FROM leave_requests WHERE tenant_id = $1 AND id = $2 FOR UPDATE")
        .bind(tenant)
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("lock leave request"))?;
    let request = load(tx, id).await?.ok_or_else(AppError::not_found)?;
    if request.status != LeaveStatus::Approved {
        return Err(conflict(
            "Only an approved leave can be changed.",
            "status",
            NOT_APPROVED,
        ));
    }
    if request.open_change.is_some() {
        return Err(conflict(
            "A change of this leave waits for approval already.",
            "kind",
            CHANGE_OPEN,
        ));
    }
    let policy = tenancy::settings::leave_return_policy(tx).await?;
    let today = leave.today();
    if !allowed(&request, sender, &policy, today).contains(&input.kind) {
        return Err(conflict(
            "This change of the leave cannot be sent now.",
            "kind",
            NOT_OPEN,
        ));
    }
    let dates = (
        input.return_date.map(|day| day.as_naive()),
        input.end_date.map(|day| day.as_naive()),
    );
    asked_dates(&request, input.kind, dates.0, dates.1, today)?;
    let leave_type = types::version(tx, request.leave_type_id)
        .await?
        .ok_or_else(AppError::internal)?;
    let outcome = outcome(tx, &employee, &request, &leave_type, input.kind, dates).await?;
    check(tx, &employee, &request, &leave_type, &outcome, None).await?;
    let pay_runs = pay_runs_of(leave, tx, &employee, &leave_type, &outcome, hold).await?;
    Ok(Plan {
        employee,
        leave: request,
        leave_type,
        outcome,
        pay_runs,
        sender,
        private,
    })
}

/// What [`submit`] would lead to once approved. The same rights and refusals, but the reason is not looked at: the screen
/// shows the effect before it is written.
pub async fn preview(
    leave: &Leave,
    caller: &Caller<'_>,
    id: Uuid,
    input: &LeaveChangeInput,
) -> Result<LeaveChangePreview, AppError> {
    let mut tx = leave
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let plan = plan(leave, &mut tx, caller, id, input, false).await?;
    let today = leave.today();
    let counted = (plan.leave_type.balance_rule != BalanceRule::None).then_some(&plan.leave_type);
    // As in the preview of a direct take-back: sick leave that is still to come is looked at on its first day.
    let as_of = if plan.leave_type.balance_rule == BalanceRule::SickTiers {
        today.max(plan.leave.start_date.as_naive())
    } else {
        today
    };
    // Not estimated: the change is applied, counted and rolled back.
    let before = cancel::available(&mut tx, &plan.employee, counted, as_of).await?;
    crate::change_decision::write(
        &mut tx,
        &plan.leave,
        input.kind,
        &plan.outcome,
        (caller.principal.membership_id, "Preview, rolled back"),
        today,
    )
    .await?;
    let after = cancel::available(&mut tx, &plan.employee, counted, as_of).await?;
    tx.rollback().await?;
    Ok(LeaveChangePreview {
        kind: input.kind,
        start_date: plan.leave.start_date,
        end_date_before: plan.leave.end_date,
        end_date_after: plan.outcome.end_after.map(CivilDate::from_naive),
        days_before_x100: plan.leave.days_x100,
        days_after_x100: plan.leave.days_x100 + plan.outcome.change_x100,
        balance: before.zip(after).map(|(before, after)| LeaveBalanceChange {
            as_of: CivilDate::from_naive(as_of),
            available_before_x100: before,
            available_after_x100: after,
        }),
        pay_may_differ: cancel::any_locked(&plan.pay_runs),
        pay_runs: plan.pay_runs,
    })
}

/// Sends a change of the approved leave `id` into its approval chain. Audited, without the reason.
pub async fn submit(
    leave: &Leave,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &LeaveChangeInput,
) -> Result<LeaveChange, AppError> {
    send(leave, caller, meta, id, input, false).await
}

/// [`submit`], by the person or (`by_punch`) for him by his first punch ([`crate::returns`]).
pub(crate) async fn send(
    leave: &Leave,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &LeaveChangeInput,
    by_punch: bool,
) -> Result<LeaveChange, AppError> {
    let reason = input
        .reason
        .as_deref()
        .map(str::trim)
        .filter(|reason| !reason.is_empty());
    if reason.is_some_and(|reason| !REASON.contains(&reason.chars().count())) {
        return Err(invalid("reason", "LENGTH"));
    }
    let mut tx = leave
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let plan = plan(leave, &mut tx, caller, id, input, true).await?;
    if reason.is_none()
        && (input.kind == LeaveChangeKind::Cancel || plan.sender == Sender::OnBehalf)
    {
        return Err(invalid("reason", "REQUIRED"));
    }
    let (request, outcome) = (&plan.leave, &plan.outcome);
    // First the row, whose id the database gives, then the approval request that names it.
    let change_id: Uuid = sqlx::query_scalar(
        "INSERT INTO leave_changes (tenant_id, leave_request_id, employee_id, kind, end_date_before, end_date_after, \
         return_date, days_change_x100, reason, opened_by_punch, requested_by_membership_id) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(request.id)
    .bind(plan.employee.id)
    .bind(input.kind.db_value())
    .bind(request.end_date.as_naive())
    .bind(outcome.end_after)
    .bind(outcome.return_date)
    .bind(i32::try_from(outcome.change_x100).map_err(|_| AppError::internal())?)
    .bind(reason)
    .bind(by_punch)
    .bind(caller.principal.membership_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("insert leave change"))?;
    // Dates, not hundredths: a half day is one date. The record check reads the same (ops/builtin_request_facts.sql).
    let days = (outcome.change_x100.abs() + 99) / 100;
    let mut facts = json!({
        "leave_request_id": request.id, "kind": input.kind, "days": days,
        "leave_type_code": if plan.private { codes::PRIVATE } else { request.leave_type_code.as_str() },
        "start_date": request.start_date, "end_date_before": request.end_date,
        // As in the preview, on the day it is sent: the approver sees that a locked payslip stays as it is.
        "pay_may_differ": cancel::any_locked(&plan.pay_runs),
    });
    if let Some(map) = facts.as_object_mut() {
        if let Some(end) = outcome.end_after {
            map.insert("end_date_after".to_owned(), json!(end));
        }
        if let Some(back) = outcome.return_date {
            map.insert("return_date".to_owned(), json!(back));
        }
    }
    let approval = approvals::requests::submit_in(
        &leave.approvals,
        &mut tx,
        caller,
        meta,
        &SubmitInput {
            request_type_code: APPROVAL_TYPE_CODE.to_owned(),
            subject_ref: Some(plan.employee.id),
            entity_ref: Some(change_id),
            facts: Some(facts),
        },
    )
    .await?;
    sqlx::query(
        "UPDATE leave_changes SET approval_request_id = $3 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(change_id)
    .bind(approval.id)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("link the approval request of a leave change"))?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: CHANGE_SUBMITTED,
            entity_type: "leave_change",
            entity_id: Some(change_id),
            before: None,
            after: Some(json!({
                "leave_request_id": request.id, "employee_id": plan.employee.id, "kind": input.kind,
                "end_date_before": request.end_date, "end_date_after": outcome.end_after,
                "return_date": outcome.return_date, "days_change_x100": outcome.change_x100,
                "approval_request_id": approval.id, "opened_by_punch": by_punch,
            })),
        },
    )
    .await?;
    let mut sent = read(&mut tx, caller, Rows::One(change_id)).await?;
    tx.commit().await?;
    sent.pop().ok_or_else(AppError::internal)
}

/// The reason code on the CANCEL history row of the approval request (`approval_history.reason`).
const LEAVE_TAKEN_BACK: &str = "leave_taken_back";

/// HR took the leave back directly: the change that waits is closed with its approval request. Nothing happens when none
/// does.
pub(crate) async fn close_open(
    leave: &Leave,
    tx: &mut TenantTx,
    (actor, meta): (&Actor, &RequestMeta),
    leave_id: Uuid,
) -> Result<(), AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let closed: Option<(Uuid, Uuid)> = sqlx::query_as(
        "UPDATE leave_changes SET status = 'CANCELLED', decided_at = now() \
         WHERE tenant_id = $1 AND leave_request_id = $2 AND status = 'PENDING' RETURNING id, approval_request_id",
    )
    .bind(tenant)
    .bind(leave_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("close the change of a leave"))?;
    let Some((id, approval_id)) = closed else {
        return Ok(());
    };
    let engine: &Approvals = &leave.approvals;
    // False = it was decided a moment ago and its job has not run: the job then finds the change closed.
    approvals::requests::cancel_by_module(
        engine,
        tx,
        (actor, meta),
        MODULE,
        approval_id,
        LEAVE_TAKEN_BACK,
    )
    .await?;
    audit::record(
        tx,
        actor,
        meta,
        AuditEvent {
            action: crate::change_decision::DECIDED,
            entity_type: "leave_change",
            entity_id: Some(id),
            before: Some(json!({ "status": LeaveStatus::Pending })),
            after: Some(json!({ "status": LeaveStatus::Cancelled, "leave_request_id": leave_id })),
        },
    )
    .await?;
    Ok(())
}

// --- reading --------------------------------------------------------------------------------------

/// The leave that `id` names: the id of an earlier version gives the leave it belongs to, any other id itself.
pub(crate) async fn standing(tx: &mut TenantTx, id: Uuid) -> Result<Uuid, AppError> {
    let of: Option<Option<Uuid>> = sqlx::query_scalar(
        "SELECT history_of_leave_id FROM leave_requests WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find the leave of a version"))?;
    Ok(of.flatten().unwrap_or(id))
}

/// Needs `leave.request.read` on the employee.
pub async fn sheet(
    leave: &Leave,
    caller: &Caller<'_>,
    id: Uuid,
) -> Result<LeaveChangeSheet, AppError> {
    let mut tx = leave
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, LEAVE_READ).await?;
    let id = standing(&mut tx, id).await?;
    let mut request = load(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    let employee = require_on_employee(&mut tx, caller, LEAVE_READ, request.employee_id).await?;
    let one = std::slice::from_mut(&mut request);
    hide_private(&mut tx, caller, one).await?;
    fill_follow_ups(&mut tx, caller, leave.today(), one).await?;
    let expected = expected_return(&mut tx, &employee, request.end_date.as_naive()).await?;
    let items = read(&mut tx, caller, Rows::OfLeave(id)).await?;
    tx.commit().await?;
    Ok(LeaveChangeSheet {
        leave_request_id: id,
        follow_ups: request.follow_ups,
        expected_return_date: CivilDate::from_naive(expected),
        returned_on: request.returned_on,
        items,
    })
}

/// The first work day of `employee` after `end`: his own schedule and holidays. The day after when he has none in a month.
pub(crate) async fn expected_return(
    tx: &mut TenantTx,
    employee: &EmployeeFacts,
    end: NaiveDate,
) -> Result<NaiveDate, AppError> {
    let first = end.succ_opt().ok_or_else(AppError::internal)?;
    let last = end
        .checked_add_days(Days::new(NEXT_WORK_DAY_WITHIN))
        .ok_or_else(AppError::internal)?;
    let counted = DayCounter::new(tx, Some(employee))
        .await?
        .count(tx, DayCount::Working, first, last)
        .await?;
    Ok(counted.dates.first().copied().unwrap_or(first))
}

/// Needs `leave.request.read`: everyone it covers, and the caller himself. Newest first.
pub async fn list(
    leave: &Leave,
    caller: &Caller<'_>,
    filter: ChangeFilter,
    page: &PageRequest,
) -> Result<LeaveChangePage, AppError> {
    let after = page.cursor.as_deref().map(decode_cursor).transpose()?;
    let mut tx = leave
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let grants = caller.grants(&mut tx, LEAVE_READ).await?;
    let employees: Option<Vec<Uuid>> = match filter.employee_id {
        Some(id) => Some(vec![
            require_on_employee(&mut tx, caller, LEAVE_READ, id)
                .await?
                .id,
        ]),
        None if grants.has_all() => None,
        None => {
            let own =
                people::directory::employee_of_membership(&mut tx, caller.principal.membership_id)
                    .await?;
            let mut employees: Vec<Uuid> = own.into_iter().collect();
            if team_calendar::beyond_self(&grants) {
                let changed: Vec<Uuid> = sqlx::query_scalar(
                    "SELECT DISTINCT employee_id FROM leave_changes WHERE tenant_id = $1",
                )
                .bind(tx.tenant().tenant_id.as_uuid())
                .fetch_all(&mut *tx)
                .await
                .map_err(query_failed("read the employees with a changed leave"))?;
                employees.extend(team_calendar::covered(&mut tx, caller, &grants, &changed).await?);
            }
            Some(employees)
        }
    };
    let rows = Rows::Page {
        employees,
        filter,
        after,
        limit: i64::from(page.limit) + 1,
    };
    let mut items = read(&mut tx, caller, rows).await?;
    tx.commit().await?;
    let limit = usize::try_from(page.limit).unwrap_or(usize::MAX);
    let page = if items.len() > limit {
        items.truncate(limit);
        match items.last() {
            Some(last) => PageInfo::more(format!(
                "{}_{}",
                last.created_at.as_datetime().timestamp_micros(),
                last.id.simple()
            ))
            .map_err(|_| AppError::internal())?,
            None => PageInfo::last(),
        }
    } else {
        PageInfo::last()
    };
    Ok(LeaveChangePage { items, page })
}

fn decode_cursor(cursor: &str) -> Result<(DateTime<Utc>, Uuid), AppError> {
    let bad = || invalid("cursor", "INVALID_VALUE");
    let (micros, id) = cursor.split_once('_').ok_or_else(bad)?;
    let micros: i64 = micros.parse().map_err(|_| bad())?;
    let at = DateTime::from_timestamp_micros(micros).ok_or_else(bad)?;
    Ok((at, Uuid::try_parse(id).map_err(|_| bad())?))
}

/// Which changes [`read`] gives, newest first.
enum Rows {
    One(Uuid),
    OfLeave(Uuid),
    Page {
        /// `None` = the whole company.
        employees: Option<Vec<Uuid>>,
        filter: ChangeFilter,
        after: Option<(DateTime<Utc>, Uuid)>,
        limit: i64,
    },
}

/// The changes, with the names of their people, masked for the caller. No permission check.
async fn read(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    rows: Rows,
) -> Result<Vec<LeaveChange>, AppError> {
    let (one, of_leave, employees, filter, after, limit) = match rows {
        Rows::One(id) => (Some(id), None, None, ChangeFilter::default(), None, 1),
        Rows::OfLeave(id) => (None, Some(id), None, ChangeFilter::default(), None, 200),
        Rows::Page {
            employees,
            filter,
            after,
            limit,
        } => (None, None, employees, filter, after, limit),
    };
    let (after_at, after_id) = after.unzip();
    let rows = sqlx::query(
        "SELECT c.id, c.leave_request_id, c.employee_id, r.leave_type_code, r.start_date, c.kind, c.end_date_before, \
         c.end_date_after, c.return_date, c.days_change_x100, c.reason, c.status, c.opened_by_punch, \
         c.approval_request_id, c.requested_by_membership_id, c.decided_at, c.created_at, \
         COALESCE(r.cancelled_at <= c.decided_at, false) AS taken_back \
         FROM leave_changes c JOIN leave_requests r ON r.tenant_id = c.tenant_id AND r.id = c.leave_request_id \
         WHERE c.tenant_id = $1 AND ($2::uuid IS NULL OR c.id = $2) AND ($3::uuid IS NULL OR c.leave_request_id = $3) \
           AND ($4::uuid[] IS NULL OR c.employee_id = ANY($4)) AND ($5::text IS NULL OR c.status = $5) \
           AND ($6::text IS NULL OR c.kind = $6) AND ($7::timestamptz IS NULL OR (c.created_at, c.id) < ($7, $8)) \
         ORDER BY c.created_at DESC, c.id DESC LIMIT $9",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(one)
    .bind(of_leave)
    .bind(employees)
    .bind(filter.status.map(LeaveStatus::db_value))
    .bind(filter.kind.map(LeaveChangeKind::db_value))
    .bind(after_at)
    .bind(after_id)
    .bind(limit)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read leave changes"))?;
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let mut ids: Vec<Uuid> = rows
        .iter()
        .map(|row| row.try_get("employee_id"))
        .collect::<Result<_, _>>()
        .map_err(query_failed("read leave change"))?;
    ids.sort_unstable();
    ids.dedup();
    let people: HashMap<Uuid, EmployeeRef> = people::insights::employee_refs(tx, &ids)
        .await?
        .into_iter()
        .map(|employee| (employee.id, employee))
        .collect();
    let mut view = PrivateLeave::load(tx).await?;
    let mut items = Vec::with_capacity(rows.len());
    for row in &rows {
        let mut change = to_change(row, &people).map_err(query_failed("read leave change"))?;
        // Closed although it was approved: only a leave that was taken back or pay that was closed does that.
        if change.status == LeaveStatus::Cancelled
            && approvals::requests::status_of(tx, change.approval_request_id).await?
                == Some(RequestStatus::Approved)
        {
            let taken_back: bool = row
                .try_get("taken_back")
                .map_err(query_failed("read leave change"))?;
            change.not_applied = Some(if taken_back {
                LeaveChangeNotApplied::LeaveChanged
            } else {
                LeaveChangeNotApplied::PayrollLocked
            });
        }
        if !view
            .shows(tx, caller, change.employee_id, &change.leave_type_code)
            .await?
        {
            change.leave_type_code = codes::PRIVATE.to_owned();
            change.reason = None;
        }
        items.push(change);
    }
    Ok(items)
}

fn to_change(
    row: &sqlx::postgres::PgRow,
    people: &HashMap<Uuid, EmployeeRef>,
) -> Result<LeaveChange, sqlx::Error> {
    let decode = |what: &str| sqlx::Error::Decode(format!("unknown {what}").into());
    let kind: String = row.try_get("kind")?;
    let status: String = row.try_get("status")?;
    let employee_id: Uuid = row.try_get("employee_id")?;
    let date = |name: &str| {
        row.try_get::<Option<NaiveDate>, _>(name)
            .map(|day| day.map(CivilDate::from_naive))
    };
    Ok(LeaveChange {
        id: row.try_get("id")?,
        leave_request_id: row.try_get("leave_request_id")?,
        employee_id,
        employee: people
            .get(&employee_id)
            .cloned()
            .ok_or_else(|| decode("employee"))?,
        leave_type_code: row.try_get("leave_type_code")?,
        kind: LeaveChangeKind::from_db(&kind).ok_or_else(|| decode("change kind"))?,
        start_date: CivilDate::from_naive(row.try_get("start_date")?),
        end_date_before: CivilDate::from_naive(row.try_get("end_date_before")?),
        end_date_after: date("end_date_after")?,
        return_date: date("return_date")?,
        days_change_x100: i64::from(row.try_get::<i32, _>("days_change_x100")?),
        reason: row.try_get("reason")?,
        status: LeaveStatus::from_db(&status).ok_or_else(|| decode("status"))?,
        not_applied: None,
        opened_by_punch: row.try_get("opened_by_punch")?,
        approval_request_id: row.try_get("approval_request_id")?,
        requested_by_membership_id: row.try_get("requested_by_membership_id")?,
        decided_at: row
            .try_get::<Option<DateTime<Utc>>, _>("decided_at")?
            .map(Timestamp::from_datetime),
        created_at: Timestamp::from_datetime(row.try_get("created_at")?),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2027, 3, d).unwrap()
    }

    /// An annual leave from 10 to 20 March.
    fn leave() -> LeaveRequest {
        LeaveRequest {
            id: Uuid::now_v7(),
            employee_id: Uuid::now_v7(),
            leave_type_id: Uuid::now_v7(),
            leave_type_code: "annual".to_owned(),
            start_date: CivilDate::from_naive(day(10)),
            end_date: CivilDate::from_naive(day(20)),
            days: 11,
            days_x100: 1100,
            half_day: None,
            pay_breakdown: Vec::new(),
            status: LeaveStatus::Approved,
            approval_request_id: Some(Uuid::now_v7()),
            requested_by_membership_id: None,
            note: None,
            decided_at: None,
            created_at: Timestamp::from_datetime(DateTime::UNIX_EPOCH),
            cancellation: None,
            paper: None,
            event_date: None,
            warnings: Vec::new(),
            counted_dates: None,
            follow_ups: Vec::new(),
            open_change: None,
            returned_on: None,
            type_self_service: true,
            type_enabled: true,
            private_type: false,
        }
    }

    fn policy(confirmation_required: bool) -> LeaveReturnPolicy {
        LeaveReturnPolicy {
            confirmation_required,
            confirmed_types: vec!["annual".to_owned()],
            required_since: None,
            follow_up_days: 2,
        }
    }
    use LeaveChangeKind::{Cancel, ConfirmReturn, EarlyReturn, Extend};

    #[test]
    fn what_the_employee_may_send_follows_the_day() {
        let may = |on, d| allowed(&leave(), Sender::Employee, &policy(on), day(d));
        assert_eq!(may(false, 9), [Cancel, Extend]);
        assert_eq!(may(false, 10), [EarlyReturn, Extend]);
        assert_eq!(may(false, 22), [EarlyReturn, Extend]);
        assert_eq!(may(false, 23), []);
        assert_eq!(may(true, 20), [EarlyReturn, Extend]);
        assert_eq!(may(true, 21), [EarlyReturn, Extend, ConfirmReturn]);
        // He is asked until he confirms, and until then the leave can still be extended.
        assert_eq!(may(true, 30), [Extend, ConfirmReturn]);
    }

    #[test]
    fn hr_is_not_bound_to_the_days_after_the_leave() {
        let may = |on, d| allowed(&leave(), Sender::OnBehalf, &policy(on), day(d));
        assert_eq!(may(false, 9), [Cancel, Extend]);
        assert_eq!(may(false, 30), [Cancel, EarlyReturn, Extend]);
        assert_eq!(may(true, 30), LeaveChangeKind::ALL);
    }

    #[test]
    fn nothing_follows_a_leave_that_waits_was_imported_or_is_being_changed() {
        let none = |change: fn(&mut LeaveRequest)| {
            let mut one = leave();
            change(&mut one);
            allowed(&one, Sender::OnBehalf, &policy(true), day(30))
        };
        assert_eq!(none(|one| one.status = LeaveStatus::Pending), []);
        assert_eq!(none(|one| one.status = LeaveStatus::Cancelled), []);
        assert_eq!(none(|one| one.approval_request_id = None), []);
        assert_eq!(
            none(|one| {
                one.open_change = Some(LeaveOpenChange {
                    id: Uuid::nil(),
                    kind: Extend,
                });
            }),
            []
        );
        // Back at work: only HR, and only the whole leave.
        let back = |one: &mut LeaveRequest| one.returned_on = Some(CivilDate::from_naive(day(21)));
        assert_eq!(none(back), [Cancel]);
        let mut returned = leave();
        back(&mut returned);
        assert_eq!(
            allowed(&returned, Sender::Employee, &policy(true), day(30)),
            []
        );
        // Another type is not asked about, and one that only HR records is extended by HR alone.
        assert_eq!(
            none(|one| one.leave_type_code = "marriage".to_owned()),
            [Cancel, EarlyReturn, Extend]
        );
        let mut recorded = leave();
        recorded.type_self_service = false;
        assert_eq!(
            allowed(&recorded, Sender::Employee, &policy(false), day(12)),
            [EarlyReturn]
        );
    }

    #[test]
    fn the_dates_of_a_change_lie_where_they_belong() {
        let asked = |kind, back: Option<u32>, end: Option<u32>| {
            asked_dates(&leave(), kind, back.map(day), end.map(day), day(25))
                .err()
                .map(|error| {
                    let codes: Vec<String> = error
                        .details
                        .into_iter()
                        .map(|one| format!("{} {}", one.field, one.code))
                        .collect();
                    codes.join(", ")
                })
                .unwrap_or_default()
        };
        assert_eq!(asked(Cancel, None, None), "");
        assert_eq!(asked(EarlyReturn, Some(11), None), "");
        assert_eq!(asked(EarlyReturn, Some(20), None), "");
        assert_eq!(
            asked(EarlyReturn, Some(10), None),
            "return_date OUT_OF_RANGE"
        );
        assert_eq!(
            asked(EarlyReturn, Some(21), None),
            "return_date OUT_OF_RANGE"
        );
        assert_eq!(asked(Extend, None, Some(21)), "");
        assert_eq!(asked(Extend, None, Some(20)), "end_date OUT_OF_RANGE");
        assert_eq!(asked(ConfirmReturn, Some(21), None), "");
        assert_eq!(
            asked(ConfirmReturn, Some(20), None),
            "return_date OUT_OF_RANGE"
        );
        assert_eq!(
            asked(ConfirmReturn, Some(26), None),
            "return_date IN_FUTURE"
        );
        assert_eq!(
            asked(Extend, Some(21), None),
            "return_date NOT_EXPECTED, end_date REQUIRED"
        );
    }

    #[test]
    fn the_default_chain_is_valid() {
        assert!(approvals::chain::validate_steps(&approval_type().default_steps).is_ok());
    }
}
