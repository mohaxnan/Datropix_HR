//! The employee's consent to loan deductions above a tenth of his wage (T-0228).
//!
//! Labour Law Art. 92(1) lets the employer deduct for loans without consent only up to 10 % of the wage
//! (R-DD-01). All loans of a person that run in the same month count together; that is our reading and
//! waits for the lawyer. A company can ask for the consent earlier (`loans.max_installment_pct`), never
//! later.
//!
//! What counts as consent ([`LoanConsentState`]):
//! - the employee's own yes: he sent the request himself and ticked it, he answered the question in the app
//!   ([`crate::consent_answer`]), or he himself asked for the new schedule. A tick HR set for him does not
//!   count. It holds for what he agreed to: a loan that takes more later needs a new yes;
//! - a signed paper on the loan that passed the file check ([`crate::paper`]). The system cannot read
//!   it: HR answers for what it says.
//!
//! A consent also covers his loans from before it: it was asked for with them counted in. His no stands
//! against a paper that is added later.
//!
//! Without it the last approval, the payout, a new schedule by HR and a postponement that take more than
//! before are refused (409 `consent` [`CONSENT_REQUIRED`]). A loan that already runs goes on as it is: HR sees it in
//! [`missing`], and payroll changes nothing by itself.
//!
//! Who sees the money behind it (T-0233, [`PayView`]): the monthly wage, what his loans take together and the
//! amounts of his other loans only the employee himself and a reader with `payroll.run.read` on him. Every other
//! reader (his manager in the approval chain too) gets the share in basis points, the limit and the number of his
//! other loans in that month.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use access::{Caller, Grants, Target};
use approvals::money::{PAYROLL_READ, ShareBand};
use approvals::requests::RequestStatus;
use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, Clock, EmployeeRef, Money};
use serde::Serialize;
use tenancy::settings::LoanPolicy;
use uuid::Uuid;

use crate::consent_answer::{LoanConsentAnswerKind, LoanConsentFigures, LoanConsentPart};
use crate::loans::{
    InstallmentStatus, Loan, LoanKind, LoanStage, LoanStatus, format_month, lock_employee,
    parse_month, stage_sql,
};
use crate::policy::{share_bp, stage_from};
use crate::schedule::Planned;
use crate::types::LoanTypeRef;
use crate::{APPROVAL_TYPE_CODE, LOAN_READ, Loans, conflict, query_failed};

/// 409 detail code, field `consent`.
pub const CONSENT_REQUIRED: &str = "CONSENT_REQUIRED";
/// 409 detail code, field `consent`: the employee said no.
pub const CONSENT_REFUSED: &str = "CONSENT_REFUSED";
/// Art. 92(1): a tenth of the wage, in basis points.
const LEGAL_SHARE_BP: i64 = 1_000;

/// Who of the caller's readable employees he may see the wage and loan amounts of (T-0233): himself, and those
/// his `payroll.run.read` covers. Everybody else sees only the share, the limit and how many other loans.
pub(crate) struct PayView {
    own: Option<Uuid>,
    payroll: Grants,
}

impl PayView {
    pub(crate) async fn of(tx: &mut TenantTx, caller: &Caller<'_>) -> Result<Self, AppError> {
        let own =
            people::directory::employee_of_membership(tx, caller.principal.membership_id).await?;
        // Not `Caller::grants`: holding it nowhere is an answer here, not a 403.
        let payroll = caller
            .access
            .grants(tx, &caller.principal, PAYROLL_READ)
            .await?;
        Ok(Self { own, payroll })
    }

    /// May the caller see the money of `employee`?
    pub(crate) async fn sees(
        &self,
        tx: &mut TenantTx,
        caller: &Caller<'_>,
        employee: Uuid,
    ) -> Result<bool, AppError> {
        if self.own == Some(employee) || self.payroll.has_all() {
            return Ok(true);
        }
        if self.payroll.is_empty() {
            return Ok(false);
        }
        let Some(subject) = people::directory::subject_of_employee(tx, employee).await? else {
            return Ok(false);
        };
        Ok(self
            .payroll
            .covers(&caller.principal, &Target::Subject(subject)))
    }

    /// [`Self::sees`] for each of `employees`.
    pub(crate) async fn sees_each(
        &self,
        tx: &mut TenantTx,
        caller: &Caller<'_>,
        employees: &[Uuid],
    ) -> Result<HashSet<Uuid>, AppError> {
        let mut seen = HashSet::new();
        for employee in employees {
            if !seen.contains(employee) && self.sees(tx, caller, *employee).await? {
                seen.insert(*employee);
            }
        }
        Ok(seen)
    }
}

