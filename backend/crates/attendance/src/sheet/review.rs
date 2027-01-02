//! The monthly sheet reviewed by the company's approval chain (T-0244 S6).
//!
//! Off by default (`time.sheet_review_by_chain`): confirming is one step of one right, as before. On:
//! confirming also sends a request of the built-in kind [`APPROVAL_TYPE_CODE`] in the same transaction
//! ([`send`], called by [`super::confirm`]). The chain is the company's own (designer, T-0147): ordered
//! steps, conditions, reminders, return for changes. Nobody is a fixed approver; the default chain is only
//! what a company starts from.
//!
//! While the request waits, the version is in force: nobody changes a day the reviewers read. But the sheet
//! is not confirmed for pay ([`super::pay`]): a run calculated from it is a trial and is not sent.
//!
//! The decision arrives as an approvals event ([`apply`], the attendance decision job):
//! - APPROVED: the sheet is confirmed. Its people are told now.
//! - RETURNED, REJECTED, CANCELLED: the sheet is open again, as after a reopening, with the reason code
//!   `REVIEW_RETURNED` / `REVIEW_REJECTED` / `REVIEW_CANCELLED` in its history. HR corrects it and confirms
//!   again, which sends a new request; the old one stays as history and is never sent again.
//! - Only an approval confirms. If a sheet that was not approved may not be opened (the pay run of the month
//!   was sent meanwhile, which is possible only when pay does not read the confirmed sheet), it keeps its
//!   numbers AND its mark `review_pending`: pay never reads it as confirmed, nobody is told that it is, and
//!   no difference against it is settled. HR opens it by hand once the run is back ([`super::reopen`] lets a
//!   sheet go whose request is decided). The audit row says that it was held.
//! - A settled difference cannot be met here: settling is refused while the sheet is in review
//!   ([`super::decide_difference`], under the same lock). If one is found all the same, the sheet is held as
//!   above and an error is logged; it is never confirmed because of it.
//!
//! Idempotent: a sheet that no longer waits for this request is left alone (the row is locked while the job
//! decides).

use std::sync::Arc;

use access::{Caller, DefaultRole};
use approvals::chain::{OnTimeout, StepActor, StepSpec};
use approvals::config::BuiltinType;
use approvals::requests::SubmitInput;
use audit::{Action, RequestMeta};
use chrono::NaiveDate;
use db::TenantTx;
use jobs::{BoxFuture, JobContext, JobFailure, JobHandler};
use kernel::AppError;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use super::confirm::{confirmed_notice, difference_settled, open_again};
use super::{Scope, SheetOf, month_text, reconcile, stored_sheet, unpaid};
use crate::decision::DecisionHandler;
use crate::{AbsenceCalendar, Attendance, MODULE, PayrollLocks, query_failed};

/// The approvals request type of a sheet sent for review.
pub const APPROVAL_TYPE_CODE: &str = "attendance_review";

/// The job applied the decision of the chain to the sheet.
pub const REVIEW_DECIDED: Action = Action::new("time.sheet.review_decide");

/// The built-in approvals type. The default chain is one step for the HR administrators: a company with
/// reviewers of its own replaces it in the designer.
pub fn approval_type() -> BuiltinType {
    BuiltinType {
        code: APPROVAL_TYPE_CODE,
        module: MODULE,
        name_ar: "مراجعة كشف الحضور",
        name_en: "Attendance sheet review",
        default_steps: vec![StepSpec {
            actor: StepActor::Role,
            membership_id: None,
            role_code: Some(DefaultRole::HrAdmin.code().to_owned()),
            manager_level: None,
            sla_days: 0,
            on_timeout: OnTimeout::Escalate,
            if_no_actor: None,
            reassign_to_membership_id: None,
        }],
    }
}

