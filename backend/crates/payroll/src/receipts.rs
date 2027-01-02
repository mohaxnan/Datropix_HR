//! Did the salary arrive (card T-0150 slice 2, specs/ux/16-pay-the-month.md §5): the employee answers for
//! himself, or HR records the sheet he signed. Silence is never turned into "received".
//!
//! - Only the employee says that nothing arrived, and what he says is not HR's to take back: after it only a
//!   sheet signed on that day or later counts, and HR never undoes his "received".
//! - A sheet never silences him: he is told that HR recorded one, and may still say "not received". The sheet stays
//!   in the history and the salary counts as not received until HR settles it with him.
//! - He is asked once when the payment is recorded and reminded once ([`unanswered`], daily scan of `today`).
//! - He answers on his payslip, so he is asked and reminded only while his pay group shows it to him (T-0280), and asked
//!   when it is shown later ([`ask_when_shown`]). He is told of a sheet all the same: while he cannot open the payslip the
//!   notice ([`ASK_HR`]) sends him to HR.
//! - Notices carry the month, never an amount, a reference, a reason or a note.

use std::collections::BTreeSet;

use access::Caller;
use alerts::recipients::Holders;
use alerts::{EntityType, Notice, NotificationKind, NotificationParams};
use audit::RequestMeta;
use chrono::NaiveDate;
use db::TenantTx;
use kernel::{AppError, CivilDate};
use serde::Deserialize;
use uuid::Uuid;

use crate::group_rights::{GroupRight, on_run};
use crate::pay_group_settings::shown_runs;
use crate::payments::{
    Amount, MAX_NOTE, PAYMENT_RECORD, PayslipPayment, REASON, RunPayments, SalaryPaymentAction,
    SalaryPaymentEventKind, SalaryPaymentStatus, SalaryPaymentTarget, SalaryPaymentUndoInput, Save,
    amounts_of, announce, can_answer, check_targets, is_repeat, lock_runs, log_save, month_of,
    of_employee, pick, require_tracked, rows_now, trimmed,
};
use crate::payslips::own_payslip;
use crate::runs::{PayrollRun, load, lock_status};
use crate::{Payroll, conflict, field_error, invalid, query_failed};

// --- the employee's answer ----------------------------------------------------------------------

/// What the employee says about his salary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SalaryAnswer {
    /// It arrived. He cannot take this back.
    Received,
    /// Nothing arrived, also when HR recorded a signed sheet. HR is told at once; he can still confirm later.
    NotReceived,
}

/// The caller's answer about his own salary.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct SalaryAnswerInput {
    pub answer: SalaryAnswer,
    /// With NOT_RECEIVED only (NOT_ALLOWED), up to 300 characters (TOO_LONG). HR reads it.
    pub note: Option<String>,
    /// `payment.version` of the payslip. 409 STALE when the payment changed since: read it again.
    pub expected_version: i32,
}