/// From which share of the wage on the consent is needed: the company's own limit, at most the law's.
pub(crate) fn limit_bp(policy: &LoanPolicy) -> i64 {
    (policy.max_installment_pct * 100).min(LEGAL_SHARE_BP)
}

/// Is the employee's consent needed, and is it there?
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LoanConsentState {
    /// All his loans together stay inside the limit.
    NotNeeded,
    /// The employee agreed in the system.
    Given,
    /// A signed paper is on the loan.
    SignedPaper,
    /// Needed and not there: no approval, no payout.
    Missing,
    /// The employee said no to these figures: no approval, no payout.
    Refused,
    /// No contract wage today, so nothing can be compared and nothing is refused.
    WageUnknown,
}

impl LoanConsentState {
    /// No approval and no payout in this state.
    pub const fn stops(self) -> bool {
        matches!(self, LoanConsentState::Missing | LoanConsentState::Refused)
    }
}

/// What all running loans of the employee take together, against the limit that needs his consent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LoanConsentCheck {
    pub state: LoanConsentState,
    /// `YYYY-MM`: the month of this loan in which his loans take the most.
    pub month: String,
    /// The installments of all his approved loans in that month, this loan included. Null for a reader who
    /// is neither the employee nor holds `payroll.run.read` on him (T-0233).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub together: Option<Money>,
    /// `together` in basis points of the monthly contract wage of today; null without a wage, and for a reader who
    /// is neither the employee nor holds `payroll.run.read` on him (T-0233b: he gets `share_band`).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub share_bp: Option<i64>,
    /// The band of the share against `limit_bp`; null without a wage.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub share_band: Option<ShareBand>,
    /// Above it the consent is needed, in basis points: the company's limit, at most 1000 (Art. 92).
    pub limit_bp: i64,
    /// Somebody else ticked the consent when the loan was requested. It does not count.
    pub ticked_for_him: bool,
}

impl LoanConsentCheck {
    /// What his loans take together; 0 once hidden (only checks computed here and not yet shown are read).
    fn together_halalas(&self) -> i64 {
        self.together.map_or(0, Money::halalas)
    }

    /// For a reader who may not see his money ([`PayView`]).
    pub(crate) fn hide_pay(&mut self) {
        self.together = None;
        self.share_bp = None;
    }
}

/// A running loan that takes more than the limit without a consent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LoanMissingConsent {
    pub loan_id: Uuid,
    pub employee: EmployeeRef,
    pub kind: LoanKind,
    /// The company's type, by the names it has today. Always sent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub loan_type: Option<LoanTypeRef>,
    /// AWAITING_PAYOUT (its payout is refused) or REPAYING (it goes on as it is).
    pub stage: LoanStage,
    /// The installments not deducted yet.
    pub open_amount: Money,
    pub check: LoanConsentCheck,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LoanMissingConsentList {
    /// By employee code, then the oldest loan first.
    pub items: Vec<LoanMissingConsent>,
}

/// One PENDING or ACTIVE loan.
#[derive(Debug, Clone)]
struct OpenLoan {
    id: Uuid,
    kind: LoanKind,
    loan_type: Option<LoanTypeRef>,
    stage: LoanStage,
    active: bool,
    created_at: DateTime<Utc>,
    /// Its open installments per month.
    due: BTreeMap<NaiveDate, i64>,
    /// The largest installment he agreed to by sending a request himself.
    ticked: Option<i64>,
    paper: bool,
    /// His last answer in the app.
    answer: Option<Answer>,
    ticked_for_him: bool,
}

/// An answer with the figures he saw.
#[derive(Debug, Clone, Copy)]
struct Answer {
    agreed: bool,
    installment: i64,
    together: i64,
}

impl OpenLoan {
    fn largest(&self) -> i64 {
        self.due.values().copied().max().unwrap_or(0)
    }

    fn before(&self, other: &OpenLoan) -> bool {
        (self.created_at, self.id) < (other.created_at, other.id)
    }