/// Sends the sheet for review, in the transaction that confirms it. Returns the request. The facts are what a
/// condition of the chain may ask about: the month, the legal entity, the pay group of a sheet of its own, and how many people are
/// counted. Of a sheet that is left out as a whole, `left_out` = its days with a punch: the chain reads what pay will not take
/// (q1105-1). No person is named and no minute is sent.
pub(super) async fn send(
    module: &Attendance,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    sheet: Uuid,
    scope: &Scope,
    (employee_count, left_out): (usize, Option<usize>),
) -> Result<Uuid, AppError> {
    approvals::config::ensure_builtin_type(tx, &approval_type()).await?;
    let (_, name_ar, name_en) = tenancy::legal_entities::names(tx)
        .await?
        .into_iter()
        .find(|(id, _, _)| *id == scope.entity)
        .ok_or_else(AppError::internal)?;
    let mut facts = json!({
        "month": month_text(scope.month),
        "legal_entity_name_ar": name_ar,
        "legal_entity_name_en": name_en,
        "employee_count": employee_count,
    });
    if scope.group.is_some() {
        let places = module.payroll_locks.sheet_places(tx, scope.month).await?;
        let group = places.groups.iter().find(|one| one.of() == scope.of());
        if let Some(group) = group {
            facts["pay_group_name_ar"] = json!(group.name_ar);
            facts["pay_group_name_en"] = json!(group.name_en);
        }
    }
    if let Some(days) = left_out {
        facts["left_out"] = json!(true);
        facts["days_with_punches"] = json!(days);
    }
    let request = approvals::requests::submit_in(
        &module.approvals,
        tx,
        caller,
        meta,
        &SubmitInput {
            request_type_code: APPROVAL_TYPE_CODE.to_owned(),
            subject_ref: None,
            entity_ref: Some(sheet),
            facts: Some(facts),
        },
    )
    .await?;
    Ok(request.id)
}

// --- the decision ---------------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct Payload {
    event_type: String,
    event: Event,
}

#[derive(Debug, Deserialize)]
struct Event {
    request_id: Uuid,
    module: Option<String>,
    entity_ref: Option<Uuid>,
}

/// What a decision event did to a sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReviewApplied {
    /// The chain approved: pay reads the sheet as confirmed.
    Confirmed,
    /// The chain returned or rejected it, or the request was cancelled: the sheet is open again.
    Opened,
    /// Not approved, and the sheet could not be opened: it keeps its numbers and its mark. Pay does not read
    /// it as confirmed.
    Held,
    /// Not the review of a sheet, or a sheet that no longer waits for this request.
    Ignored,
}

impl ReviewApplied {
    const fn status(self) -> &'static str {
        match self {
            ReviewApplied::Confirmed => "CONFIRMED",
            ReviewApplied::Opened => "OPEN",
            ReviewApplied::Held => "NOT_APPROVED_HELD",
            ReviewApplied::Ignored => "IN_REVIEW",
        }
    }
}

/// The attendance decision job with the sheet reviews: a decision about a sheet is applied here, every other
/// one goes on to [`DecisionHandler`]. Registered under [`crate::decision::DECISION_JOB`] in `bins/worker`.
#[derive(Clone)]
pub struct ReviewDecisionHandler {
    pub decisions: DecisionHandler,
    /// The pay run of a month, to know whether a sheet may still be opened.
    pub payroll_locks: Arc<dyn PayrollLocks>,
}

impl JobHandler for ReviewDecisionHandler {
    fn run<'a>(&'a self, job: &'a JobContext) -> BoxFuture<'a, Result<(), JobFailure>> {
        Box::pin(async move {
            if apply(
                (
                    self.decisions.calendar.as_ref(),
                    self.payroll_locks.as_ref(),
                ),
                job,
            )
            .await?
                == ReviewApplied::Ignored
            {
                let calendar = self.decisions.calendar.as_ref();
                crate::decision::apply_with((calendar, self.payroll_locks.as_ref()), job).await?;
            }
            Ok(())
        })
    }
}

