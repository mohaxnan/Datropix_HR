//! Contract end and probation end, decided by a person before the date (card T-0211 slice 1; law
//! check: knowledge/saudi-labor-rules.md §7, R-PR-08..12, R-CT-04..10, defaults D1..D6).
//!
//! HR gets one list of the people on whom a decision is due: the computed end of probation
//! ([`crate::probation`], R-PR-09) and the end of a fixed-term contract, with the days left and the
//! opinion of the manager as HR recorded it. A date that passed without a decision stays on top,
//! marked late, with its legal effect (R-PR-10, R-CT-04..06); the system decides nothing and renews
//! nothing (card "Out").
//!
//! A decision is recorded once, with a reason: probation CONFIRM / EXTEND (only into the next
//! consecutive period the contract named at signing, R-PR-08, D6) / END (only while the probation
//! lasts, R-PR-10); contract RENEW (the next contract: service goes on, the hire date is never
//! touched, no new probation: R-CT-08, R-PR-12) / NOT_RENEW. Every decision writes a line in the
//! employment history; its paper is a file of that line (`employment_event_paper`, T-0208). An END /
//! NOT_RENEW carries the exit case the api opened for it (T-0152), or none (the port).
//!
//! Rights: the list needs `people.employee.read`; the opinion, the decision and the end terms of a
//! contract need `people.employee.write`, never on one's own record. Free texts (opinion note,
//! reason) are never logged and never audited.

use std::collections::HashMap;

use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Days, Months, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, Money, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::common::{Check, conflict, db_text, field_error, query_failed, today, write_failed};
use crate::contracts::{self, Contract, ContractInput, ContractType, EmploymentKind, Renewal};
use crate::employees::{full_name, lock};
use crate::employment_changes::refuse_own_record;
use crate::events::{self, EmploymentEventType, change};
use crate::pay_changes::{join_pay_on, pay_columns};
use crate::probation::{self, MovedDay, PauseDays, ProbationCalendar};
use crate::{Ctx, EMPLOYEE_READ, EMPLOYEE_WRITE};

pub const REVIEW_OPINION: Action = Action::new("people.contract_review.opinion");
pub const REVIEW_DECIDE: Action = Action::new("people.contract_review.decide");
pub const CONTRACT_END_TERMS: Action = Action::new("people.contract.end_terms");
const ENTITY_TYPE: &str = "contract_review";

/// D2: a probation end is listed this many days before it.
pub const PROBATION_WINDOW_DAYS: i64 = 30;
/// D1: a contract end is listed this many days before it.
pub const CONTRACT_WINDOW_DAYS: i64 = 90;
/// R-CT-06: three renewals in a row, or the first term with its renewals reaching four years.
pub const OPEN_ENDED_RENEWALS: i32 = 3;
pub const OPEN_ENDED_MONTHS: u32 = 48;
/// Longest reason or opinion note.
pub const MAX_TEXT: usize = 500;
const SAUDI: &str = "SAU";

/// What is decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ReviewSubject {
    /// The computed end of probation.
    ProbationEnd,
    /// The end of a fixed-term contract.
    ContractEnd,
}

db_text!(ReviewSubject {
    ProbationEnd => "PROBATION_END",
    ContractEnd => "CONTRACT_END",
});

/// A decision (and an opinion): CONFIRM / EXTEND / END for a probation end, RENEW / NOT_RENEW for a
/// contract end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ReviewDecision {
    Confirm,
    Extend,
    End,
    Renew,
    NotRenew,
}

db_text!(ReviewDecision {
    Confirm => "CONFIRM",
    Extend => "EXTEND",
    End => "END",
    Renew => "RENEW",
    NotRenew => "NOT_RENEW",
});

impl ReviewDecision {
    fn fits(self, subject: ReviewSubject) -> bool {
        match subject {
            ReviewSubject::ProbationEnd => matches!(
                self,
                ReviewDecision::Confirm | ReviewDecision::Extend | ReviewDecision::End
            ),
            ReviewSubject::ContractEnd => {
                matches!(self, ReviewDecision::Renew | ReviewDecision::NotRenew)
            }
        }
    }
}

/// What the law makes of a date that passed without a decision (D5). The system records nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LegalEffect {
    /// R-PR-10: the probation is over; ending now follows the normal grounds.
    ProbationOver,
    /// R-CT-04 (Saudi, no renewal clause) or R-CT-06 (the clause's limit reached): open-ended if
    /// work goes on.
    OpenEndedIfWorkGoesOn,
    /// R-CT-06: renewed for the agreed period by the clause if work goes on.
    RenewedByClauseIfWorkGoesOn,
    /// R-CT-05: a non-Saudi contract is never open-ended; renewed for the same period if work goes on.
    RenewedSamePeriodIfWorkGoesOn,
}

/// The manager's opinion, as HR recorded it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ReviewOpinion {
    pub opinion: ReviewDecision,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub note: Option<String>,
    pub recorded_at: Timestamp,
}

/// One decision due.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ContractReviewRow {
    pub employee_id: Uuid,
    pub employee_code: String,
    pub full_name_ar: String,
    pub full_name_en: String,
    pub saudi: bool,
    pub contract_id: Uuid,
    pub contract_type: ContractType,
    pub contract_start_date: CivilDate,
    pub subject: ReviewSubject,
    /// PROBATION_END: the period reached (0 = the first one); CONTRACT_END: 0.
    pub stage: i32,
    /// The last day of probation (moved by `moved_days`) or of the contract.
    pub due_date: CivilDate,
    /// The end before any day moved it (equal to `due_date` for a contract end).
    pub plain_due_date: CivilDate,
    /// The days that moved the end of probation, and why (R-PR-09). Empty for a contract end.
    pub moved_days: Vec<MovedDay>,
    /// `due_date` minus today; negative when late.
    pub days_left: i64,
    /// The date passed without a decision.
    pub late: bool,
    /// Set when late.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub legal_effect: Option<LegalEffect>,
    /// The rule behind `legal_effect` (e.g. `R-CT-04`).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub legal_rule: Option<String>,
    /// R-CT-06: a Saudi contract with a renewal clause that reached three renewals or four years.
    /// Never for a non-Saudi (R-CT-05).
    pub may_become_open_ended: bool,
    /// How many renewals in a row this contract is (0 = the first term).
    pub renewal_no: i32,
    /// The decisions that may be recorded now (D6).
    pub offered: Vec<ReviewDecision>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub opinion: Option<ReviewOpinion>,
}

/// The decisions due, late ones first, then by date.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ContractReviewList {
    /// Today in Saudi Arabia, the day `days_left` counts from.
    pub as_of: CivilDate,
    pub items: Vec<ContractReviewRow>,
}

/// The manager's opinion on a decision due. Replaces an earlier one until the decision.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct ReviewOpinionInput {
    pub employee_id: Uuid,
    pub contract_id: Uuid,
    pub subject: ReviewSubject,
    /// Must fit the subject.
    pub opinion: ReviewDecision,
    /// 1–500 characters.
    pub note: Option<String>,
}

/// The terms of the next contract. Unset values are taken from the contract renewed. There is no
/// probation in a renewal (R-PR-12): a `probation_end_date` is refused.
#[derive(Debug, Clone, Default, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct RenewalInput {
    /// Default FIXED. INDEFINITE only for a Saudi (R-CT-05).
    pub contract_type: Option<ContractType>,
    /// FIXED only, after the new start. Default: the renewal clause's months, else the same length
    /// as the contract renewed.
    pub end_date: Option<CivilDate>,
    #[cfg_attr(feature = "openapi", schema(minimum = 1, maximum = 72))]
    pub weekly_hours: Option<i32>,
    pub basic_salary: Option<Money>,
    pub housing_allowance: Option<Money>,
    pub other_allowances: Option<Money>,
}