/// Needs `payroll.payslip.read_own`: only ever the caller's own payslip. 404 unknown run, not locked, or no
/// payslip of the caller in it; 409 `status` NOT_TRACKED, `expected_version` STALE. The same answer again changes
/// nothing. Audited.
pub async fn answer_own(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    run_id: Uuid,
    input: &SalaryAnswerInput,
) -> Result<PayslipPayment, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let (payslip, _) = own_payslip(&mut tx, caller, run_id, module.today()).await?;
    let note = trimmed(input.note.as_deref());
    if note.is_some() && input.answer == SalaryAnswer::Received {
        return Err(invalid("note", "NOT_ALLOWED"));
    }
    if note.as_ref().is_some_and(|n| n.chars().count() > MAX_NOTE) {
        return Err(invalid("note", "TOO_LONG"));
    }
    let run = lock_status(&mut tx, run_id).await?;
    require_tracked(&run)?;
    let employee = payslip.employee_id;
    let amount = amounts_of(&mut tx, run_id, Some(employee))
        .await?
        .pop()
        .ok_or_else(AppError::internal)?;
    let (kind, wanted) = match input.answer {
        SalaryAnswer::Received => (
            SalaryPaymentEventKind::Received,
            SalaryPaymentStatus::Received,
        ),
        SalaryAnswer::NotReceived => (
            SalaryPaymentEventKind::NotReceived,
            SalaryPaymentStatus::NotReceived,
        ),
    };
    if amount.status != wanted {
        if !can_answer(amount.status, amount.via) || amount.version != input.expected_version {
            return Err(conflict(
                "The record of this salary changed before your answer. Nothing was saved.",
                "expected_version",
                "STALE",
            ));
        }
        let place = amount.place_id.ok_or_else(AppError::internal)?;
        // A salary that was paid with a later one keeps that later run open or completes it.
        let paid_at = match amount.home_run() {
            Some(home) => lock_status(&mut tx, home).await?,
            None => run.clone(),
        };
        sqlx::query(
            "UPDATE payroll_salary_places SET state = $3, \
                    receipt_via = CASE WHEN $3 = 'RECEIVED' THEN 'EMPLOYEE' END \
             WHERE tenant_id = $1 AND id = $2",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(place)
        .bind(match wanted {
            SalaryPaymentStatus::Received => "RECEIVED",
            _ => "NOT_RECEIVED",
        })
        .execute(&mut *tx)
        .await
        .map_err(query_failed("answer a payment"))?;
        let save = Save {
            note,
            ..Save::new(run_id, kind, [amount.payslip_id])
        };
        let version = amount.version + 1;
        log_save(&mut tx, caller, meta, &save, None, &[place], &[amount]).await?;
        if input.answer == SalaryAnswer::NotReceived {
            let mut hr = Holders::of(&mut tx, PAYMENT_RECORD).await?.company_wide();
            hr.retain(|member| *member != caller.principal.membership_id);
            let notice = notice(
                NotificationKind::SalaryNotReceived,
                (run.id, &run.month),
                (payslip.id, employee),
            )
            .once_per(format!("{}-{version}", place.simple()));
            alerts::notify(&mut tx, &notice, &hr).await?;
        }
        let now = load(&mut tx, paid_at.id)
            .await?
            .and_then(|run| run.payment)
            .ok_or_else(AppError::internal)?;
        announce(&mut tx, &paid_at, &now, &[employee]).await?;
    }
    let shown = of_employee(&mut tx, employee, &[run_id])
        .await?
        .remove(&run_id)
        .ok_or_else(AppError::internal)?;
    tx.commit().await?;
    Ok(shown)
}

// --- the signed sheet ---------------------------------------------------------------------------

/// The sheet these people signed: their money arrived. Refusals name the person as `payslips[n]`, and then
/// nothing is stored: 400 OWN_SALARY, NOT_IN_RUN, DUPLICATE, SHEET_BEFORE_PAYMENT (signed before the payment date),
/// SHEET_BEFORE_DENIAL (he said later that nothing arrived: a sheet signed on that day or after it is needed); 409
/// ALREADY_RECEIVED, NOTHING_TO_PAY, STALE (also when no payment is recorded). 400 `payslips` REQUIRED or TOO_MANY.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct SalaryReceiptInput {
    /// 1–500 people who signed on the same day.
    pub payslips: Vec<SalaryPaymentTarget>,
    /// The day on the sheet, at most today in Saudi Arabia (FUTURE_DATE).
    pub received_on: CivilDate,
    /// As in SalaryPaymentInput.
    pub idempotency_key: Uuid,
}

/// Needs `payroll.run.manage`. Records the signed sheet: all of these people or nobody. 404 unknown run; 409
/// RUN_NOT_LOCKED, NOT_TRACKED; the others see [`SalaryReceiptInput`]. Audited.
pub async fn record_sheet(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    run_id: Uuid,
    input: &SalaryReceiptInput,
) -> Result<RunPayments, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    on_run(&mut tx, caller, GroupRight::RecordPayments, run_id).await?;
    check_targets(&input.payslips)?;
    let received_on = input.received_on.as_naive();
    if received_on > module.today() {
        return Err(invalid("received_on", "FUTURE_DATE"));
    }
    let run = lock_runs(&mut tx, run_id, &input.payslips).await?;
    require_tracked(&run)?;
    let chosen = input.payslips.iter().map(|t| t.payslip_id);
    let save = Save {
        received_on: Some(received_on),
        ..Save::new(run_id, SalaryPaymentEventKind::Received, chosen)
    };
    let key = input.idempotency_key;
    if !is_repeat(&mut tx, key, &save).await? {
        let action = SalaryPaymentAction::RecordReceipt;
        // In the order of the targets: all of them are there.
        let amounts = pick(&mut tx, caller, run_id, &input.payslips, action).await?;
        let early: Vec<_> = amounts
            .iter()
            .enumerate()
            .filter_map(|(index, amount)| {
                let code = too_early(amount, received_on)?;
                Some(field_error(format!("payslips[{index}]"), code))
            })
            .collect();
        if !early.is_empty() {
            return Err(AppError::validation(early));
        }
        let places: Vec<Uuid> = amounts.iter().filter_map(|a| a.place_id).collect();
        sqlx::query(
            "UPDATE payroll_salary_places SET state = 'RECEIVED', receipt_via = 'SIGNED_SHEET' \
             WHERE tenant_id = $1 AND id = ANY($2)",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(&places)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("record signed sheets"))?;
        log_save(&mut tx, caller, meta, &save, Some(key), &places, &amounts).await?;
        tell_sheet(&mut tx, &amounts, module.today()).await?;
    }
    finish(tx, caller, &run, &save.payslips).await
}