/// The sheet that waits for `request`: its legal entity, pay group, month, version in force, the number of that version
/// and who sent it.
type Waiting = (Uuid, Option<Uuid>, NaiveDate, Uuid, i32, Uuid);

async fn waiting(
    tx: &mut TenantTx,
    sheet: Uuid,
    request: Uuid,
    lock: bool,
) -> Result<Option<Waiting>, JobFailure> {
    const READ: &str = "SELECT s.legal_entity_id, s.pay_group_id, s.month, v.id, v.version_no, v.confirmed_by_membership_id \
         FROM time_sheets s \
         JOIN time_sheet_versions v ON v.tenant_id = s.tenant_id AND v.id = s.current_version_id \
         WHERE s.tenant_id = $1 AND s.id = $2 AND s.review_pending AND v.review_request_id = $3";
    const LOCKED: &str = "SELECT s.legal_entity_id, s.pay_group_id, s.month, v.id, v.version_no, v.confirmed_by_membership_id \
         FROM time_sheets s \
         JOIN time_sheet_versions v ON v.tenant_id = s.tenant_id AND v.id = s.current_version_id \
         WHERE s.tenant_id = $1 AND s.id = $2 AND s.review_pending AND v.review_request_id = $3 \
         FOR NO KEY UPDATE OF s";
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let found = if lock {
        sqlx::query_as(LOCKED)
            .bind(tenant)
            .bind(sheet)
            .bind(request)
            .fetch_optional(&mut **tx)
            .await
    } else {
        sqlx::query_as(READ)
            .bind(tenant)
            .bind(sheet)
            .bind(request)
            .fetch_optional(&mut **tx)
            .await
    };
    found.map_err(|error| db::DbError::from(error).into())
}

fn retry(what: &'static str) -> impl Fn(AppError) -> JobFailure {
    move |error| {
        tracing::error!(code = ?error.code, "{}", what);
        JobFailure::retry(what)
    }
}