    /// The consent that stands for what the loan takes now: `together` with all his running loans, `earlier` with
    /// those from before this one. Later loans ask for themselves.
    fn consent(&self, together: i64, earlier: i64) -> Option<LoanConsentState> {
        let own = self.largest();
        if let Some(answer) = self.answer {
            if answer.agreed && own <= answer.installment && earlier <= answer.together {
                return Some(LoanConsentState::Given);
            }
            if !answer.agreed && own >= answer.installment && together >= answer.together {
                return Some(LoanConsentState::Refused);
            }
        }
        if self.ticked.is_some_and(|agreed| own <= agreed) {
            return Some(LoanConsentState::Given);
        }
        self.paper.then_some(LoanConsentState::SignedPaper)
    }
}

/// The open loans of some employees with their wages.
#[derive(Debug, Default)]
pub(crate) struct OpenLoans {
    loans: HashMap<Uuid, Vec<OpenLoan>>,
    wages: HashMap<Uuid, i64>,
    limit_bp: i64,
}

/// (loan, employee, kind, stage, active, created at, consent ticked, requested by, approval request, amount,
/// installments)
type Row = (
    Uuid,
    Uuid,
    String,
    String,
    bool,
    DateTime<Utc>,
    bool,
    Option<Uuid>,
    Option<Uuid>,
    Option<i64>,
);