/// Why a sheet signed on `received_on` proves nothing for this payment.
fn too_early(amount: &Amount, received_on: NaiveDate) -> Option<&'static str> {
    let paid_on = amount.payment.as_ref().map(|p| p.fields.paid_on);
    if paid_on.is_some_and(|paid_on| received_on < paid_on) {
        return Some("SHEET_BEFORE_PAYMENT");
    }
    let denied_on = amount.denied_at.map(approvals::saudi_date);
    denied_on
        .is_some_and(|denied_on| received_on < denied_on)
        .then_some("SHEET_BEFORE_DENIAL")
}

/// Needs `payroll.run.manage`. Takes recorded sheets back, with a reason: the payments are again what they were,
/// also "not received" when the employee had said so. All of them or none. 409 RECEIVED_BY_EMPLOYEE for his own
/// word. Audited.
pub async fn undo_sheet(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    run_id: Uuid,
    input: &SalaryPaymentUndoInput,
) -> Result<RunPayments, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    on_run(&mut tx, caller, GroupRight::RecordPayments, run_id).await?;
    check_targets(&input.payslips)?;
    let reason = input.reason.trim();
    if !REASON.contains(&reason.chars().count()) {
        return Err(invalid("reason", "LENGTH"));
    }
    let run = lock_runs(&mut tx, run_id, &input.payslips).await?;
    require_tracked(&run)?;
    let chosen = input.payslips.iter().map(|t| t.payslip_id);
    let save = Save {
        reason: Some(reason.to_owned()),
        ..Save::new(run_id, SalaryPaymentEventKind::ReceiptUndone, chosen)
    };
    let key = input.idempotency_key;
    if !is_repeat(&mut tx, key, &save).await? {
        let action = SalaryPaymentAction::UndoReceipt;
        let amounts = pick(&mut tx, caller, run_id, &input.payslips, action).await?;
        let places: Vec<Uuid> = amounts.iter().filter_map(|a| a.place_id).collect();
        let denied: Vec<Uuid> = amounts
            .iter()
            .filter(|a| a.denied)
            .filter_map(|a| a.place_id)
            .collect();
        sqlx::query(
            "UPDATE payroll_salary_places SET receipt_via = NULL, \
                    state = CASE WHEN id = ANY($3) THEN 'NOT_RECEIVED' ELSE 'HANDED_OVER' END \
             WHERE tenant_id = $1 AND id = ANY($2)",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(&places)
        .bind(&denied)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("undo signed sheets"))?;
        log_save(&mut tx, caller, meta, &save, Some(key), &places, &amounts).await?;
    }
    finish(tx, caller, &run, &save.payslips).await
}

/// The rows of `payslips` with the new sums; the task engine learns whether the month is complete.
pub(crate) async fn finish(
    mut tx: TenantTx,
    caller: &Caller<'_>,
    run: &PayrollRun,
    payslips: &BTreeSet<Uuid>,
) -> Result<RunPayments, AppError> {
    let shown = tell_state(&mut tx, caller, run, payslips).await?;
    tx.commit().await?;
    Ok(shown)
}

/// [`finish`] for a caller that has more to read in the transaction.
pub(crate) async fn tell_state(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    run: &PayrollRun,
    payslips: &BTreeSet<Uuid>,
) -> Result<RunPayments, AppError> {
    let shown = rows_now(tx, caller, run, Some(payslips)).await?;
    // What goes with a later salary does not keep this month open.
    let here = shown.items.iter().filter(|item| item.carried.is_none());
    let open: Vec<Uuid> = here
        .chain(&shown.earlier)
        .filter(|item| {
            matches!(
                item.status,
                SalaryPaymentStatus::Due | SalaryPaymentStatus::NotReceived
            )
        })
        .map(|item| item.employee.employee_id)
        .collect();
    announce(tx, run, &shown.summary, &open).await?;
    Ok(shown)
}