/// A decision.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct ContractDecisionInput {
    pub employee_id: Uuid,
    pub contract_id: Uuid,
    pub subject: ReviewSubject,
    /// One of the row's `offered`.
    pub decision: ReviewDecision,
    /// 1–500 characters.
    pub reason: String,
    /// END / NOT_RENEW only; not before today. END: within the probation (default today);
    /// NOT_RENEW: default the contract's end date (today when that passed); while that date has
    /// not passed, not after it (LAST_DAY_AFTER_END).
    pub last_working_day: Option<CivilDate>,
    /// RENEW only (required there).
    pub renewal: Option<RenewalInput>,
}

/// A recorded decision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ContractDecision {
    pub id: Uuid,
    pub employee_id: Uuid,
    pub contract_id: Uuid,
    pub subject: ReviewSubject,
    pub stage: i32,
    pub due_date: CivilDate,
    pub decision: ReviewDecision,
    pub reason: String,
    pub decided_on: CivilDate,
    /// EXTEND: the end of the next period, with the days that move it as of today.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub new_probation_end_date: Option<CivilDate>,
    /// END / NOT_RENEW.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub last_working_day: Option<CivilDate>,
    /// NOT_RENEW: the last working day is before the contract's end date, so the contract ends
    /// early and compensation may be owed (Art. 77). Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub early_end: bool,
    /// RENEW: the contract made.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub next_contract: Option<Contract>,
    /// END / NOT_RENEW: the exit case opened for it.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub exit_case_id: Option<Uuid>,
    /// The line in the employment history; the paper of the decision is a file of it
    /// (`/v1/files`, owner type `employment_event_paper`).
    pub history_event_id: Uuid,
}

/// The terms of a contract that decide what its end allows (R-PR-02, R-PR-08, R-CT-06).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct ContractEndTerms {
    /// The consecutive probation periods in days named at signing: 1–3 periods, the first one
    /// the period `probation_end_date` closes, together at most 180 days. Null = one period.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub probation_periods: Option<Vec<i32>>,
    /// The contract renews itself for this many months (1–120); null = no renewal clause.
    #[cfg_attr(
        feature = "openapi",
        schema(required = true, minimum = 1, maximum = 120)
    )]
    pub renewal_clause_months: Option<i32>,
}

/// Why the api opens an exit case for a decision (T-0152).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndKind {
    /// END during probation: legal reason PROBATION.
    Probation,
    /// NOT_RENEW: legal reason FIXED_TERM_END.
    FixedTermEnd,
}

/// What an END / NOT_RENEW asks of the exit case, checked before it is opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EndPlan {
    pub kind: EndKind,
    pub notice_date: NaiveDate,
    pub last_working_day: NaiveDate,
}

// --- what is due ---------------------------------------------------------------------------------

/// The latest contract of an ACTIVE employee, with what decides its end.
#[derive(Debug, Clone)]
struct Candidate {
    employee_id: Uuid,
    employee_code: String,
    full_name_ar: String,
    full_name_en: String,
    saudi: bool,
    contract_id: Uuid,
    contract_type: ContractType,
    start: NaiveDate,
    end: Option<NaiveDate>,
    probation_end: Option<NaiveDate>,
    periods: Option<Vec<i32>>,
    clause_months: Option<i32>,
    renewal_no: i32,
    first_term_start: Option<NaiveDate>,
    basic_salary: Money,
    housing_allowance: Money,
    other_allowances: Money,
    weekly_hours: i32,
    /// T-0244 S8: the renewal keeps the kind, the days and the award flag.
    employment_kind: EmploymentKind,
    work_days_per_week: Option<i16>,
    eos_applies: bool,
}

/// One stored row of `contract_reviews`.
#[derive(Debug, Clone)]
struct Stored {
    contract_id: Uuid,
    subject: ReviewSubject,
    stage: i32,
    opinion: Option<ReviewOpinion>,
    decision: Option<ReviewDecision>,
}

/// A decision due, before the window is applied.
#[derive(Debug, Clone)]
struct Due {
    subject: ReviewSubject,
    stage: i32,
    plain_due: NaiveDate,
    due: NaiveDate,
    moved: Vec<MovedDay>,
    /// PROBATION_END: the computed end of the next named period, if the contract names one.
    next_period_end: Option<NaiveDate>,
}

impl Candidate {
    fn first_start(&self) -> NaiveDate {
        self.first_term_start.unwrap_or(self.start)
    }

    /// R-CT-06: a Saudi contract with a renewal clause whose renewals reached the limit.
    fn may_become_open_ended(&self) -> bool {
        let Some(end) = self.end else {
            return false;
        };
        if !self.saudi || self.clause_months.is_none() || self.contract_type != ContractType::Fixed
        {
            return false;
        }
        let four_years = self
            .first_start()
            .checked_add_months(Months::new(OPEN_ENDED_MONTHS));
        self.renewal_no >= OPEN_ENDED_RENEWALS
            || four_years.is_some_and(|limit| end.succ_opt().is_some_and(|after| after >= limit))
    }

    fn legal_effect(&self, subject: ReviewSubject) -> (LegalEffect, &'static str) {
        match subject {
            ReviewSubject::ProbationEnd => (LegalEffect::ProbationOver, "R-PR-10"),
            ReviewSubject::ContractEnd if !self.saudi => {
                (LegalEffect::RenewedSamePeriodIfWorkGoesOn, "R-CT-05")
            }
            ReviewSubject::ContractEnd if self.clause_months.is_none() => {
                (LegalEffect::OpenEndedIfWorkGoesOn, "R-CT-04")
            }
            ReviewSubject::ContractEnd if self.may_become_open_ended() => {
                (LegalEffect::OpenEndedIfWorkGoesOn, "R-CT-06")
            }
            ReviewSubject::ContractEnd => (LegalEffect::RenewedByClauseIfWorkGoesOn, "R-CT-06"),
        }
    }

    /// The open probation end (none when decided or when the contract names no probation).
    fn probation_due(&self, extended: i32, decided: bool, pauses: &PauseDays) -> Option<Due> {
        let probation_end = self.probation_end?;
        if decided {
            return None;
        }
        let periods = probation::periods_of(self.start, probation_end, self.periods.as_deref());
        let stage = usize::try_from(extended).ok()?;
        let days = probation::days_through(&periods, stage)?;
        let pause = |date| pauses.pause(self.employee_id, date);
        let end = probation::end_of(self.start, days, pause)?;
        let next_period_end = probation::days_through(&periods, stage + 1)
            .and_then(|days| probation::end_of(self.start, days, pause))
            .map(|next| next.end);
        Some(Due {
            subject: ReviewSubject::ProbationEnd,
            stage: extended,
            plain_due: end.plain_end,
            due: end.end,
            moved: end.moved,
            next_period_end,
        })
    }

    fn contract_due(&self, decided: bool) -> Option<Due> {
        let end = self
            .end
            .filter(|_| self.contract_type == ContractType::Fixed)?;
        (!decided).then_some(Due {
            subject: ReviewSubject::ContractEnd,
            stage: 0,
            plain_due: end,
            due: end,
            moved: Vec::new(),
            next_period_end: None,
        })
    }

    fn offered(&self, due: &Due, today: NaiveDate) -> Vec<ReviewDecision> {
        match due.subject {
            ReviewSubject::ProbationEnd => {
                let mut offered = vec![ReviewDecision::Confirm];
                if today <= due.due {
                    if due.next_period_end.is_some() {
                        offered.push(ReviewDecision::Extend);
                    }
                    offered.push(ReviewDecision::End);
                }
                offered
            }
            ReviewSubject::ContractEnd => vec![ReviewDecision::Renew, ReviewDecision::NotRenew],
        }
    }