/// Reads the PENDING and ACTIVE loans of `employees`, the oldest first, with the wages of `today`.
pub(crate) async fn read(
    tx: &mut TenantTx,
    employees: &[Uuid],
    today: NaiveDate,
) -> Result<OpenLoans, AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let rows: Vec<Row> = sqlx::query_as(concat!(
        "SELECT l.id, l.employee_id, l.kind, ",
        stage_sql!("l."),
        ", l.status = 'ACTIVE', l.created_at, l.consent_at IS NOT NULL, l.requested_by_membership_id, \
         l.approval_request_id, \
         (SELECT MAX(i.amount) FROM loan_installments i WHERE i.tenant_id = l.tenant_id AND i.loan_id = l.id \
            AND i.schedule_version = 1) \
         FROM loans l WHERE l.tenant_id = $1 AND l.employee_id = ANY($2) AND l.status IN ('PENDING', 'ACTIVE') \
         ORDER BY l.created_at, l.id"
    ))
    .bind(tenant)
    .bind(employees)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read loans for the consent"))?;
    let ids: Vec<Uuid> = rows.iter().map(|row| row.0).collect();
    let mut types = crate::types::of_loans(tx, &ids).await?;
    // Approved a moment ago, and the job that makes it ACTIVE has not run yet: it counts as running.
    let mut approved = HashSet::new();
    for row in rows.iter().filter(|row| !row.4) {
        if let Some(request) = row.8
            && approvals::requests::status_of(tx, request).await? == Some(RequestStatus::Approved)
        {
            approved.insert(row.0);
        }
    }
    let installments: Vec<(Uuid, NaiveDate, i64)> = sqlx::query_as(
        "SELECT loan_id, due_month, SUM(amount)::bigint FROM loan_installments \
         WHERE tenant_id = $1 AND loan_id = ANY($2) AND status = 'SCHEDULED' GROUP BY loan_id, due_month",
    )
    .bind(tenant)
    .bind(&ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read installments for the consent"))?;
    let mut due: HashMap<Uuid, BTreeMap<NaiveDate, i64>> = HashMap::new();
    for (loan, month, amount) in installments {
        due.entry(loan).or_default().insert(month, amount);
    }
    // Only the employee himself can ask for another schedule (`changes::create`).
    // Its last installment also takes the rounding, less than one halala for each; a request from before
    // the amounts were kept counts as it is.
    let asked_himself: Vec<(Uuid, i64)> = sqlx::query_as(
        "SELECT loan_id, MAX(COALESCE((payload #>> '{facts,monthly_amount}')::bigint \
           + COALESCE((payload #>> '{facts,installment_count}')::bigint, 0), 9223372036854775807)) \
         FROM loan_change_requests \
         WHERE tenant_id = $1 AND loan_id = ANY($2) AND kind = 'RESCHEDULE' AND status = 'APPLIED' \
         GROUP BY loan_id",
    )
    .bind(tenant)
    .bind(&ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read schedules asked for"))?;
    let asked_himself: HashMap<Uuid, i64> = asked_himself.into_iter().collect();
    let answers: Vec<(Uuid, String, i64, i64)> = sqlx::query_as(
        "SELECT DISTINCT ON (loan_id) loan_id, answer, installment, together FROM loan_consents \
         WHERE tenant_id = $1 AND loan_id = ANY($2) ORDER BY loan_id, seq DESC",
    )
    .bind(tenant)
    .bind(&ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read loan consents"))?;
    let mut last_answer = HashMap::new();
    for (loan, answer, installment, together) in answers {
        let answer = LoanConsentAnswerKind::from_db(&answer).ok_or_else(AppError::internal)?;
        last_answer.insert(
            loan,
            Answer {
                agreed: answer == LoanConsentAnswerKind::Agreed,
                installment,
                together,
            },
        );
    }
    let papers =
        files::lifecycle::count_of_records(tx, crate::paper::PAPER_OWNER_TYPE, &ids).await?;
    let users = people::directory::memberships_of(tx, employees).await?;
    let mut loans: HashMap<Uuid, Vec<OpenLoan>> = HashMap::new();
    for row in rows {
        let (id, employee, kind, stage, active, created_at, ticked, requester, _, asked) = row;
        let himself = requester.is_some() && requester.as_ref() == users.get(&employee);
        let paper = papers
            .get(&id)
            .is_some_and(|count| count.usable > count.being_checked);
        // The largest installment of the schedule he sent, whatever became of it.
        let requested = (ticked && himself).then(|| asked.unwrap_or(0));
        loans.entry(employee).or_default().push(OpenLoan {
            id,
            kind: LoanKind::from_db(&kind).ok_or_else(AppError::internal)?,
            loan_type: types.remove(&id),
            stage: stage_from(&stage).ok_or_else(AppError::internal)?,
            active: active || approved.contains(&id),
            created_at,
            due: due.remove(&id).unwrap_or_default(),
            ticked: requested.max(asked_himself.get(&id).copied()),
            paper,
            answer: last_answer.get(&id).copied(),
            ticked_for_him: ticked && !himself,
        });
    }
    Ok(OpenLoans {
        loans,
        wages: people::directory::monthly_wages_on(tx, employees, today).await?,
        limit_bp: limit_bp(&tenancy::settings::loan_policy(tx).await?),
    })
}

/// The month in which `own` and `others` take the most together, the earliest one when equal.
fn heaviest<'a>(
    own: &BTreeMap<NaiveDate, i64>,
    others: impl Iterator<Item = &'a OpenLoan>,
) -> Option<(NaiveDate, i64)> {
    let mut together = own.clone();
    for other in others {
        for (month, amount) in &mut together {
            *amount += other.due.get(month).copied().unwrap_or(0);
        }
    }
    together.into_iter().rev().max_by_key(|(_, amount)| *amount)
}

fn per_month(rows: impl Iterator<Item = (NaiveDate, i64)>) -> BTreeMap<NaiveDate, i64> {
    let mut months = BTreeMap::new();
    for (month, amount) in rows {
        *months.entry(month).or_insert(0) += amount;
    }
    months
}

impl OpenLoans {
    fn of_employee(&self, employee: Uuid) -> &[OpenLoan] {
        self.loans.get(&employee).map_or(&[], Vec::as_slice)
    }

    /// The most a new loan with this plan takes together with every other open loan, waiting ones too: all
    /// of them may run.
    pub fn with_new(&self, employee: Uuid, planned: &[Planned]) -> i64 {
        let own = per_month(planned.iter().map(|row| (row.due_month, row.amount)));
        heaviest(&own, self.of_employee(employee).iter()).map_or(0, |(_, together)| together)
    }

    /// The consent of `one` itself, and what it takes together with the loans from before it.
    fn consent_of(&self, all: &[OpenLoan], one: &OpenLoan) -> Option<LoanConsentState> {
        let running = || {
            all.iter()
                .filter(move |other| other.active && other.id != one.id)
        };
        let together = heaviest(&one.due, running()).map_or(0, |(_, amount)| amount);
        let earlier = running().filter(|other| other.before(one));
        let earlier = heaviest(&one.due, earlier).map_or(0, |(_, amount)| amount);
        one.consent(together, earlier)
    }

    /// What he is asked to agree to; `None` without a wage or an open installment.
    pub fn figures(
        &self,
        employee: Uuid,
        loan: Uuid,
        principal: Money,
    ) -> Option<LoanConsentFigures> {
        let all = self.of_employee(employee);
        let this = all.iter().find(|one| one.id == loan)?;
        let others = all.iter().filter(move |one| one.active && one.id != loan);
        let (month, together) = heaviest(&this.due, others)?;
        let wage = *self.wages.get(&employee)?;
        let loans = all
            .iter()
            .filter(|one| one.active || one.id == loan)
            .filter_map(|one| {
                Some(LoanConsentPart {
                    loan_id: one.id,
                    kind: one.kind,
                    loan_type: one.loan_type.clone(),
                    amount: Money::from_halalas(*one.due.get(&month)?),
                })
            })
            .collect();
        Some(LoanConsentFigures::new(
            principal,
            Money::from_halalas(this.largest()),
            format_month(month),
            Money::from_halalas(together),
            Money::from_halalas(wage),
            share_bp(together, wage)?,
            self.limit_bp,
            loans,
        ))
    }

    /// `None` for a loan that is not open or has no open installment.
    pub fn check(&self, employee: Uuid, loan: Uuid) -> Option<LoanConsentCheck> {
        let all = self.of_employee(employee);
        let this = all.iter().find(|one| one.id == loan)?;
        let others = || all.iter().filter(move |one| one.active && one.id != loan);
        let (month, together) = heaviest(&this.due, others())?;
        let share = self
            .wages
            .get(&employee)
            .and_then(|wage| share_bp(together, *wage));
        let state = match share {
            None => LoanConsentState::WageUnknown,
            Some(share) if share <= self.limit_bp => LoanConsentState::NotNeeded,
            Some(_) => self
                .consent_of(all, this)
                .or_else(|| {
                    others()
                        .filter(|one| this.before(one))
                        .filter_map(|one| self.consent_of(all, one))
                        .find(|consent| *consent != LoanConsentState::Refused)
                })
                .unwrap_or(LoanConsentState::Missing),
        };
        Some(LoanConsentCheck {
            state,
            month: format_month(month),
            together: Some(Money::from_halalas(together)),
            share_band: share.map(|share| ShareBand::of(share, self.limit_bp)),
            share_bp: share,
            limit_bp: self.limit_bp,
            ticked_for_him: this.ticked_for_him,
        })
    }

    /// `planned` in place of the installments `replaced` (seq) of `loan`: what his loans then
    /// take together, and whether that needs a consent that is not there. A plan that takes no more than
    /// today's schedule needs none: it helps him.
    pub fn with_schedule(
        &mut self,
        loan: &Loan,
        planned: &[Planned],
        replaced: &[i32],
    ) -> Result<(i64, bool), AppError> {
        let mut rows: Vec<(NaiveDate, i64)> = planned
            .iter()
            .map(|row| (row.due_month, row.amount))
            .collect();
        for row in &loan.installments {
            if row.status == InstallmentStatus::Scheduled && !replaced.contains(&row.seq) {
                let month = parse_month(&row.due_month).ok_or_else(AppError::internal)?;
                rows.push((month, row.amount.halalas()));
            }
        }
        Ok(self.with_open(loan, rows))
    }

    /// Would his loans need a consent that is not there, or that he refused, once `loan` starts in `first_open` at the
    /// earliest? As [`require`] after a payout, which moves the schedule (T-0279 S5).
    pub fn stops_from(&mut self, employee: Uuid, loan: Uuid, first_open: NaiveDate) -> bool {
        let Some(all) = self.loans.get_mut(&employee) else {
            return false;
        };
        let Some(this) = all.iter_mut().find(|one| one.id == loan) else {
            return false;
        };
        let was = this.due.clone();
        let first = was.keys().next().copied();
        let months = first.map_or(0, |first| {
            crate::schedule::months_between(first, first_open).max(0)
        });
        let months = u32::try_from(months).unwrap_or(0);
        let moved = was.iter().map(|(month, amount)| {
            let later = month.checked_add_months(chrono::Months::new(months));
            (later.unwrap_or(*month), *amount)
        });
        this.due = moved.collect();
        let stops = self
            .check(employee, loan)
            .is_some_and(|check| check.state.stops());
        let all = self.loans.get_mut(&employee);
        if let Some(this) = all.and_then(|all| all.iter_mut().find(|one| one.id == loan)) {
            this.due = was;
        }
        stops
    }

    /// [`Self::with_schedule`] for `open`, every open installment of `loan` after the change (month, amount). The
    /// schedule of `loan` here stays as it is.
    pub fn with_open(&mut self, loan: &Loan, open: Vec<(NaiveDate, i64)>) -> (i64, bool) {
        let before = self.check(loan.employee_id, loan.id);
        let due = per_month(open.into_iter());
        let was = self.replace_due(loan, due);
        let after = self.check(loan.employee_id, loan.id);
        self.replace_due(loan, was);
        let Some(after) = after else {
            return (0, false);
        };
        let more = before.is_none_or(|before| after.together_halalas() > before.together_halalas());
        (after.together_halalas(), more && after.state.stops())
    }

    /// Puts `due` in place of the open months of `loan` and returns what was there.
    fn replace_due(
        &mut self,
        loan: &Loan,
        due: BTreeMap<NaiveDate, i64>,
    ) -> BTreeMap<NaiveDate, i64> {
        let loans = self.loans.get_mut(&loan.employee_id);
        let this = loans.and_then(|all| all.iter_mut().find(|one| one.id == loan.id));
        this.map(|this| std::mem::replace(&mut this.due, due))
            .unwrap_or_default()
    }
}

pub(crate) fn required() -> AppError {
    conflict(
        "The loans of this employee take more of his wage than the limit. His own consent or a signed paper on \
         the loan is needed first.",
        "consent",
        CONSENT_REQUIRED,
    )
}

/// 409 [`CONSENT_REQUIRED`] when the loan needs a consent that is not there, [`CONSENT_REFUSED`] when he said no.
/// One at a time for an employee: of two approvals or payouts at the same moment, the second one sees the first
/// (q534-2).
pub(crate) async fn require(
    tx: &mut TenantTx,
    employee: Uuid,
    loan: Uuid,
    today: NaiveDate,
) -> Result<(), AppError> {
    lock_employee(tx, employee).await?;
    let check = read(tx, &[employee], today).await?.check(employee, loan);
    match check.map(|check| check.state) {
        Some(LoanConsentState::Missing) => Err(required()),
        Some(LoanConsentState::Refused) => Err(conflict(
            "The employee refused that his loans take more of his wage than the limit.",
            "consent",
            CONSENT_REFUSED,
        )),
        _ => Ok(()),
    }
}

/// What the loans of the employee take now, before a change of the schedule of `loan`: for
/// [`refuse_heavier`]. Holds the employee's loans until the transaction ends.
pub(crate) async fn before_change(
    tx: &mut TenantTx,
    loan: &Loan,
    today: NaiveDate,
) -> Result<i64, AppError> {
    lock_employee(tx, loan.employee_id).await?;
    let open = read(tx, &[loan.employee_id], today).await?;
    let check = open.check(loan.employee_id, loan.id);
    Ok(check.map_or(0, |check| check.together_halalas()))
}

/// 409 [`CONSENT_REQUIRED`] when the changed schedule, with his other loans, takes more in a month than `before`
/// and needs a consent that is missing (q534-1). Also for a postponement he asked for himself: he asked for
/// later months, not for a higher deduction.
pub(crate) async fn refuse_heavier(
    tx: &mut TenantTx,
    loan: &Loan,
    before: i64,
    today: NaiveDate,
) -> Result<(), AppError> {
    let open = read(tx, &[loan.employee_id], today).await?;
    match open.check(loan.employee_id, loan.id) {
        Some(check) if check.state.stops() && check.together_halalas() > before => Err(required()),
        _ => Ok(()),
    }
}

/// Fills [`Loan::consent_check`] of the open loans, without the money the caller may not see ([`PayView`]).
pub(crate) async fn fill(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    loans: &mut [Loan],
    today: NaiveDate,
) -> Result<(), AppError> {
    let mut employees: Vec<Uuid> = loans
        .iter()
        .filter(|loan| matches!(loan.status, LoanStatus::Pending | LoanStatus::Active))
        .map(|loan| loan.employee_id)
        .collect();
    employees.sort_unstable();
    employees.dedup();
    if employees.is_empty() {
        return Ok(());
    }
    let open = read(tx, &employees, today).await?;
    let seen = PayView::of(tx, caller)
        .await?
        .sees_each(tx, caller, &employees)
        .await?;
    for loan in loans {
        loan.consent_check = open.check(loan.employee_id, loan.id);
        if !seen.contains(&loan.employee_id)
            && let Some(check) = loan.consent_check.as_mut()
        {
            check.hide_pay();
        }
    }
    Ok(())
}

/// Needs `loans.loan.read` for the whole company. Every approved loan that takes more than the limit
/// without a consent, also those he refused. Reads only: nothing about the loans changes.
pub async fn missing(
    module: &Loans,
    caller: &Caller<'_>,
) -> Result<LoanMissingConsentList, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, LOAN_READ).await?;
    let employees: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT employee_id FROM loans WHERE tenant_id = $1 AND status = 'ACTIVE'",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("read employees with loans"))?;
    let open = read(&mut tx, &employees, module.today()).await?;
    let mut found = Vec::new();
    for (employee, loans) in &open.loans {
        for loan in loans.iter().filter(|loan| loan.active) {
            if let Some(check) = open
                .check(*employee, loan.id)
                .filter(|check| check.state.stops())
            {
                found.push((*employee, loan, check));
            }
        }
    }
    let people: Vec<Uuid> = found.iter().map(|row| row.0).collect();
    let org = module.approvals.org.clone();
    let names = org.names(&mut tx, &people).await?;
    let seen = PayView::of(&mut tx, caller)
        .await?
        .sees_each(&mut tx, caller, &people)
        .await?;
    tx.commit().await?;
    let mut items = Vec::with_capacity(found.len());
    for (employee, loan, mut check) in found {
        if !seen.contains(&employee) {
            check.hide_pay();
        }
        items.push(LoanMissingConsent {
            loan_id: loan.id,
            employee: names
                .get(&employee)
                .cloned()
                .ok_or_else(AppError::internal)?,
            kind: loan.kind,
            loan_type: loan.loan_type.clone(),
            stage: loan.stage,
            open_amount: Money::from_halalas(loan.due.values().sum()),
            check,
        });
    }
    // Stable: the loans of one employee stay oldest first.
    items.sort_by(|a, b| a.employee.employee_code.cmp(&b.employee.employee_code));
    Ok(LoanMissingConsentList { items })
}