// --- notices ------------------------------------------------------------------------------------

/// A notice about the payment of one payslip: (run, month), (payslip, employee).
pub(crate) fn notice(
    kind: NotificationKind,
    (run_id, month): (Uuid, &str),
    (payslip_id, employee_id): (Uuid, Uuid),
) -> Notice {
    Notice::new(kind, EntityType::Payslip, payslip_id)
        .about(Some(employee_id))
        .with(NotificationParams {
            period: Some(month.to_owned()),
            run_id: Some(run_id),
            ..NotificationParams::default()
        })
}

/// `state` of a notice about a payslip that its employee cannot open now: it sends him to HR, not to the payslip.
pub(crate) const ASK_HR: &str = "ASK_HR";

/// Whose payments [`ask_when_shown`] looks at.
#[derive(Debug, Clone, Copy)]
pub(crate) enum PaidIn {
    Run(Uuid),
    /// Every run of the pay group.
    Group(Uuid),
}

/// Payslips opened to their employees: asks about every payment nobody answered. Who was asked already is not asked again.
pub(crate) async fn ask_when_shown(
    tx: &mut TenantTx,
    paid_in: PaidIn,
    today: NaiveDate,
) -> Result<(), AppError> {
    let (run, group) = match paid_in {
        PaidIn::Run(id) => (Some(id), None),
        PaidIn::Group(id) => (None, Some(id)),
    };
    let places: Vec<Uuid> = sqlx::query_scalar(
        "SELECT s.id FROM payroll_salary_places s \
         JOIN payroll_runs r ON r.tenant_id = s.tenant_id AND r.id = s.run_id \
         WHERE s.tenant_id = $1 AND s.closed_at IS NULL AND s.state = 'HANDED_OVER' \
           AND (r.id = $2 OR r.pay_group_id = $3) ORDER BY r.period_start, s.id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run)
    .bind(group)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read payments to ask about"))?;
    tell_paid(tx, &places, today).await
}

/// SALARY_PAID to the own user of everybody in `places` who sees his payslip on `today`: the month of it was recorded as
/// paid, did it arrive?
pub(crate) async fn tell_paid(
    tx: &mut TenantTx,
    places: &[Uuid],
    today: NaiveDate,
) -> Result<(), AppError> {
    let mut paid: Vec<(Uuid, Uuid, Uuid, Uuid, NaiveDate)> = sqlx::query_as(
        "SELECT s.id, p.id, s.employee_id, r.id, r.period_start FROM payroll_salary_places s \
         JOIN payroll_payslips p ON p.tenant_id = s.tenant_id AND p.run_id = s.run_id AND p.employee_id = s.employee_id \
         JOIN payroll_runs r ON r.tenant_id = s.tenant_id AND r.id = s.run_id \
         WHERE s.tenant_id = $1 AND s.id = ANY($2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(places)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read who was paid"))?;
    let runs: Vec<Uuid> = paid.iter().map(|row| row.3).collect();
    let shown = shown_runs(tx, &runs, today).await?;
    paid.retain(|row| shown.contains(&row.3));
    let employees: Vec<Uuid> = paid.iter().map(|row| row.2).collect();
    let users = people::directory::memberships_of(tx, &employees).await?;
    for (place, payslip, employee, run_id, start) in paid {
        let Some(user) = users.get(&employee) else {
            continue;
        };
        let notice = notice(
            NotificationKind::SalaryPaid,
            (run_id, &month_of(start)),
            (payslip, employee),
        )
        .once_per(place.simple().to_string());
        alerts::notify(tx, &notice, &[*user]).await?;
    }
    Ok(())
}