    fn row(&self, due: Due, opinion: Option<ReviewOpinion>, today: NaiveDate) -> ContractReviewRow {
        let late = today > due.due;
        let effect = late.then(|| self.legal_effect(due.subject));
        let offered = self.offered(&due, today);
        ContractReviewRow {
            employee_id: self.employee_id,
            employee_code: self.employee_code.clone(),
            full_name_ar: self.full_name_ar.clone(),
            full_name_en: self.full_name_en.clone(),
            saudi: self.saudi,
            contract_id: self.contract_id,
            contract_type: self.contract_type,
            contract_start_date: CivilDate::from_naive(self.start),
            subject: due.subject,
            stage: due.stage,
            due_date: CivilDate::from_naive(due.due),
            plain_due_date: CivilDate::from_naive(due.plain_due),
            moved_days: due.moved,
            days_left: (due.due - today).num_days(),
            late,
            legal_effect: effect.map(|(effect, _)| effect),
            legal_rule: effect.map(|(_, rule)| rule.to_owned()),
            may_become_open_ended: due.subject == ReviewSubject::ContractEnd
                && self.may_become_open_ended(),
            renewal_no: self.renewal_no,
            offered,
            opinion,
        }
    }
}

/// Both subjects of each candidate that are open, with the opinion recorded for them.
fn open_dues(
    candidates: &[Candidate],
    stored: &[Stored],
    pauses: &PauseDays,
) -> Vec<(usize, Due, Option<ReviewOpinion>)> {
    let mut by_contract: HashMap<Uuid, Vec<&Stored>> = HashMap::new();
    for row in stored {
        by_contract.entry(row.contract_id).or_default().push(row);
    }
    let mut dues = Vec::new();
    for (index, candidate) in candidates.iter().enumerate() {
        let rows = by_contract
            .get(&candidate.contract_id)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let find = |subject: ReviewSubject, stage: i32| {
            rows.iter()
                .find(|row| row.subject == subject && row.stage == stage)
        };
        let extended = i32::try_from(
            rows.iter()
                .filter(|row| {
                    row.subject == ReviewSubject::ProbationEnd
                        && row.decision == Some(ReviewDecision::Extend)
                })
                .count(),
        )
        .unwrap_or(i32::MAX);
        let probation_row = find(ReviewSubject::ProbationEnd, extended);
        let probation_decided = probation_row.is_some_and(|row| row.decision.is_some());
        if let Some(due) = candidate.probation_due(extended, probation_decided, pauses) {
            dues.push((
                index,
                due,
                probation_row.and_then(|row| row.opinion.clone()),
            ));
        }
        let contract_row = find(ReviewSubject::ContractEnd, 0);
        let contract_decided = contract_row.is_some_and(|row| row.decision.is_some());
        if let Some(due) = candidate.contract_due(contract_decided) {
            dues.push((index, due, contract_row.and_then(|row| row.opinion.clone())));
        }
    }
    dues
}

/// The window of the list: within `within_days` (default D1 / D2) ahead; a late row of either
/// subject stays listed until somebody decides (D5).
fn in_window(due: &Due, today: NaiveDate, within_days: Option<i64>) -> bool {
    let ahead = within_days.unwrap_or(match due.subject {
        ReviewSubject::ProbationEnd => PROBATION_WINDOW_DAYS,
        ReviewSubject::ContractEnd => CONTRACT_WINDOW_DAYS,
    });
    (due.due - today).num_days() <= ahead
}

/// Late rows on top (the oldest first), then the soonest date, then the code and the subject.
fn sort_rows(rows: &mut [ContractReviewRow]) {
    rows.sort_by(|a, b| {
        b.late
            .cmp(&a.late)
            .then(a.due_date.as_naive().cmp(&b.due_date.as_naive()))
            .then(a.employee_code.cmp(&b.employee_code))
            .then((a.subject as u8).cmp(&(b.subject as u8)))
    });
}

// --- services ------------------------------------------------------------------------------------

/// Needs `people.employee.read`. Every decision due in the window (default 30 days ahead for a
/// probation end, 90 for a contract end; `within_days` 1–365 sets both), late ones on top.
pub async fn list(
    ctx: &Ctx<'_>,
    calendar: &dyn ProbationCalendar,
    within_days: Option<i32>,
) -> Result<ContractReviewList, AppError> {
    if within_days.is_some_and(|days| !(1..=365).contains(&days)) {
        let mut check = Check::default();
        check.fail("within_days", "OUT_OF_RANGE");
        check.finish()?;
    }
    let mut tx = ctx.begin(EMPLOYEE_READ).await?;
    let today = today(&mut tx).await?;
    let candidates = candidates(&mut tx, None).await?;
    let stored = stored_of(&mut tx, &candidates).await?;
    let pauses = pauses_of(&mut tx, calendar, &candidates, today).await?;
    tx.commit().await?;
    let mut items: Vec<ContractReviewRow> = open_dues(&candidates, &stored, &pauses)
        .into_iter()
        .filter(|(_, due, _)| in_window(due, today, within_days.map(i64::from)))
        .map(|(index, due, opinion)| candidates[index].row(due, opinion, today))
        .collect();
    sort_rows(&mut items);
    Ok(ContractReviewList {
        as_of: CivilDate::from_naive(today),
        items,
    })
}

