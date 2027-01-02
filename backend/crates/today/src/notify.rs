//! The proactive-alert scan (card T-0130): run at the end of the daily job `today.alerts.generate`
//! (same schedule, same transaction — no second scheduler). For the whole company it writes in-app
//! notifications through `alerts::notify`:
//!
//! | Kind | When | To |
//! |------|------|----|
//! | DOCUMENT_EXPIRING | an ACTIVE employee's identity document is within a lead day of expiry (0 = expired) | HR + direct manager |
//! | CONTRACT_ENDING | the end of his latest fixed-term contract is within a lead day (0 = ended, still active) | HR + direct manager |
//! | PROBATION_ENDING | the end of probation is within a lead day (nothing once it passed) | HR + direct manager |
//! | CUSTODY_UNACKNOWLEDGED | an OPEN handover is unacknowledged `custody_ack_days` after it | the employee + HR + direct manager |
//! | CUSTODY_RETURN_DUE | an item is expected back within 7 days, then within 1 (T-0154) | the employee |
//! | CUSTODY_RETURN_OVERDUE | the expected return has passed and the item is still out (T-0154) | who may take it back (`custody.assignment.manage` over him), not he himself |
//! | SALARY_RECEIPT_REMINDER | a recorded salary payment is unanswered `payroll.receipt_reminder_days` after it (T-0150) | the employee, once |
//! | APPROVAL_PENDING_LONG | a request waits `approval_pending_days` after it was submitted | its approver(s) + HR, never the person it is about when he must not know of it |
//! | APPROVAL_REMINDER | the step of a request reaches its time limit within `approvals.remind_before_days` (T-0206) | whoever may decide it |
//! | OBJECTION_UNANSWERED | an objection to a penalty is still open after its answer deadline (T-0142) | its deciders + the employee |
//! | VIOLATION_NOT_TOLD | nobody has the task to tell an employee of his violation (T-0327), and again in the last 7 of the 30 days | who may record on him, not he himself |
//!
//! "HR" = the holders of `alerts.hr_alert.receive` whose scope covers the employee; "direct
//! manager" = manager-chain level 1 when his `today.board.read` grants cover the employee (D3).
//! Lead days are the company setting `alerts.lead_days` (default 60 / 30 / 7). Idempotent: one
//! notification per recipient and (record, due date, threshold) — a re-run adds nothing, a renewed
//! document (new due date) is told again. Rows hold ids, codes and dates only.

use std::collections::HashMap;

use access::Subject;
use alerts::recipients::{Holders, hr_and_direct_manager};
use alerts::{EntityType, Notice, NotificationKind, NotificationParams};
use chrono::{DateTime, Days, TimeDelta, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate};
use people::insights::{ContractDateKind, EmployeeScope};
use serde::Serialize;
use uuid::Uuid;

use crate::generate::bucket;

/// A contract that ended up to this many days ago while the employee is still active.
const CONTRACT_LOOKBACK_DAYS: u64 = 365;
/// The employee is reminded of an expected custody return this many days before it (spec 13 §15).
const CUSTODY_RETURN_DAYS: [i32; 2] = [7, 1];
/// A salary reminder that a missed run did not send is still sent this many days later, not after.
const RECEIPT_CATCH_UP_DAYS: u64 = 7;

/// What one scan did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Scanned {
    /// Alerts that apply today (before recipients).
    pub alerts: usize,
    /// New notification rows written by this scan.
    pub created: u64,
}

/// The people an alert goes to, with the subjects read once per employee.
struct Audience {
    hr: Holders,
    managers: Holders,
    /// Who hands custody out and takes it back.
    custody: Holders,
    subjects: HashMap<Uuid, Option<Subject>>,
}

impl Audience {
    async fn load(tx: &mut TenantTx) -> Result<Self, AppError> {
        Ok(Audience {
            hr: Holders::of(tx, alerts::HR_ALERT_RECEIVE).await?,
            managers: Holders::of(tx, crate::BOARD_READ).await?,
            custody: Holders::of(tx, custody::ASSIGNMENT_MANAGE).await?,
            subjects: HashMap::new(),
        })
    }