/// SALARY_SHEET_RECORDED to the own user of everybody in `amounts`: HR says that he signed. If he did not, he says so: on his
/// payslip, or to HR while he cannot open it ([`ASK_HR`]).
async fn tell_sheet(
    tx: &mut TenantTx,
    amounts: &[Amount],
    today: NaiveDate,
) -> Result<(), AppError> {
    let runs: Vec<Uuid> = amounts.iter().map(|a| a.run_id).collect();
    let shown = shown_runs(tx, &runs, today).await?;
    let employees: Vec<Uuid> = amounts.iter().map(|a| a.employee_id).collect();
    let users = people::directory::memberships_of(tx, &employees).await?;
    for amount in amounts {
        let (Some(user), Some(place)) = (users.get(&amount.employee_id), amount.place_id) else {
            continue;
        };
        let mut notice = notice(
            NotificationKind::SalarySheetRecorded,
            (amount.run_id, &amount.month),
            (amount.payslip_id, amount.employee_id),
        )
        // A second sheet for the same payment is told again.
        .once_per(format!("{}-{}", place.simple(), amount.version + 1));
        if !shown.contains(&amount.run_id) {
            notice.params.state = Some(ASK_HR.to_owned());
        }
        alerts::notify(tx, &notice, &[*user]).await?;
    }
    Ok(())
}

/// SALARY_RECORD_UNDONE to those of `amounts` who were told that they were paid.
pub(crate) async fn tell_undone(tx: &mut TenantTx, amounts: &[Amount]) -> Result<(), AppError> {
    let employees: Vec<Uuid> = amounts.iter().map(|a| a.employee_id).collect();
    let users = people::directory::memberships_of(tx, &employees).await?;
    for amount in amounts {
        let (Some(user), Some(place)) = (users.get(&amount.employee_id), amount.place_id) else {
            continue;
        };
        let about = |kind| {
            notice(
                kind,
                (amount.run_id, &amount.month),
                (amount.payslip_id, amount.employee_id),
            )
            .once_per(place.simple().to_string())
        };
        if alerts::notify::was_told(tx, &about(NotificationKind::SalaryPaid), *user).await? {
            alerts::notify(tx, &about(NotificationKind::SalaryRecordUndone), &[*user]).await?;
        }
    }
    Ok(())
}

/// A payment that the employee has not answered, for the one reminder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unanswered {
    pub payslip_id: Uuid,
    pub run_id: Uuid,
    /// `YYYY-MM`.
    pub month: String,
    pub employee_id: Uuid,
    place_id: Uuid,
}

impl Unanswered {
    /// SALARY_RECEIPT_REMINDER, once per payment.
    pub fn reminder(&self) -> Notice {
        notice(
            NotificationKind::SalaryReceiptReminder,
            (self.run_id, &self.month),
            (self.payslip_id, self.employee_id),
        )
        .once_per(self.place_id.simple().to_string())
    }
}

/// The payments recorded from `from` to `to` (Saudi days, inclusive) that nobody answered, of payslips shown to the
/// employees; a payslip shown later counts from that day. For the daily scan; no permission check.
pub async fn unanswered(
    tx: &mut TenantTx,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<Unanswered>, AppError> {
    let rows: Vec<(Uuid, Uuid, NaiveDate, Uuid, Uuid)> = sqlx::query_as(
        "SELECT p.id, r.id, r.period_start, s.employee_id, s.id FROM payroll_salary_places s \
         JOIN payroll_payment_events e ON e.tenant_id = s.tenant_id AND e.place_id = s.id AND e.kind = 'RECORDED' \
         JOIN payroll_payslips p ON p.tenant_id = s.tenant_id AND p.run_id = s.run_id AND p.employee_id = s.employee_id \
         JOIN payroll_runs r ON r.tenant_id = s.tenant_id AND r.id = s.run_id \
         JOIN payroll_pay_groups g ON g.tenant_id = r.tenant_id AND g.id = r.pay_group_id AND g.payslip_sharing \
         WHERE s.tenant_id = $1 AND s.closed_at IS NULL AND s.state = 'HANDED_OVER' AND (r.payslips_shared_from IS NULL \
             OR r.payslips_shared_from <= (now() AT TIME ZONE 'Asia/Riyadh')::date) \
           AND GREATEST((e.at AT TIME ZONE 'Asia/Riyadh')::date, r.payslips_shared_from) BETWEEN $2 AND $3 \
         ORDER BY e.at, s.id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(from)
    .bind(to)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read unanswered payments"))?;
    Ok(rows
        .into_iter()
        .map(
            |(payslip_id, run_id, start, employee_id, place_id)| Unanswered {
                payslip_id,
                run_id,
                month: month_of(start),
                employee_id,
                place_id,
            },
        )
        .collect())
}