/// The decide guard of loans: the LAST approval of a loan request is refused while a needed consent is
/// missing. Earlier steps, REJECT and RETURN are never refused, so a manager is not held up by a paper
/// HR still has to add.
pub struct ConsentGuard {
    pub clock: Arc<dyn Clock>,
}

impl approvals::DecideGuard for ConsentGuard {
    fn check<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        attempt: approvals::DecideAttempt<'a>,
    ) -> approvals::GuardFuture<'a> {
        Box::pin(async move {
            let (APPROVAL_TYPE_CODE, approvals::requests::Decision::Approve, true, Some(loan)) = (
                attempt.request_type_code,
                attempt.decision,
                attempt.last_step,
                attempt.entity_ref,
            ) else {
                return Ok(());
            };
            let employee: Option<Uuid> = sqlx::query_scalar(
                "SELECT employee_id FROM loans WHERE tenant_id = $1 AND id = $2",
            )
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(loan)
            .fetch_optional(&mut **tx)
            .await
            .map_err(query_failed("read the employee of a loan"))?;
            match employee {
                Some(employee) => {
                    let today = approvals::saudi_date(self.clock.now());
                    require(tx, employee, loan, today).await
                }
                None => Ok(()),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn month(number: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2027, number, 1).unwrap()
    }

    /// A running loan of `amount` in each of `months`, with his own tick (GIVEN) or a paper; a higher `id` was
    /// requested later.
    fn loan(id: u32, amount: i64, months: &[u32], consent: Option<LoanConsentState>) -> OpenLoan {
        OpenLoan {
            id: Uuid::from_u128(u128::from(id)),
            kind: LoanKind::Loan,
            loan_type: None,
            stage: LoanStage::Repaying,
            active: true,
            created_at: DateTime::from_timestamp(i64::from(id), 0).unwrap(),
            due: months.iter().map(|m| (month(*m), amount)).collect(),
            ticked: (consent == Some(LoanConsentState::Given)).then_some(amount),
            paper: consent == Some(LoanConsentState::SignedPaper),
            answer: None,
            ticked_for_him: false,
        }
    }

    /// One employee with a wage of 10,000.00 and the limit of the law.
    fn person(loans: Vec<OpenLoan>) -> OpenLoans {
        OpenLoans {
            loans: HashMap::from([(Uuid::nil(), loans)]),
            wages: HashMap::from([(Uuid::nil(), 1_000_000)]),
            limit_bp: LEGAL_SHARE_BP,
        }
    }

    fn state(open: &OpenLoans, id: u128) -> LoanConsentState {
        open.check(Uuid::nil(), Uuid::from_u128(id)).unwrap().state
    }

    #[test]
    fn exactly_a_tenth_needs_no_consent() {
        let open = person(vec![loan(1, 100_000, &[1, 2], None)]);
        assert_eq!(state(&open, 1), LoanConsentState::NotNeeded);
        let open = person(vec![loan(1, 100_001, &[1, 2], None)]);
        assert_eq!(state(&open, 1), LoanConsentState::Missing);
    }

    #[test]
    fn all_loans_of_a_month_count_together() {
        use LoanConsentState as S;
        // 6 % each, in different months.
        let first = loan(1, 60_000, &[1, 2, 3], None);
        let open = person(vec![first.clone(), loan(2, 60_000, &[4, 5], None)]);
        assert_eq!(state(&open, 1), S::NotNeeded);
        assert_eq!(state(&open, 2), S::NotNeeded);
        // Both in March: 12 %.
        let open = person(vec![first.clone(), loan(2, 60_000, &[3, 4], None)]);
        assert_eq!(state(&open, 1), S::Missing);
        assert_eq!(state(&open, 2), S::Missing);
        let check = open.check(Uuid::nil(), Uuid::from_u128(1)).unwrap();
        assert_eq!(check.month, "2027-03");
        assert_eq!(check.together_halalas(), 120_000);
        assert_eq!((check.share_bp, check.limit_bp), (Some(1_200), 1_000));
        // The consent to the second loan was asked for with the first one counted in.
        let open = person(vec![first, loan(2, 60_000, &[3, 4], Some(S::Given))]);
        assert_eq!(state(&open, 1), S::Given);
        assert_eq!(state(&open, 2), S::Given);
        // The consent to the first one knew nothing of the later loan.
        let open = person(vec![
            loan(1, 60_000, &[3], Some(S::SignedPaper)),
            loan(2, 60_000, &[3], None),
        ]);
        assert_eq!(state(&open, 1), S::SignedPaper);
        assert_eq!(state(&open, 2), S::Missing);
    }

    #[test]
    fn a_loan_that_waits_burdens_nobody_yet_but_is_asked_about() {
        let mut waiting = loan(2, 60_000, &[3], None);
        waiting.active = false;
        let open = person(vec![loan(1, 60_000, &[3], None), waiting]);
        assert_eq!(state(&open, 1), LoanConsentState::NotNeeded);
        // Its own approval counts the running one; a new request counts both.
        assert_eq!(state(&open, 2), LoanConsentState::Missing);
        let planned = crate::schedule::plan(10_000, 1, month(3));
        assert_eq!(open.with_new(Uuid::nil(), &planned), 130_000);
    }

    #[test]
    fn his_answer_holds_for_the_figures_he_saw() {
        use LoanConsentState as S;
        let answered = |amount, agreed, installment, together| {
            let mut one = loan(5, amount, &[3], None);
            one.answer = Some(Answer {
                agreed,
                installment,
                together,
            });
            one
        };
        let of = |loans| state(&person(loans), 5);
        // Yes to 1,200.00 alone: less is fine, more needs a new yes.
        assert_eq!(
            of(vec![answered(120_000, true, 120_000, 120_000)]),
            S::Given
        );
        assert_eq!(
            of(vec![answered(110_000, true, 120_000, 120_000)]),
            S::Given
        );
        assert_eq!(
            of(vec![answered(130_000, true, 120_000, 120_000)]),
            S::Missing
        );
        // A loan from before that runs since: he did not see it. A later one asks for itself.
        let yes = || answered(120_000, true, 120_000, 120_000);
        assert_eq!(of(vec![loan(1, 10_000, &[3], None), yes()]), S::Missing);
        assert_eq!(of(vec![yes(), loan(9, 10_000, &[3], None)]), S::Given);
        // No stands, also against a paper; better figures are a new question.
        let mut no = answered(120_000, false, 120_000, 120_000);
        assert_eq!(of(vec![no.clone()]), S::Refused);
        no.paper = true;
        assert_eq!(of(vec![no]), S::Refused);
        assert_eq!(
            of(vec![answered(110_000, false, 120_000, 120_000)]),
            S::Missing
        );
        // His tick on the request holds for its own installments only.
        let mut raised = loan(5, 120_000, &[3], Some(S::Given));
        raised.ticked = Some(100_000);
        assert_eq!(of(vec![raised]), S::Missing);
    }

    #[test]
    fn the_company_can_only_ask_earlier() {
        let pct = |max_installment_pct| {
            limit_bp(&LoanPolicy {
                max_installment_pct,
                ..LoanPolicy::default()
            })
        };
        assert_eq!((pct(5), pct(10), pct(50)), (500, 1_000, 1_000));
        let mut open = person(vec![loan(1, 900_000, &[1], None)]);
        open.wages.clear();
        assert_eq!(state(&open, 1), LoanConsentState::WageUnknown);
    }
}