    async fn subject(
        &mut self,
        tx: &mut TenantTx,
        employee_id: Uuid,
    ) -> Result<Option<Subject>, AppError> {
        if let Some(subject) = self.subjects.get(&employee_id) {
            return Ok(subject.clone());
        }
        let subject = people::directory::subject_of_employee(tx, employee_id).await?;
        self.subjects.insert(employee_id, subject.clone());
        Ok(subject)
    }

    /// HR covering the employee + his direct manager when allowed.
    async fn about(&mut self, tx: &mut TenantTx, employee_id: Uuid) -> Result<Vec<Uuid>, AppError> {
        Ok(match self.subject(tx, employee_id).await? {
            Some(subject) => hr_and_direct_manager(&self.hr, &self.managers, &subject),
            None => Vec::new(),
        })
    }
}

/// One scan for the transaction's tenant at `now` (see the module docs).
pub async fn scan(
    tx: &mut TenantTx,
    guards: &[std::sync::Arc<dyn approvals::DecideGuard>],
    now: DateTime<Utc>,
) -> Result<Scanned, AppError> {
    let today = approvals::saudi_date(now);
    let settings = alerts::settings::current(tx).await?;
    let lead_days = settings.lead_days.clone();
    let mut with_due_day = lead_days.clone();
    with_due_day.push(0);
    let furthest = lead_days.iter().copied().max().unwrap_or(0);
    let mut audience = Audience::load(tx).await?;
    let mut scanned = Scanned::default();

    // A kind the company switched off (`alerts.disabled_kinds`) is not even read.
    let documents = if settings.is_enabled(NotificationKind::DocumentExpiring) {
        people::insights::expiring_documents(tx, &EmployeeScope::All, today, furthest, None).await?
    } else {
        Vec::new()
    };
    for document in documents {
        let Some(threshold) = bucket(i64::from(document.days_left), &with_due_day) else {
            continue;
        };
        let due = document.expiry_date.civil_date();
        let notice = Notice::new(
            NotificationKind::DocumentExpiring,
            EntityType::IdentityDocument,
            document.document_id,
        )
        .about(Some(document.employee_id))
        .with(NotificationParams {
            document_type: Some(document.document_type.db_value().to_owned()),
            due_date: Some(due),
            threshold_days: Some(threshold),
            ..NotificationParams::default()
        })
        .once_per(threshold_key(due, threshold));
        let recipients = audience.about(tx, document.employee_id).await?;
        scanned.alerts += 1;
        scanned.created += alerts::notify(tx, &notice, &recipients).await?;
    }

    let from = today
        .checked_sub_days(Days::new(CONTRACT_LOOKBACK_DAYS))
        .unwrap_or(today);
    let to = today
        .checked_add_days(Days::new(u64::try_from(furthest).unwrap_or(0)))
        .unwrap_or(today);
    for date in people::insights::contract_dates(tx, &EmployeeScope::All, today, from, to).await? {
        let (kind, thresholds) = match date.kind {
            ContractDateKind::ContractEnd => (NotificationKind::ContractEnding, &with_due_day),
            // No alert once probation passed: the lead days have no 0.
            ContractDateKind::ProbationEnd => (NotificationKind::ProbationEnding, &lead_days),
        };
        if !settings.is_enabled(kind) {
            continue;
        }
        let Some(threshold) = bucket(i64::from(date.days_left), thresholds) else {
            continue;
        };
        let notice = Notice::new(kind, EntityType::Contract, date.contract_id)
            .about(Some(date.employee.id))
            .with(NotificationParams {
                due_date: Some(date.date),
                threshold_days: Some(threshold),
                ..NotificationParams::default()
            })
            .once_per(threshold_key(date.date, threshold));
        let recipients = audience.about(tx, date.employee.id).await?;
        scanned.alerts += 1;
        scanned.created += alerts::notify(tx, &notice, &recipients).await?;
    }

    let handed_over_by = today
        .checked_sub_days(Days::new(
            u64::try_from(settings.custody_ack_days).unwrap_or(3),
        ))
        .unwrap_or(today);
    let open_handovers = if settings.is_enabled(NotificationKind::CustodyUnacknowledged) {
        custody::assignments::unacknowledged(tx, handed_over_by).await?
    } else {
        Vec::new()
    };
    for open in open_handovers {
        let notice = Notice::new(
            NotificationKind::CustodyUnacknowledged,
            EntityType::CustodyAssignment,
            open.assignment_id,
        )
        .about(Some(open.employee_id))
        .with(NotificationParams {
            due_date: Some(CivilDate::from_naive(open.assigned_on)),
            // T-0140 (UAT L14): the real days since the handover, not the setting's threshold.
            pending_days: Some(days_since(open.assigned_on, today)),
            ..NotificationParams::default()
        });
        let mut recipients = audience.about(tx, open.employee_id).await?;
        // Only the employee can acknowledge in the app.
        if let Some(own) = audience
            .subject(tx, open.employee_id)
            .await?
            .and_then(|subject| subject.membership_id)
        {
            recipients.push(own);
        }
        scanned.alerts += 1;
        scanned.created += alerts::notify(tx, &notice, &recipients).await?;
    }

    custody_returns(tx, today, &settings, &mut audience, &mut scanned).await?;
    salary_receipts(tx, today, &mut scanned).await?;

    let submitted_before = now - TimeDelta::days(i64::from(settings.approval_pending_days));
    let waiting = if settings.is_enabled(NotificationKind::ApprovalPendingLong) {
        approvals::requests::waiting_since(tx, submitted_before).await?
    } else {
        Vec::new()
    };
    for request in waiting {
        let notice = Notice::new(
            NotificationKind::ApprovalPendingLong,
            EntityType::ApprovalRequest,
            request.request_id,
        )
        .about(request.about.employee_id)
        .with(NotificationParams {
            request_type_code: Some(request.request_type_code.clone()),
            period: request.about.period.clone(),
            legal_entity_id: request.about.legal_entity_id,
            pending_days: Some(settings.approval_pending_days),
            ..NotificationParams::default()
        })
        .once_per(request.activation.to_string());
        let mut recipients = request.approvers.clone();
        match request.employee_id {
            Some(employee_id) => {
                if let Some(subject) = audience.subject(tx, employee_id).await? {
                    recipients.extend(audience.hr.covering(&subject));
                }
            }
            None => recipients.extend(audience.hr.company_wide()),
        }
        // Of some kinds the person it is about must not know (`approvals::kinds`, T-0299).
        if !request.subject_told {
            let user = match request.employee_id {
                Some(employee_id) => audience.subject(tx, employee_id).await?,
                None => None,
            }
            .and_then(|subject| subject.membership_id);
            recipients.retain(|member| {
                Some(*member) != user && Some(*member) != request.subject_membership
            });
        }
        scanned.alerts += 1;
        scanned.created += alerts::notify(tx, &notice, &recipients).await?;
    }
    approvals::settle_decided_notices(tx).await?;
    // The company's days before the time limit of a step; 0 = off (T-0206).
    let days = tenancy::settings::current_settings(tx)
        .await?
        .approval_remind_before_days;
    let org = people::directory::PeopleDirectory;
    let reminded = approvals::remind::before_limit(tx, &org, guards, now, days).await?;
    scanned.alerts += reminded.requests;
    scanned.created += reminded.notices;
    // Objections past their answer deadline: marked unanswered once, deciders + employee alerted
    // (T-0142). Never decided by the scan.
    let unanswered = discipline::objections::scan_unanswered(tx, now).await?;
    scanned.alerts += usize::try_from(unanswered).unwrap_or(usize::MAX);
    let (untold, created) = discipline::case::warn_untold(tx, None, today).await?;
    scanned.alerts += untold;
    scanned.created += created;
    Ok(scanned)
}