/// Applies one decision event to the sheet it reviews (see the module docs).
pub async fn apply(
    (calendar, locks): (&dyn AbsenceCalendar, &dyn PayrollLocks),
    job: &JobContext,
) -> Result<ReviewApplied, JobFailure> {
    let payload: Payload = job.payload_as()?;
    let reason = match payload.event_type.as_str() {
        "request.approved" => None,
        "request.returned" => Some("REVIEW_RETURNED"),
        "request.rejected" => Some("REVIEW_REJECTED"),
        "request.cancelled" => Some("REVIEW_CANCELLED"),
        _ => return Ok(ReviewApplied::Ignored),
    };
    let (Some(MODULE), Some(sheet)) = (payload.event.module.as_deref(), payload.event.entity_ref)
    else {
        return Ok(ReviewApplied::Ignored);
    };
    let request = payload.event.request_id;
    let mut tx = job.begin().await?;
    // The legal entity's lock comes before the sheet row, as in a confirmation and a reopening.
    let Some((entity, ..)) = waiting(&mut tx, sheet, request, false).await? else {
        return Ok(ReviewApplied::Ignored);
    };
    reconcile::lock_entity(&mut tx, entity, true)
        .await
        .map_err(retry("the sheets of a legal entity were not locked"))?;
    let Some((_, group, month, version, version_no, sent_by)) =
        waiting(&mut tx, sheet, request, true).await?
    else {
        return Ok(ReviewApplied::Ignored);
    };

    let applied = match reason {
        None => ReviewApplied::Confirmed,
        Some(reason) => {
            // Held until the end: the run cannot be sent while the sheet opens.
            let run = locks
                .sheet_run_state(&mut tx, SheetOf { entity, group }, month, true)
                .await
                .map_err(retry("the pay run of a reviewed sheet was not read"))?;
            let settled = difference_settled(&mut tx, version)
                .await
                .map_err(retry("the differences of a reviewed sheet were not read"))?;
            if settled {
                // Settling is refused while a sheet is in review, so this row was written around that rule.
                tracing::error!(
                    sheet_id = %sheet,
                    "a difference of an attendance sheet in review was settled; the sheet stays out of pay"
                );
                ReviewApplied::Held
            } else if run.closed()
                && !locks
                    .paid_without(&mut tx, SheetOf { entity, group }, month)
                    .await
                    .map_err(retry("who was paid without a reviewed sheet was not read"))?
                    .nothing_taken
            {
                ReviewApplied::Held
            } else {
                open_again(&mut tx, sheet, version, sent_by, reason)
                    .await
                    .map_err(retry("a reviewed sheet was not opened"))?;
                ReviewApplied::Opened
            }
        }
    };
    if applied == ReviewApplied::Confirmed {
        sqlx::query(
            "UPDATE time_sheets SET review_pending = false WHERE tenant_id = $1 AND id = $2",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(sheet)
        .execute(&mut *tx)
        .await
        .map_err(|error| JobFailure::from(db::DbError::from(error)))?;
        // Whose run was sent before this approval was paid without the sheet (T-0288 S2d).
        let of = SheetOf { entity, group };
        let stored = stored_sheet(&mut tx, of, month)
            .await
            .map_err(retry("a reviewed sheet was not read"))?;
        if let Some(version) = stored.and_then(|stored| stored.version) {
            unpaid::settle((calendar, locks), &mut tx, (of, month), &version)
                .await
                .map_err(retry(
                    "who was paid without a reviewed sheet was not stored",
                ))?;
        }
        // The people the sheet counts are told that their month is confirmed, as after a confirmation
        // without a chain.
        let members = counted_members(&mut tx, version)
            .await
            .map_err(retry("the people of a reviewed sheet were not read"))?;
        confirmed_notice(&mut tx, sheet, month, version_no, &members)
            .await
            .map_err(retry("the people of a reviewed sheet were not told"))?;
    }
    audit::record_decision(
        &mut tx,
        REVIEW_DECIDED,
        ("time_sheet", sheet),
        ReviewApplied::Ignored.status(),
        applied.status(),
    )
    .await
    .map_err(retry("audit of the sheet review failed"))?;
    tx.commit().await?;
    tracing::info!(sheet_id = %sheet, status = applied.status(), "attendance sheet review decided");
    Ok(applied)
}

/// The members among the people who have a day on `version`.
async fn counted_members(tx: &mut TenantTx, version: Uuid) -> Result<Vec<Uuid>, AppError> {
    let employees: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT employee_id FROM time_sheet_days WHERE tenant_id = $1 AND version_id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(version)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the people of a reviewed sheet"))?;
    let facts = people::directory::employee_facts_of(tx, &employees).await?;
    Ok(facts
        .into_iter()
        .filter_map(|person| person.membership_id)
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_chain_is_valid_and_names_nobody() {
        let builtin = approval_type();
        assert!(approvals::chain::validate_steps(&builtin.default_steps).is_ok());
        assert!(
            builtin
                .default_steps
                .iter()
                .all(|step| step.membership_id.is_none())
        );
        let kind = approvals::kinds::kind(APPROVAL_TYPE_CODE).unwrap();
        assert_eq!(kind.module, MODULE);
        assert!(!kind.money);
        // The pay gate: a person approves it, never the system or the clock (s879-1).
        assert!(kind.needs_person);
        // It hears a returned request: a returned sheet is open again.
        assert!(kind.decision.on_returned);
        assert_eq!(kind.decision.job, crate::decision::DECISION_JOB.as_str());
    }

    #[test]
    fn a_reason_code_fits_the_history_column() {
        // time_sheet_events.reason: 10-300 characters.
        for code in ["REVIEW_RETURNED", "REVIEW_REJECTED", "REVIEW_CANCELLED"] {
            assert!((10..=300).contains(&code.len()), "{code}");
        }
    }
}