/// Needs `people.employee.write`, not on one's own record. Records (or replaces) the manager's
/// opinion on a decision due. 404 for an unknown employee or contract; 409 NOT_DUE when nothing is
/// open to decide on that contract and subject.
pub async fn record_opinion(
    ctx: &Ctx<'_>,
    calendar: &dyn ProbationCalendar,
    meta: &RequestMeta,
    input: &ReviewOpinionInput,
) -> Result<ContractReviewRow, AppError> {
    let mut check = Check::default();
    if !input.opinion.fits(input.subject) {
        check.fail("opinion", "NOT_FOR_SUBJECT");
    }
    let note = check.opt_text("note", &input.note, MAX_TEXT);
    check.finish()?;
    let mut tx = ctx.begin(EMPLOYEE_WRITE).await?;
    refuse_own_record(&mut tx, ctx.caller, input.employee_id).await?;
    lock(&mut tx, input.employee_id).await?;
    let today = today(&mut tx).await?;
    let (candidate, due, _) = open_due(
        &mut tx,
        calendar,
        input.employee_id,
        input.contract_id,
        input.subject,
        today,
    )
    .await?;
    let (id, at): (Uuid, DateTime<Utc>) = sqlx::query_as(
        "INSERT INTO contract_reviews (tenant_id, employee_id, contract_id, subject, stage, due_date, opinion, \
           opinion_note, opinion_by_membership_id, opinion_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, now()) \
         ON CONFLICT (tenant_id, contract_id, subject, stage) DO UPDATE SET due_date = EXCLUDED.due_date, \
           opinion = EXCLUDED.opinion, opinion_note = EXCLUDED.opinion_note, \
           opinion_by_membership_id = EXCLUDED.opinion_by_membership_id, opinion_at = EXCLUDED.opinion_at \
         RETURNING id, opinion_at",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(input.employee_id)
    .bind(input.contract_id)
    .bind(input.subject.db_value())
    .bind(due.stage)
    .bind(due.due)
    .bind(input.opinion.db_value())
    .bind(&note)
    .bind(ctx.caller.principal.membership_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(write_failed("record opinion", &[]))?;
    audit_review(
        &mut tx,
        ctx,
        meta,
        REVIEW_OPINION,
        id,
        json!({
            "employee_id": input.employee_id,
            "contract_id": input.contract_id,
            "subject": input.subject,
            "stage": due.stage,
            "opinion": input.opinion,
        }),
    )
    .await?;
    tx.commit().await?;
    let opinion = ReviewOpinion {
        opinion: input.opinion,
        note,
        recorded_at: Timestamp::from(at),
    };
    Ok(candidate.row(due, Some(opinion), today))
}

/// The checks of [`decide`] without writing anything, for an END / NOT_RENEW: what the exit case
/// must say. `None` for the other decisions. Needs `people.employee.write`.
pub async fn plan_end(
    ctx: &Ctx<'_>,
    calendar: &dyn ProbationCalendar,
    input: &ContractDecisionInput,
) -> Result<Option<EndPlan>, AppError> {
    let mut tx = ctx.begin(EMPLOYEE_WRITE).await?;
    refuse_own_record(&mut tx, ctx.caller, input.employee_id).await?;
    let today = today(&mut tx).await?;
    let (candidate, due, _) = open_due(
        &mut tx,
        calendar,
        input.employee_id,
        input.contract_id,
        input.subject,
        today,
    )
    .await?;
    let checked = check_decision(&candidate, &due, input, today)?;
    // Read only: nothing to keep.
    tx.rollback().await?;
    Ok(checked.end.map(|(kind, last_working_day)| EndPlan {
        kind,
        notice_date: today,
        last_working_day,
    }))
}

/// Needs `people.employee.write`, not on one's own record. Records the decision once (409
/// ALREADY_DECIDED / NOT_DUE otherwise), writes its line in the employment history and, for a
/// RENEW, the next contract. `exit_case_id` = the case the api opened for an END / NOT_RENEW (None:
/// the decision is recorded without one).
pub async fn decide(
    ctx: &Ctx<'_>,
    calendar: &dyn ProbationCalendar,
    meta: &RequestMeta,
    input: &ContractDecisionInput,
    exit_case_id: Option<Uuid>,
) -> Result<ContractDecision, AppError> {
    let mut tx = ctx.begin(EMPLOYEE_WRITE).await?;
    refuse_own_record(&mut tx, ctx.caller, input.employee_id).await?;
    lock(&mut tx, input.employee_id).await?;
    let today = today(&mut tx).await?;
    let (candidate, due, _) = open_due(
        &mut tx,
        calendar,
        input.employee_id,
        input.contract_id,
        input.subject,
        today,
    )
    .await?;
    let checked = check_decision(&candidate, &due, input, today)?;
    let exit_case_id = exit_case_id.filter(|_| checked.end.is_some());
    let decision = input.decision;
    let mut changes = vec![change(
        "contract_decision",
        None,
        Some(decision.db_value().to_owned()),
    )];
    let mut next_contract = None;
    let new_probation_end = match decision {
        ReviewDecision::Extend => due.next_period_end,
        _ => None,
    };
    if let Some(new_end) = new_probation_end {
        changes.push(change(
            "probation_end_date",
            Some(due.due.to_string()),
            Some(new_end.to_string()),
        ));
        move_probation_end(&mut tx, ctx, meta, input.contract_id, new_end).await?;
    }
    if let Some((_, last_day)) = checked.end {
        changes.push(change("last_working_day", None, Some(last_day.to_string())));
    }
    let history_event_id = match &checked.renewal {
        Some((next, renewal)) => {
            let contract =
                contracts::insert_with(&mut tx, input.employee_id, next, Some(*renewal)).await?;
            contracts::record(
                &mut tx,
                ctx,
                meta,
                contracts::CONTRACT_CREATE,
                contract.id,
                None,
                Some(contracts::snapshot(&contract)),
            )
            .await?;
            let line = contract.history_event_id.ok_or_else(AppError::internal)?;
            next_contract = Some(contract);
            line
        }
        None => {
            let changes: Vec<_> = changes.into_iter().flatten().collect();
            events::append(
                &mut tx,
                input.employee_id,
                EmploymentEventType::ContractChange,
                today,
                &changes,
            )
            .await?
        }
    };
    let last_working_day = checked.end.map(|(_, day)| day);
    let id: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO contract_reviews (tenant_id, employee_id, contract_id, subject, stage, due_date, decision, reason, \
           decided_on, decided_by_membership_id, decided_at, new_probation_end_date, last_working_day, \
           next_contract_id, exit_case_id, history_event_id) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, now(), $11, $12, $13, $14, $15) \
         ON CONFLICT (tenant_id, contract_id, subject, stage) DO UPDATE SET due_date = EXCLUDED.due_date, \
           decision = EXCLUDED.decision, reason = EXCLUDED.reason, decided_on = EXCLUDED.decided_on, \
           decided_by_membership_id = EXCLUDED.decided_by_membership_id, decided_at = EXCLUDED.decided_at, \
           new_probation_end_date = EXCLUDED.new_probation_end_date, last_working_day = EXCLUDED.last_working_day, \
           next_contract_id = EXCLUDED.next_contract_id, exit_case_id = EXCLUDED.exit_case_id, \
           history_event_id = EXCLUDED.history_event_id \
         WHERE contract_reviews.decision IS NULL \
         RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(input.employee_id)
    .bind(input.contract_id)
    .bind(input.subject.db_value())
    .bind(due.stage)
    .bind(due.due)
    .bind(decision.db_value())
    .bind(&checked.reason)
    .bind(today)
    .bind(ctx.caller.principal.membership_id)
    .bind(new_probation_end)
    .bind(last_working_day)
    .bind(next_contract.as_ref().map(|contract| contract.id))
    .bind(exit_case_id)
    .bind(history_event_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(write_failed("record decision", &[]))?;
    let id = id.ok_or_else(|| {
        conflict(
            "decision",
            "ALREADY_DECIDED",
            "This date has been decided already.",
        )
    })?;
    audit_review(
        &mut tx,
        ctx,
        meta,
        REVIEW_DECIDE,
        id,
        json!({
            "employee_id": input.employee_id,
            "contract_id": input.contract_id,
            "subject": input.subject,
            "stage": due.stage,
            "due_date": due.due,
            "decision": decision,
            "new_probation_end_date": new_probation_end,
            "last_working_day": last_working_day,
            "next_contract_id": next_contract.as_ref().map(|contract| contract.id),
            "exit_case_id": exit_case_id,
        }),
    )
    .await?;
    tx.commit().await?;
    Ok(ContractDecision {
        id,
        employee_id: input.employee_id,
        contract_id: input.contract_id,
        subject: input.subject,
        stage: due.stage,
        due_date: CivilDate::from_naive(due.due),
        decision,
        reason: checked.reason,
        decided_on: CivilDate::from_naive(today),
        new_probation_end_date: new_probation_end.map(CivilDate::from_naive),
        last_working_day: last_working_day.map(CivilDate::from_naive),
        early_end: decision == ReviewDecision::NotRenew
            && last_working_day.is_some_and(|day| day < due.due),
        next_contract,
        exit_case_id,
        history_event_id,
    })
}

/// Needs `people.employee.read`. The end terms of a contract. 404 for an unknown one.
pub async fn end_terms(
    ctx: &Ctx<'_>,
    employee_id: Uuid,
    contract_id: Uuid,
) -> Result<ContractEndTerms, AppError> {
    let mut tx = ctx.begin(EMPLOYEE_READ).await?;
    let terms = load_terms(&mut tx, employee_id, contract_id, false)
        .await?
        .map(|(terms, _, _, _)| terms)
        .ok_or_else(AppError::not_found)?;
    tx.commit().await?;
    Ok(terms)
}

/// The exit cases opened for a recorded END / NOT_RENEW on `employees`. Such a decision is final and the api always opens the
/// case with it, so without a case here nobody is known to leave. For the modules above; the caller checked the rights.
pub async fn exit_cases_of_ends(
    tx: &mut TenantTx,
    employees: &[Uuid],
) -> Result<Vec<Uuid>, AppError> {
    sqlx::query_scalar(
        "SELECT exit_case_id FROM contract_reviews WHERE tenant_id = $1 AND employee_id = ANY($2) \
           AND decision IN ('END', 'NOT_RENEW') AND exit_case_id IS NOT NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the exit cases of decided contract ends"))
}

/// Needs `people.employee.write`, not on one's own record. Sets the end terms of a contract: the
/// probation periods it names (only while no probation decision was recorded on it, 409 DECIDED)
/// and its renewal clause. Audited when something changes.
pub async fn set_end_terms(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
    contract_id: Uuid,
    input: &ContractEndTerms,
) -> Result<ContractEndTerms, AppError> {
    let mut tx = ctx.begin(EMPLOYEE_WRITE).await?;
    refuse_own_record(&mut tx, ctx.caller, employee_id).await?;
    let (before, start, probation_end, decided) =
        load_terms(&mut tx, employee_id, contract_id, true)
            .await?
            .ok_or_else(AppError::not_found)?;
    let periods_change = before.probation_periods != input.probation_periods;
    // After a probation decision the periods are fixed, and `probation_end_date` may already be the
    // end of a later period (EXTEND): refuse first, before checking them against it.
    if periods_change && decided {
        return Err(conflict(
            "probation_periods",
            "DECIDED",
            "A probation decision is recorded on this contract.",
        ));
    }
    let mut check = Check::default();
    if let Some(periods) = input.probation_periods.as_ref().filter(|_| periods_change) {
        match probation_end {
            None => check.fail("probation_periods", "NO_PROBATION"),
            Some(probation_end) => {
                let first = (probation_end - start).num_days() + 1;
                for problem in probation::period_problems(periods, first) {
                    check.fail("probation_periods", problem);
                }
            }
        }
    }
    if input
        .renewal_clause_months
        .is_some_and(|months| !(1..=120).contains(&months))
    {
        check.fail("renewal_clause_months", "OUT_OF_RANGE");
    }
    check.finish()?;
    if before == *input {
        tx.commit().await?;
        return Ok(before);
    }
    sqlx::query(
        "UPDATE contracts SET probation_periods = $3, renewal_clause_months = $4 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(contract_id)
    .bind(&input.probation_periods)
    .bind(input.renewal_clause_months)
    .execute(&mut *tx)
    .await
    .map_err(write_failed("store contract end terms", &[]))?;
    contracts::record(
        &mut tx,
        ctx,
        meta,
        CONTRACT_END_TERMS,
        contract_id,
        Some(json!(before)),
        Some(json!(input)),
    )
    .await?;
    tx.commit().await?;
    Ok(input.clone())
}

/// EXTEND (R1 of the review): the contract's own `probation_end_date` becomes the end of the next
/// period, so every other reader (employee list, alerts, groups, summaries) sees the probation go
/// on. A direct UPDATE: `contracts::update` would forget the named periods. Audited before / after.
async fn move_probation_end(
    tx: &mut TenantTx,
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    contract_id: Uuid,
    new_end: NaiveDate,
) -> Result<(), AppError> {
    let before: Option<NaiveDate> = sqlx::query_scalar(
        "SELECT probation_end_date FROM contracts WHERE tenant_id = $1 AND id = $2 FOR UPDATE",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(contract_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("read probation end"))?;
    sqlx::query("UPDATE contracts SET probation_end_date = $3 WHERE tenant_id = $1 AND id = $2")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(contract_id)
        .bind(new_end)
        .execute(&mut **tx)
        .await
        .map_err(write_failed("move probation end", &[]))?;
    contracts::record(
        tx,
        ctx,
        meta,
        contracts::CONTRACT_UPDATE,
        contract_id,
        Some(json!({ "probation_end_date": before })),
        Some(json!({ "probation_end_date": new_end })),
    )
    .await
}

// --- checks --------------------------------------------------------------------------------------

struct Checked {
    reason: String,
    /// END / NOT_RENEW: why the exit case is opened and the last working day.
    end: Option<(EndKind, NaiveDate)>,
    /// RENEW: the next contract and what it continues.
    renewal: Option<(ContractInput, Renewal)>,
}

fn check_decision(
    candidate: &Candidate,
    due: &Due,
    input: &ContractDecisionInput,
    today: NaiveDate,
) -> Result<Checked, AppError> {
    let mut check = Check::default();
    let reason = check.text("reason", &input.reason, MAX_TEXT);
    let decision = input.decision;
    if !decision.fits(input.subject) {
        return Err(AppError::validation(vec![field_error(
            "decision",
            "NOT_FOR_SUBJECT",
        )]));
    }
    if !candidate.offered(due, today).contains(&decision) {
        // R-PR-10: after the end, the probation is over; R-PR-08: no further period is named.
        let code = if today > due.due {
            "PROBATION_OVER"
        } else {
            "NO_NEXT_PERIOD"
        };
        check.fail("decision", code);
    }
    let ends = matches!(decision, ReviewDecision::End | ReviewDecision::NotRenew);
    if !ends && input.last_working_day.is_some() {
        check.fail("last_working_day", "NOT_ALLOWED");
    }
    let end = ends.then(|| {
        let default = match decision {
            ReviewDecision::End => today,
            _ => due.due.max(today),
        };
        let day = input.last_working_day.map_or(default, |day| day.as_naive());
        if day < today {
            check.fail("last_working_day", "BEFORE_TODAY");
        } else if decision == ReviewDecision::End && day > due.due && today <= due.due {
            check.fail("last_working_day", "PROBATION_OVER");
        } else if decision == ReviewDecision::NotRenew && day > due.due && today <= due.due {
            // Work going on after the end renews the contract or makes it open-ended
            // (R-CT-04, R-CT-06); once the end has passed, the late rules apply.
            check.fail("last_working_day", "LAST_DAY_AFTER_END");
        }
        let kind = if decision == ReviewDecision::End {
            EndKind::Probation
        } else {
            EndKind::FixedTermEnd
        };
        (kind, day)
    });
    let renewal = match (decision, &input.renewal) {
        (ReviewDecision::Renew, None) => {
            check.fail("renewal", "REQUIRED");
            None
        }
        (ReviewDecision::Renew, Some(terms)) => next_contract(candidate, terms, &mut check),
        (_, Some(_)) => {
            check.fail("renewal", "NOT_ALLOWED");
            None
        }
        _ => None,
    };
    check.finish()?;
    Ok(Checked {
        reason,
        end,
        renewal,
    })
}

/// The next contract of a RENEW (R-CT-05, R-CT-08, R-PR-12): it starts the day after the end, has
/// no probation and keeps the renewal clause.
fn next_contract(
    candidate: &Candidate,
    terms: &RenewalInput,
    check: &mut Check,
) -> Option<(ContractInput, Renewal)> {
    let old_end = candidate.end?;
    let start = old_end.succ_opt()?;
    let contract_type = terms.contract_type.unwrap_or(ContractType::Fixed);
    if contract_type == ContractType::Indefinite && !candidate.saudi {
        check.fail("renewal.contract_type", "NON_SAUDI_FIXED_ONLY");
        return None;
    }
    let end_date = match contract_type {
        ContractType::Indefinite => {
            if terms.end_date.is_some() {
                check.fail("renewal.end_date", "NOT_ALLOWED");
            }
            None
        }
        ContractType::Fixed => Some(match terms.end_date {
            Some(end) => end.as_naive(),
            None => default_end(candidate, start)?,
        }),
    };
    if end_date.is_some_and(|end| end < start) {
        check.fail("renewal.end_date", "BEFORE_START_DATE");
    }
    let input = ContractInput {
        contract_type,
        start_date: CivilDate::from_naive(start),
        end_date: end_date.map(CivilDate::from_naive),
        probation_end_date: None,
        weekly_hours: terms.weekly_hours.unwrap_or(candidate.weekly_hours),
        basic_salary: terms.basic_salary.unwrap_or(candidate.basic_salary),
        housing_allowance: terms
            .housing_allowance
            .unwrap_or(candidate.housing_allowance),
        other_allowances: terms.other_allowances.unwrap_or(candidate.other_allowances),
        employment_kind: Some(candidate.employment_kind),
        work_days_per_week: Some(candidate.work_days_per_week),
        eos_applies: Some(candidate.eos_applies),
    };
    if let Err(error) = contracts::validate(&input) {
        for detail in error.details {
            check.fail(&format!("renewal.{}", detail.field), &detail.code);
        }
        return None;
    }
    Some((
        input,
        Renewal {
            from: candidate.contract_id,
            renewal_no: candidate.renewal_no.saturating_add(1),
            first_term_start: candidate.first_start(),
            clause_months: candidate.clause_months,
        },
    ))
}

/// The clause's months, else the same length as the contract renewed (R-CT-05, our reading: Q28).
fn default_end(candidate: &Candidate, start: NaiveDate) -> Option<NaiveDate> {
    match candidate.clause_months {
        Some(months) => start
            .checked_add_months(Months::new(u32::try_from(months).ok()?))?
            .pred_opt(),
        None => {
            let days = (candidate.end? - candidate.start).num_days();
            start.checked_add_days(Days::new(u64::try_from(days).ok()?))
        }
    }
}

// --- reads ---------------------------------------------------------------------------------------

/// The open due of one contract and subject. 404 for an employee or contract that is not one of the
/// company's (or not the employee's latest); 409 NOT_DUE when nothing is open there.
async fn open_due(
    tx: &mut TenantTx,
    calendar: &dyn ProbationCalendar,
    employee_id: Uuid,
    contract_id: Uuid,
    subject: ReviewSubject,
    today: NaiveDate,
) -> Result<(Candidate, Due, Option<ReviewOpinion>), AppError> {
    let candidates = candidates(tx, Some(employee_id)).await?;
    let known: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM contracts WHERE tenant_id = $1 AND employee_id = $2 AND id = $3)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(contract_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("find contract"))?;
    if !known {
        return Err(AppError::not_found());
    }
    let candidates: Vec<Candidate> = candidates
        .into_iter()
        .filter(|candidate| candidate.contract_id == contract_id)
        .collect();
    let stored = stored_of(tx, &candidates).await?;
    let pauses = pauses_of(tx, calendar, &candidates, today).await?;
    let found = open_dues(&candidates, &stored, &pauses)
        .into_iter()
        .find(|(_, due, _)| due.subject == subject);
    let Some((index, due, opinion)) = found else {
        return Err(conflict(
            "subject",
            "NOT_DUE",
            "Nothing is open to decide on this contract.",
        ));
    };
    Ok((candidates[index].clone(), due, opinion))
}

async fn candidates(tx: &mut TenantTx, employee: Option<Uuid>) -> Result<Vec<Candidate>, AppError> {
    let rows = sqlx::query(concat!(
        "SELECT e.id AS employee_id, e.employee_code, e.first_name_ar, e.second_name_ar, e.third_name_ar, \
                e.family_name_ar, e.first_name_en, e.second_name_en, e.third_name_en, e.family_name_en, \
                e.nationality, c.id AS contract_id, c.contract_type, c.start_date, c.end_date, c.probation_end_date, \
                c.probation_periods, c.renewal_clause_months, c.renewal_no, c.first_term_start_date, \
                c.weekly_hours, c.employment_kind, c.work_days_per_week, c.eos_applies, ",
        pay_columns!("c", "pay"),
        " \
         FROM employees e \
         JOIN LATERAL ( \
             SELECT * FROM contracts WHERE tenant_id = e.tenant_id AND employee_id = e.id \
             ORDER BY start_date DESC, created_at DESC, id DESC LIMIT 1) c ON true ",
        // The pay a renewal goes on with: the one of the last day (T-0278), also when it starts after today.
        join_pay_on!("e.tenant_id", "c.id", "COALESCE(c.end_date, 'infinity'::date)", "pay"),
        " WHERE e.tenant_id = $1 AND e.status = 'ACTIVE' AND ($2::uuid IS NULL OR e.id = $2) \
           AND (c.probation_end_date IS NOT NULL OR c.end_date IS NOT NULL) \
         ORDER BY e.employee_code, e.id"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list contract ends"))?;
    rows.iter()
        .map(to_candidate)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("read contract end"))
}

fn to_candidate(row: &sqlx::postgres::PgRow) -> Result<Candidate, sqlx::Error> {
    let text = |column: &str| -> Result<Option<String>, sqlx::Error> { row.try_get(column) };
    let nationality: String = row.try_get("nationality")?;
    let contract_type: String = row.try_get("contract_type")?;
    Ok(Candidate {
        employee_id: row.try_get("employee_id")?,
        employee_code: row.try_get("employee_code")?,
        full_name_ar: full_name([
            text("first_name_ar")?.as_deref(),
            text("second_name_ar")?.as_deref(),
            text("third_name_ar")?.as_deref(),
            text("family_name_ar")?.as_deref(),
        ]),
        full_name_en: full_name([
            text("first_name_en")?.as_deref(),
            text("second_name_en")?.as_deref(),
            text("third_name_en")?.as_deref(),
            text("family_name_en")?.as_deref(),
        ]),
        saudi: nationality == SAUDI,
        contract_id: row.try_get("contract_id")?,
        contract_type: ContractType::from_db(&contract_type),
        start: row.try_get("start_date")?,
        end: row.try_get("end_date")?,
        probation_end: row.try_get("probation_end_date")?,
        periods: row.try_get("probation_periods")?,
        clause_months: row.try_get("renewal_clause_months")?,
        renewal_no: row.try_get("renewal_no")?,
        first_term_start: row.try_get("first_term_start_date")?,
        basic_salary: Money::from_halalas(row.try_get("basic_salary")?),
        housing_allowance: Money::from_halalas(row.try_get("housing_allowance")?),
        other_allowances: Money::from_halalas(row.try_get("other_allowances")?),
        employment_kind: EmploymentKind::from_db(&row.try_get::<String, _>("employment_kind")?),
        work_days_per_week: row.try_get("work_days_per_week")?,
        eos_applies: row.try_get("eos_applies")?,
        weekly_hours: row.try_get("weekly_hours")?,
    })
}

async fn stored_of(tx: &mut TenantTx, candidates: &[Candidate]) -> Result<Vec<Stored>, AppError> {
    let ids: Vec<Uuid> = candidates.iter().map(|c| c.contract_id).collect();
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let rows = sqlx::query(
        "SELECT contract_id, subject, stage, opinion, opinion_note, opinion_at, decision FROM contract_reviews \
         WHERE tenant_id = $1 AND contract_id = ANY($2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read contract reviews"))?;
    let decode = |row: &sqlx::postgres::PgRow| -> Result<Stored, sqlx::Error> {
        let subject: String = row.try_get("subject")?;
        let opinion: Option<String> = row.try_get("opinion")?;
        let at: Option<DateTime<Utc>> = row.try_get("opinion_at")?;
        let decision: Option<String> = row.try_get("decision")?;
        Ok(Stored {
            contract_id: row.try_get("contract_id")?,
            subject: ReviewSubject::from_db(&subject)?,
            stage: row.try_get("stage")?,
            opinion: match (opinion, at) {
                (Some(opinion), Some(at)) => Some(ReviewOpinion {
                    opinion: ReviewDecision::from_db(&opinion)?,
                    note: row.try_get("opinion_note")?,
                    recorded_at: Timestamp::from(at),
                }),
                _ => None,
            },
            decision: decision
                .as_deref()
                .map(ReviewDecision::from_db)
                .transpose()?,
        })
    };
    rows.iter()
        .map(decode)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode contract review"))
}

/// The pause days of every candidate with a probation, from the earliest start on (a probation of
/// at most 180 counted days, with room for the days that move it).
async fn pauses_of(
    tx: &mut TenantTx,
    calendar: &dyn ProbationCalendar,
    candidates: &[Candidate],
    today: NaiveDate,
) -> Result<PauseDays, AppError> {
    let with_probation: Vec<&Candidate> = candidates
        .iter()
        .filter(|c| c.probation_end.is_some())
        .collect();
    let Some(from) = with_probation.iter().map(|c| c.start).min() else {
        return Ok(PauseDays::default());
    };
    let to = today
        .checked_add_days(Days::new(2 * 366))
        .unwrap_or(NaiveDate::MAX);
    let employees: Vec<Uuid> = with_probation.iter().map(|c| c.employee_id).collect();
    calendar.pause_days(tx, &employees, from, to).await
}

/// The end terms of a contract, its start and probation end, and whether a probation decision is
/// recorded on it.
type StoredTerms = (ContractEndTerms, NaiveDate, Option<NaiveDate>, bool);

const TERMS_FOR_UPDATE: &str = "SELECT c.probation_periods, c.renewal_clause_months, c.start_date, c.probation_end_date, \
        EXISTS (SELECT 1 FROM contract_reviews r WHERE r.tenant_id = c.tenant_id AND r.contract_id = c.id \
                AND r.subject = 'PROBATION_END' AND r.decision IS NOT NULL) AS decided \
     FROM contracts c WHERE c.tenant_id = $1 AND c.employee_id = $2 AND c.id = $3 FOR UPDATE";
const TERMS: &str = "SELECT c.probation_periods, c.renewal_clause_months, c.start_date, c.probation_end_date, \
        false AS decided \
     FROM contracts c WHERE c.tenant_id = $1 AND c.employee_id = $2 AND c.id = $3";

async fn load_terms(
    tx: &mut TenantTx,
    employee_id: Uuid,
    contract_id: Uuid,
    for_update: bool,
) -> Result<Option<StoredTerms>, AppError> {
    let query = if for_update {
        sqlx::query(TERMS_FOR_UPDATE)
    } else {
        sqlx::query(TERMS)
    };
    let row = query
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(employee_id)
        .bind(contract_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(query_failed("read contract end terms"))?;
    let Some(row) = row else {
        return Ok(None);
    };
    let decode = || -> Result<StoredTerms, sqlx::Error> {
        Ok((
            ContractEndTerms {
                probation_periods: row.try_get("probation_periods")?,
                renewal_clause_months: row.try_get("renewal_clause_months")?,
            },
            row.try_get("start_date")?,
            row.try_get("probation_end_date")?,
            row.try_get("decided")?,
        ))
    };
    decode()
        .map(Some)
        .map_err(query_failed("decode contract end terms"))
}

async fn audit_review(
    tx: &mut TenantTx,
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    action: Action,
    id: Uuid,
    after: serde_json::Value,
) -> Result<(), AppError> {
    audit::record(
        tx,
        &Actor::from_principal(&ctx.caller.principal),
        meta,
        AuditEvent {
            action,
            entity_type: ENTITY_TYPE,
            entity_id: Some(id),
            before: None,
            after: Some(after),
        },
    )
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    fn fixed(saudi: bool, start: NaiveDate, end: NaiveDate) -> Candidate {
        Candidate {
            employee_id: Uuid::nil(),
            employee_code: "E1".to_owned(),
            full_name_ar: String::new(),
            full_name_en: String::new(),
            saudi,
            contract_id: Uuid::nil(),
            contract_type: ContractType::Fixed,
            start,
            end: Some(end),
            probation_end: None,
            periods: None,
            clause_months: None,
            renewal_no: 0,
            first_term_start: None,
            basic_salary: Money::from_halalas(600_000),
            housing_allowance: Money::from_halalas(0),
            other_allowances: Money::from_halalas(0),
            weekly_hours: 48,
            employment_kind: EmploymentKind::FullTime,
            work_days_per_week: None,
            eos_applies: true,
        }
    }

    fn probation(start: NaiveDate, end: NaiveDate, periods: Option<Vec<i32>>) -> Candidate {
        Candidate {
            contract_type: ContractType::Indefinite,
            end: None,
            probation_end: Some(end),
            periods,
            ..fixed(true, start, start)
        }
    }

    /// TC-CT-04: Saudi, one year, no renewal clause, no decision, one day after the end: the late
    /// row shows "open-ended if work goes on" (R-CT-04); nothing is recorded.
    #[test]
    fn tc_ct_04_saudi_without_clause_is_open_ended_if_work_goes_on() {
        let c = fixed(true, day(2026, 1, 1), day(2026, 12, 31));
        let due = c.contract_due(false).unwrap();
        let row = c.row(due, None, day(2027, 1, 1));
        assert!(row.late);
        assert_eq!(row.days_left, -1);
        assert_eq!(row.legal_effect, Some(LegalEffect::OpenEndedIfWorkGoesOn));
        assert_eq!(row.legal_rule.as_deref(), Some("R-CT-04"));
        assert_eq!(
            row.offered,
            [ReviewDecision::Renew, ReviewDecision::NotRenew]
        );
    }

    /// TC-CT-02: Saudi, 2 years, a clause renews it for 2 years, renewed once (years 3-4): marked
    /// "may become open-ended"; if work goes on after year 4: open-ended (R-CT-06).
    #[test]
    fn tc_ct_02_saudi_clause_reaching_four_years_is_marked() {
        let first = fixed(true, day(2022, 1, 1), day(2023, 12, 31));
        let first = Candidate {
            clause_months: Some(24),
            ..first
        };
        assert!(!first.may_become_open_ended());
        let late_first = first.row(first.contract_due(false).unwrap(), None, day(2024, 1, 2));
        assert_eq!(
            late_first.legal_effect,
            Some(LegalEffect::RenewedByClauseIfWorkGoesOn)
        );
        let renewed = Candidate {
            start: day(2024, 1, 1),
            end: Some(day(2025, 12, 31)),
            renewal_no: 1,
            first_term_start: Some(day(2022, 1, 1)),
            ..first
        };
        assert!(renewed.may_become_open_ended());
        let row = renewed.row(renewed.contract_due(false).unwrap(), None, day(2025, 11, 1));
        assert!(row.may_become_open_ended && !row.late && row.legal_effect.is_none());
        let late = renewed.row(renewed.contract_due(false).unwrap(), None, day(2026, 1, 1));
        assert_eq!(late.legal_effect, Some(LegalEffect::OpenEndedIfWorkGoesOn));
        assert_eq!(late.legal_rule.as_deref(), Some("R-CT-06"));
    }

    /// TC-CT-03: non-Saudi, 2 years, renewed 4 times: still fixed-term, never marked (R-CT-05).
    #[test]
    fn tc_ct_03_non_saudi_is_never_open_ended() {
        let c = Candidate {
            clause_months: Some(24),
            renewal_no: 4,
            first_term_start: Some(day(2016, 1, 1)),
            ..fixed(false, day(2024, 1, 1), day(2025, 12, 31))
        };
        assert!(!c.may_become_open_ended());
        let late = c.row(c.contract_due(false).unwrap(), None, day(2026, 3, 1));
        assert!(!late.may_become_open_ended);
        assert_eq!(
            late.legal_effect,
            Some(LegalEffect::RenewedSamePeriodIfWorkGoesOn)
        );
        // A renewal into an open-ended contract is refused for him.
        let mut check = Check::default();
        let terms = RenewalInput {
            contract_type: Some(ContractType::Indefinite),
            ..RenewalInput::default()
        };
        assert!(next_contract(&c, &terms, &mut check).is_none());
        assert!(check.finish().is_err());
    }

    /// u822-21: a full-time contract renews with the award; a row saved without it (before 0106) is refused on
    /// `renewal.eos_applies`, never the table CHECK.
    #[test]
    fn a_full_time_contract_renews_with_the_award() {
        let c = Candidate {
            eos_applies: false,
            ..fixed(true, day(2025, 1, 1), day(2025, 12, 31))
        };
        assert_eq!(c.employment_kind, EmploymentKind::FullTime);
        let mut check = Check::default();
        assert!(next_contract(&c, &RenewalInput::default(), &mut check).is_none());
        let error = check.finish().unwrap_err();
        assert_eq!(error.details[0].field, "renewal.eos_applies");
        assert_eq!(error.details[0].code, contracts::EOS_REQUIRED_FULL_TIME);
        let mut check = Check::default();
        let c = Candidate {
            eos_applies: true,
            ..c
        };
        let (next, _) = next_contract(&c, &RenewalInput::default(), &mut check).unwrap();
        assert_eq!(next.eos_applies, Some(true));
        assert!(check.finish().is_ok());
    }

    /// d788-4: a part-time contract renews only into a fixed term (Implementing Regulation Art. 27): 400 on
    /// `renewal.contract_type`, never the table CHECK.
    #[test]
    fn a_part_time_contract_renews_only_fixed_term() {
        let c = Candidate {
            employment_kind: EmploymentKind::PartTime,
            eos_applies: false,
            work_days_per_week: Some(5),
            weekly_hours: 10,
            ..fixed(true, day(2025, 1, 1), day(2025, 12, 31))
        };
        let mut check = Check::default();
        let open_ended = RenewalInput {
            contract_type: Some(ContractType::Indefinite),
            ..RenewalInput::default()
        };
        assert!(next_contract(&c, &open_ended, &mut check).is_none());
        let error = check.finish().unwrap_err();
        assert_eq!(error.details[0].field, "renewal.contract_type");
        assert_eq!(error.details[0].code, "PART_TIME_FIXED_ONLY");
        // A fixed renewal keeps the kind, the work days and the award flag.
        let mut check = Check::default();
        let (next, _) = next_contract(&c, &RenewalInput::default(), &mut check).unwrap();
        assert_eq!(next.employment_kind, Some(EmploymentKind::PartTime));
        assert_eq!(next.work_days_per_week, Some(Some(5)));
        assert_eq!(next.eos_applies, Some(false));
        assert!(check.finish().is_ok());
    }

    /// TC-PR-05 / TC-PR-06 / D6: EXTEND is offered only into a named next period; END only while
    /// the probation lasts; after it, the row is late with R-PR-10.
    #[test]
    fn extend_only_into_a_named_period_and_end_only_during_probation() {
        let pauses = PauseDays::default();
        let one = probation(day(2026, 3, 1), day(2026, 5, 29), None);
        let due = one.probation_due(0, false, &pauses).unwrap();
        assert_eq!(due.due, day(2026, 5, 29));
        assert_eq!(
            one.offered(&due, day(2026, 5, 1)),
            [ReviewDecision::Confirm, ReviewDecision::End]
        );
        let two = probation(day(2026, 3, 1), day(2026, 5, 29), Some(vec![90, 60]));
        let due = two.probation_due(0, false, &pauses).unwrap();
        assert_eq!(due.next_period_end, Some(day(2026, 7, 28)));
        assert_eq!(
            two.offered(&due, day(2026, 5, 1)),
            [
                ReviewDecision::Confirm,
                ReviewDecision::Extend,
                ReviewDecision::End
            ]
        );
        // After one EXTEND the second period is due, with nothing further to extend into.
        let second = two.probation_due(1, false, &pauses).unwrap();
        assert_eq!((second.stage, second.due), (1, day(2026, 7, 28)));
        assert_eq!(second.next_period_end, None);
        // Late: only CONFIRM, and the effect R-PR-10.
        let row = two.row(due, None, day(2026, 6, 1));
        assert_eq!(row.offered, [ReviewDecision::Confirm]);
        assert_eq!(row.legal_effect, Some(LegalEffect::ProbationOver));
        assert!(two.probation_due(0, true, &pauses).is_none(), "decided");
    }

    /// TC-PR-07 / R-PR-12: a renewal has no probation; the next contract starts the day after the
    /// end, keeps the pay and continues the row of renewals from the first term.
    #[test]
    fn tc_pr_07_a_renewal_has_no_probation_and_continues_the_service() {
        let c = Candidate {
            renewal_no: 1,
            first_term_start: Some(day(2024, 1, 1)),
            ..fixed(true, day(2025, 1, 1), day(2025, 12, 31))
        };
        let mut check = Check::default();
        let (next, renewal) = next_contract(&c, &RenewalInput::default(), &mut check).unwrap();
        assert!(check.finish().is_ok());
        assert_eq!(next.start_date.as_naive(), day(2026, 1, 1));
        assert_eq!(next.end_date.map(|d| d.as_naive()), Some(day(2026, 12, 31)));
        assert_eq!(next.probation_end_date, None);
        assert_eq!(next.basic_salary, c.basic_salary);
        assert_eq!(renewal.renewal_no, 2);
        assert_eq!(renewal.first_term_start, day(2024, 1, 1));
        // The input has no probation field at all: one is refused when sent.
        let sent = serde_json::json!({ "probation_end_date": "2026-03-01" });
        assert!(serde_json::from_value::<RenewalInput>(sent).is_err());
    }

    /// Late rows on top (oldest first), then the soonest date.
    #[test]
    fn late_rows_come_first() {
        let today = day(2026, 6, 1);
        let mk = |code: &str, end: NaiveDate| {
            let c = Candidate {
                employee_code: code.to_owned(),
                ..fixed(true, day(2025, 1, 1), end)
            };
            c.row(c.contract_due(false).unwrap(), None, today)
        };
        let mut rows = vec![
            mk("C", day(2026, 6, 20)),
            mk("A", day(2026, 5, 30)),
            mk("B", day(2026, 6, 2)),
            mk("D", day(2026, 4, 1)),
        ];
        sort_rows(&mut rows);
        let codes: Vec<&str> = rows.iter().map(|r| r.employee_code.as_str()).collect();
        assert_eq!(codes, ["D", "A", "B", "C"]);
        assert!(rows[0].late && rows[1].late && !rows[2].late);
    }

    #[test]
    fn the_window_keeps_every_late_row_until_decided() {
        let today = day(2026, 6, 1);
        let due = |subject, date| Due {
            subject,
            stage: 0,
            plain_due: date,
            due: date,
            moved: Vec::new(),
            next_period_end: None,
        };
        let c = ReviewSubject::ContractEnd;
        let p = ReviewSubject::ProbationEnd;
        assert!(in_window(&due(c, day(2026, 8, 30)), today, None));
        assert!(!in_window(&due(c, day(2026, 9, 1)), today, None));
        assert!(in_window(&due(c, day(2020, 1, 1)), today, None));
        assert!(in_window(&due(p, day(2026, 7, 1)), today, None));
        assert!(!in_window(&due(p, day(2026, 7, 2)), today, None));
        assert!(in_window(&due(p, day(2026, 3, 1)), today, None));
        assert!(in_window(&due(p, day(2020, 1, 1)), today, None));
        assert!(in_window(&due(p, day(2026, 7, 2)), today, Some(60)));
    }
}