/// CUSTODY_RETURN_DUE / CUSTODY_RETURN_OVERDUE: items expected back soon (the employee) or already
/// late (the custody officers over him, who can take them back or move the day; once per expected date).
async fn custody_returns(
    tx: &mut TenantTx,
    today: chrono::NaiveDate,
    settings: &alerts::settings::AlertSettings,
    audience: &mut Audience,
    scanned: &mut Scanned,
) -> Result<(), AppError> {
    for item in custody::assignments::expected_returns(tx, today).await? {
        let days_left = (item.expected_return_on - today).num_days();
        let due = CivilDate::from_naive(item.expected_return_on);
        let (kind, threshold) = if days_left < 0 {
            (NotificationKind::CustodyReturnOverdue, 0)
        } else {
            let Some(threshold) = bucket(days_left, &CUSTODY_RETURN_DAYS) else {
                continue;
            };
            (NotificationKind::CustodyReturnDue, threshold)
        };
        if !settings.is_enabled(kind) {
            continue;
        }
        let Some(subject) = audience.subject(tx, item.employee_id).await? else {
            continue;
        };
        let recipients: Vec<Uuid> = if kind == NotificationKind::CustodyReturnOverdue {
            let mut officers = audience.custody.covering(&subject);
            officers.retain(|membership| Some(*membership) != subject.membership_id);
            officers
        } else {
            subject.membership_id.into_iter().collect()
        };
        let notice = Notice::new(kind, EntityType::CustodyAssignment, item.assignment_id)
            .about(Some(item.employee_id))
            .with(NotificationParams {
                due_date: Some(due),
                threshold_days: Some(threshold),
                ..NotificationParams::default()
            })
            .once_per(threshold_key(due, threshold));
        scanned.alerts += 1;
        scanned.created += alerts::notify(tx, &notice, &recipients).await?;
    }
    Ok(())
}

/// SALARY_RECEIPT_REMINDER: the one reminder to say whether the salary arrived (T-0150).
async fn salary_receipts(
    tx: &mut TenantTx,
    today: chrono::NaiveDate,
    scanned: &mut Scanned,
) -> Result<(), AppError> {
    let wait = tenancy::settings::current_settings(tx)
        .await?
        .receipt_reminder_days;
    let recorded_by = today
        .checked_sub_days(Days::new(u64::from(wait)))
        .unwrap_or(today);
    let from = recorded_by
        .checked_sub_days(Days::new(RECEIPT_CATCH_UP_DAYS))
        .unwrap_or(recorded_by);
    let waiting = payroll::receipts::unanswered(tx, from, recorded_by).await?;
    let employees: Vec<Uuid> = waiting.iter().map(|payment| payment.employee_id).collect();
    let users = people::directory::memberships_of(tx, &employees).await?;
    for payment in waiting {
        let Some(user) = users.get(&payment.employee_id) else {
            continue;
        };
        scanned.alerts += 1;
        scanned.created += alerts::notify(tx, &payment.reminder(), &[*user]).await?;
    }
    Ok(())
}

/// `YYYY-MM-DD.<threshold>`: a new due date (renewed document, extended contract) is a new alert.
fn threshold_key(due: CivilDate, threshold: i32) -> String {
    format!("{due}.{threshold}")
}

/// Whole days from `from` to `to` (0 when `to` is not later), capped at the notification bound.
fn days_since(from: chrono::NaiveDate, to: chrono::NaiveDate) -> i32 {
    i32::try_from((to - from).num_days().clamp(0, MAX_PENDING_DAYS)).unwrap_or(0)
}

/// The largest `pending_days` a notification holds (`alerts::NotificationParams::check`).
const MAX_PENDING_DAYS: i64 = 36_600;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custody_days_are_the_real_days_since_the_handover() {
        let day = |m, d| chrono::NaiveDate::from_ymd_opt(2026, m, d).unwrap();
        assert_eq!(days_since(day(6, 1), day(12, 13)), 195);
        assert_eq!(days_since(day(12, 13), day(12, 13)), 0);
        assert_eq!(days_since(day(12, 14), day(12, 13)), 0);
    }

    #[test]
    fn lead_day_buckets_with_the_due_day() {
        let leads = [60, 30, 7, 0];
        assert_eq!(bucket(61, &leads), None);
        assert_eq!(bucket(60, &leads), Some(60));
        assert_eq!(bucket(31, &leads), Some(60));
        assert_eq!(bucket(30, &leads), Some(30));
        assert_eq!(bucket(8, &leads), Some(30));
        assert_eq!(bucket(7, &leads), Some(7));
        assert_eq!(bucket(1, &leads), Some(7));
        assert_eq!(bucket(0, &leads), Some(0));
        assert_eq!(bucket(-5, &leads), Some(0));
        // Probation: lead days only, nothing once it passed.
        assert_eq!(bucket(-1, &[60, 30, 7]), None);
        assert_eq!(bucket(0, &[60, 30, 7]), Some(7));
    }

    #[test]
    fn threshold_keys_are_valid_discriminators() {
        let key = threshold_key(CivilDate::from_ymd(2027, 1, 5).unwrap(), 30);
        assert_eq!(key, "2027-01-05.30");
    }
}
