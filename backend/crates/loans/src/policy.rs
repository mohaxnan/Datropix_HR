//! The loan policy (card T-0154, spec 13 §3, §9), the company's with what the employee's legal entity states in its place
//! ([`crate::entity_policy`]): the eligibility lines of a request, its
//! schedule with the balance after each installment and the employee's other open loans. Every
//! default keeps the behaviour before T-0154. A share of the wage above the limit of Art. 92 only warns
//! here: [`crate::consent`] refuses the approval and the payout without the employee's consent (T-0228).
//!
//! Money in halalas; the wage is the contract's monthly basic + housing + other allowances on the
//! request day (people); the cap as a multiple counts the basic wage alone when the company says so
//! (`loans.wage_basis`, T-0279 S4). Shares are basis points (1 % = 100).

use approvals::money::ShareBand;
use chrono::{Datelike, NaiveDate};
use db::TenantTx;
use kernel::{AppError, Money};
use people::directory::EmployeeFacts;
use serde::Serialize;
use tenancy::settings::{LoanPolicy, LoanWageBasis};
use uuid::Uuid;

use crate::loans::{LoanInput, LoanKind, LoanStage, format_month};
use crate::query_failed;
use crate::run_payout::LoanPayoutChoice;
use crate::schedule::{Planned, month_start};
use crate::types::LoanTypeRef;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CheckOutcome {
    Pass,
    /// Blocks the request.
    Fail,
    /// Informs only.
    Warn,
}

/// What a line checks (and the unit of `actual` / `limit`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EligibilityCode {
    /// Months of service; limit = the minimum.
    ServiceMonths,
    /// Open loans of the employee (awaiting approval / payout, repaying).
    OneActive,
    MinAmount,
    MaxAmount,
    /// Halalas; limit = multiple × monthly wage, the full or the basic one (`loans.wage_basis`).
    MaxWageMultiple,
    MaxInstallments,
    /// Basis points of the monthly wage, all open loans of the employee together in the heaviest month
    /// (T-0228). Warns; the consent is asked for.
    InstallmentShare,
    /// An end-of-service date is set.
    ExitDate,
    Probation,
    AdvanceDisabled,
    /// No contract wage: share and multiple cannot be checked.
    WageUnknown,
}

impl EligibilityCode {
    pub const fn code(self) -> &'static str {
        match self {
            EligibilityCode::ServiceMonths => "SERVICE_MONTHS",
            EligibilityCode::OneActive => "ONE_ACTIVE",
            EligibilityCode::MinAmount => "MIN_AMOUNT",
            EligibilityCode::MaxAmount => "MAX_AMOUNT",
            EligibilityCode::MaxWageMultiple => "MAX_WAGE_MULTIPLE",
            EligibilityCode::MaxInstallments => "MAX_INSTALLMENTS",
            EligibilityCode::InstallmentShare => "INSTALLMENT_SHARE",
            EligibilityCode::ExitDate => "EXIT_DATE",
            EligibilityCode::Probation => "PROBATION",
            EligibilityCode::AdvanceDisabled => "ADVANCE_DISABLED",
            EligibilityCode::WageUnknown => "WAGE_UNKNOWN",
        }
    }
}

/// One line of the eligibility panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EligibilityCheck {
    pub code: EligibilityCode,
    pub outcome: CheckOutcome,
    /// The value checked (months, halalas, count or basis points; see `code`).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub actual: Option<i64>,
    /// The policy limit in the same unit.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub limit: Option<i64>,
    /// INSTALLMENT_SHARE only: the band of `actual` (T-0233b). A reader who is neither the employee nor holds
    /// `payroll.run.read` on him gets no INSTALLMENT_SHARE or MAX_WAGE_MULTIPLE line at all (T-0233c).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub band: Option<ShareBand>,
}

impl EligibilityCheck {
    fn new(code: EligibilityCode, fail: bool, actual: Option<i64>, limit: Option<i64>) -> Self {
        EligibilityCheck {
            code,
            outcome: if fail {
                CheckOutcome::Fail
            } else {
                CheckOutcome::Pass
            },
            actual,
            limit,
            band: None,
        }
    }

    /// The INSTALLMENT_SHARE line of `share` against `limit`.
    pub(crate) fn share(share: Option<i64>, limit: i64) -> Self {
        EligibilityCheck {
            band: share.map(|share| ShareBand::of(share, limit)),
            ..EligibilityCheck::new(EligibilityCode::InstallmentShare, false, share, Some(limit))
        }
        .warn_if(share.is_some_and(|s| s > limit))
    }

    /// A line whose outcome turns on the employee's wage: its edge falls at a fixed share or multiple of it.
    pub(crate) const fn is_of_wage(&self) -> bool {
        matches!(
            self.code,
            EligibilityCode::InstallmentShare | EligibilityCode::MaxWageMultiple
        )
    }

    /// T-0233c (s558-1): a preview is answered for an amount the caller chooses, so for a reader who may not see the
    /// employee's wage ([`crate::consent::PayView`]) any line that turns on the wage is left out: not its value, not
    /// its band, not even its outcome (each flips at a fixed share or multiple of the wage). The request is still
    /// checked against them on the server when it is sent.
    pub(crate) fn hide_wage_lines(checks: &mut Vec<EligibilityCheck>) {
        checks.retain(|check| !check.is_of_wage());
    }

    fn warn_if(mut self, warn: bool) -> Self {
        if warn && self.outcome == CheckOutcome::Pass {
            self.outcome = CheckOutcome::Warn;
        }
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PlannedInstallment {
    pub seq: i32,
    /// `YYYY-MM`.
    pub due_month: String,
    pub amount: Money,
    pub balance_after: Money,
}

/// Planned rows with the balance left after each.
pub fn with_balances(planned: &[Planned]) -> Vec<PlannedInstallment> {
    let mut left: i64 = planned.iter().map(|p| p.amount).sum();
    planned
        .iter()
        .map(|p| {
            left -= p.amount;
            PlannedInstallment {
                seq: p.seq,
                due_month: format_month(p.due_month),
                amount: Money::from_halalas(p.amount),
                balance_after: Money::from_halalas(left),
            }
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct OtherActiveLoan {
    pub id: Uuid,
    pub kind: LoanKind,
    /// The company's type, by the names it has today. Always sent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub loan_type: Option<LoanTypeRef>,
    pub stage: LoanStage,
    pub outstanding: Money,
    /// The next open installment.
    pub monthly_amount: Money,
}

/// What a loan request would be, without writing anything.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LoanPreview {
    /// No FAIL line.
    pub eligible: bool,
    pub checks: Vec<EligibilityCheck>,
    pub schedule: Vec<PlannedInstallment>,
    /// The largest instalment as basis points of the monthly contract wage; null without a wage, and for a reader
    /// who is neither the employee nor holds `payroll.run.read` on him (T-0233b).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub installment_share_bp: Option<i64>,
    /// The band of `installment_share_bp`; null without a wage.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub installment_share_band: Option<ShareBand>,
    /// The company's limit (basis points) the bands are drawn against.
    #[serde(skip)]
    pub(crate) limit_bp: i64,
    /// With his other open loans he would pay back more of his wage in a month than the limit (the company's,
    /// at most 10 %), so his consent is needed: sent by himself as `consent`, or a signed paper on the loan.
    /// Without it the loan is neither approved nor paid out (T-0228). Null for a reader who is neither the
    /// employee nor holds `payroll.run.read` on him (T-0233c): it flips at a fixed share of the wage.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub consent_required: Option<bool>,
    pub other_active: Vec<OtherActiveLoan>,
    /// What the sender may say about the payout (T-0279 S3). Left out for who may not: the employee for himself, and who may neither
    /// pay out nor manage his loans.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub payout: Option<LoanPayoutChoice>,
}

impl LoanPreview {
    /// For a reader who may not see the employee's wage ([`crate::consent::PayView`]): nothing that turns on the
    /// wage, for any amount he tries (T-0233c, s558-1). `eligible` then reads the other lines only.
    pub(crate) fn hide_pay(&mut self) {
        self.installment_share_bp = None;
        self.installment_share_band = None;
        self.consent_required = None;
        EligibilityCheck::hide_wage_lines(&mut self.checks);
        self.eligible = self.checks.iter().all(|c| c.outcome != CheckOutcome::Fail);
    }
}

/// Everything the pure rules need about the employee.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Facts {
    pub today: NaiveDate,
    pub hire_date: NaiveDate,
    pub end_date: Option<NaiveDate>,
    /// Monthly contract wage (halalas); `None` without a contract.
    pub wage: Option<i64>,
    /// The wage MAX_WAGE_MULTIPLE counts (halalas): `wage`, or the basic wage alone.
    pub cap_wage: i64,
    pub probation_end: Option<NaiveDate>,
    /// Loans awaiting approval / payout or repaying.
    pub open_loans: i64,
}

/// Whole months of service on `today` (a month counts once its day of month is reached).
pub fn service_months(hire: NaiveDate, today: NaiveDate) -> i64 {
    let mut months = (i64::from(today.year()) - i64::from(hire.year())) * 12
        + i64::from(today.month())
        - i64::from(hire.month());
    if today.day() < hire.day() {
        months -= 1;
    }
    months.max(0)
}

/// Basis points of `amount` in `wage` (rounded up).
pub fn share_bp(amount: i64, wage: i64) -> Option<i64> {
    if wage <= 0 {
        return None;
    }
    let scaled = i128::from(amount) * 10_000;
    let wage = i128::from(wage);
    i64::try_from((scaled + wage - 1) / wage).ok()
}

/// The eligibility lines (pure). `together` = the most this loan and his other open loans take in a month.
pub fn check(
    policy: &LoanPolicy,
    facts: &Facts,
    kind: LoanKind,
    principal: i64,
    count: i32,
    last_month: Option<NaiveDate>,
    together: i64,
) -> Vec<EligibilityCheck> {
    use EligibilityCode as C;
    let mut lines = Vec::new();
    let service = service_months(facts.hire_date, facts.today);
    lines.push(EligibilityCheck::new(
        C::ServiceMonths,
        service < i64::from(policy.min_service_months),
        Some(service),
        Some(i64::from(policy.min_service_months)),
    ));
    if policy.one_active {
        lines.push(EligibilityCheck::new(
            C::OneActive,
            facts.open_loans > 0,
            Some(facts.open_loans),
            Some(0),
        ));
    }
    if kind == LoanKind::Advance && !policy.advance_enabled {
        lines.push(EligibilityCheck::new(C::AdvanceDisabled, true, None, None));
    }
    lines.push(EligibilityCheck::new(
        C::MinAmount,
        principal < policy.min_amount,
        Some(principal),
        Some(policy.min_amount),
    ));
    lines.push(EligibilityCheck::new(
        C::MaxAmount,
        principal > policy.max_amount,
        Some(principal),
        Some(policy.max_amount),
    ));
    lines.push(EligibilityCheck::new(
        C::MaxInstallments,
        count > policy.max_installments,
        Some(i64::from(count)),
        Some(i64::from(policy.max_installments)),
    ));
    match facts.wage {
        Some(wage) if wage > 0 => {
            if policy.max_wage_multiple > 0 {
                let limit = facts.cap_wage.saturating_mul(policy.max_wage_multiple);
                lines.push(EligibilityCheck::new(
                    C::MaxWageMultiple,
                    principal > limit,
                    Some(principal),
                    Some(limit),
                ));
            }
            let share = share_bp(together, wage);
            let limit = crate::consent::limit_bp(policy);
            lines.push(EligibilityCheck::share(share, limit));
        }
        _ => {
            lines.push(EligibilityCheck::new(C::WageUnknown, false, None, None).warn_if(true));
        }
    }
    if let Some(end) = facts.end_date {
        // Today's rule (a first month after the end is refused as a field error) stays; an
        // installment after the end month only warns (EOS settles the rest).
        let past_end = last_month.is_some_and(|last| last > month_start(end));
        lines.push(EligibilityCheck::new(C::ExitDate, false, None, None).warn_if(past_end));
    }
    if policy.block_on_probation {
        let on_probation = facts.probation_end.is_some_and(|end| facts.today <= end);
        lines.push(EligibilityCheck::new(
            C::Probation,
            on_probation,
            None,
            None,
        ));
    }
    lines
}

/// The preview of `input` with its schedule `planned` for `employee` (policy, wage, open loans read in `tx`).
pub(crate) async fn evaluate(
    tx: &mut TenantTx,
    employee: &EmployeeFacts,
    input: &LoanInput,
    planned: &[Planned],
    today: NaiveDate,
) -> Result<LoanPreview, AppError> {
    let policy = crate::entity_policy::of_entity(tx, employee.legal_entity_id).await?;
    let terms = people::directory::contract_terms_on(tx, employee.id, today).await?;
    let other_active = open_loans_of(tx, employee.id).await?;
    let principal = input.principal.halalas();
    let largest = planned.iter().map(|p| p.amount).max().unwrap_or(0);
    let together = crate::consent::read(tx, &[employee.id], today)
        .await?
        .with_new(employee.id, planned);
    let cap_wage = match (terms, policy.wage_basis) {
        (Some(_), LoanWageBasis::Basic) => {
            people::directory::basic_wage_on(tx, employee.id, today).await?
        }
        (terms, _) => terms.map(|(wage, _)| wage),
    };
    let facts = Facts {
        today,
        hire_date: employee.hire_date,
        end_date: employee.end_date,
        wage: terms.map(|(wage, _)| wage),
        cap_wage: cap_wage.unwrap_or(0),
        probation_end: terms.and_then(|(_, end)| end),
        open_loans: i64::try_from(other_active.len()).unwrap_or(i64::MAX),
    };
    let checks = check(
        &policy,
        &facts,
        input.kind,
        principal,
        i32::try_from(planned.len()).unwrap_or(i32::MAX),
        planned.last().map(|p| p.due_month),
        together,
    );
    let share = facts.wage.and_then(|wage| share_bp(largest, wage));
    let limit_bp = crate::consent::limit_bp(&policy);
    Ok(LoanPreview {
        installment_share_band: share.map(|share| ShareBand::of(share, limit_bp)),
        limit_bp,
        eligible: checks.iter().all(|c| c.outcome != CheckOutcome::Fail),
        consent_required: Some(checks.iter().any(|c| {
            c.code == EligibilityCode::InstallmentShare && c.outcome == CheckOutcome::Warn
        })),
        checks,
        schedule: with_balances(planned),
        installment_share_bp: share,
        other_active,
        payout: None,
    })
}

/// The employee's loans awaiting approval / payout or repaying, oldest first.
pub(crate) async fn open_loans_of(
    tx: &mut TenantTx,
    employee_id: Uuid,
) -> Result<Vec<OtherActiveLoan>, AppError> {
    let rows: Vec<(Uuid, String, String, i64, Option<i64>)> = sqlx::query_as(concat!(
        "SELECT l.id, l.kind, ",
        crate::loans::stage_sql!("l."),
        ", COALESCE(SUM(i.amount) FILTER (WHERE i.status = 'SCHEDULED'), 0)::bigint, \
           (SELECT n.amount FROM loan_installments n WHERE n.tenant_id = l.tenant_id AND n.loan_id = l.id \
              AND n.status = 'SCHEDULED' ORDER BY n.due_month, n.seq LIMIT 1) \
         FROM loans l LEFT JOIN loan_installments i ON i.tenant_id = l.tenant_id AND i.loan_id = l.id \
         WHERE l.tenant_id = $1 AND l.employee_id = $2 AND l.status IN ('PENDING', 'ACTIVE') \
         GROUP BY l.id ORDER BY l.created_at, l.id"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list open loans"))?;
    let ids: Vec<Uuid> = rows.iter().map(|row| row.0).collect();
    let mut types = crate::types::of_loans(tx, &ids).await?;
    rows.into_iter()
        .map(|(id, kind, stage, outstanding, next)| {
            Ok(OtherActiveLoan {
                id,
                kind: LoanKind::from_db(&kind).ok_or_else(AppError::internal)?,
                loan_type: types.remove(&id),
                stage: stage_from(&stage).ok_or_else(AppError::internal)?,
                outstanding: Money::from_halalas(outstanding),
                monthly_amount: Money::from_halalas(next.unwrap_or(0)),
            })
        })
        .collect()
}

pub(crate) fn stage_from(value: &str) -> Option<LoanStage> {
    [
        LoanStage::AwaitingApproval,
        LoanStage::AwaitingPayout,
        LoanStage::Repaying,
        LoanStage::Repaid,
        LoanStage::Forgiven,
        LoanStage::Rejected,
        LoanStage::Cancelled,
    ]
    .into_iter()
    .find(|s| s.db_value() == value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schedule::plan;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    fn facts() -> Facts {
        Facts {
            today: d(2026, 12, 13),
            hire_date: d(2025, 3, 20),
            end_date: None,
            wage: Some(1_000_000),
            cap_wage: 1_000_000,
            probation_end: None,
            open_loans: 1,
        }
    }

    fn outcome(lines: &[EligibilityCheck], code: EligibilityCode) -> Option<CheckOutcome> {
        lines.iter().find(|l| l.code == code).map(|l| l.outcome)
    }

    #[test]
    fn the_default_policy_blocks_nothing_today_allowed() {
        let lines = check(
            &LoanPolicy::default(),
            &facts(),
            LoanKind::Loan,
            1_000_000_000,
            120,
            Some(d(2036, 12, 1)),
            8_333_334,
        );
        assert!(lines.iter().all(|l| l.outcome != CheckOutcome::Fail));
        // One open loan is fine unless the policy says otherwise.
        assert_eq!(outcome(&lines, EligibilityCode::OneActive), None);
        // The share is above 10 %: a warning here, the consent is asked for (T-0228).
        assert_eq!(
            outcome(&lines, EligibilityCode::InstallmentShare),
            Some(CheckOutcome::Warn)
        );
    }

    #[test]
    fn policy_limits_fail_with_their_codes() {
        let policy = LoanPolicy {
            min_amount: 50_000,
            max_amount: 2_000_000,
            max_wage_multiple: 2,
            max_installments: 12,
            min_service_months: 24,
            one_active: true,
            block_on_probation: true,
            advance_enabled: false,
            ..LoanPolicy::default()
        };
        let mut f = facts();
        f.probation_end = Some(d(2027, 1, 1));
        let lines = check(&policy, &f, LoanKind::Advance, 2_500_000, 13, None, 200_000);
        for code in [
            EligibilityCode::ServiceMonths,
            EligibilityCode::OneActive,
            EligibilityCode::AdvanceDisabled,
            EligibilityCode::MaxAmount,
            EligibilityCode::MaxWageMultiple,
            EligibilityCode::MaxInstallments,
            EligibilityCode::Probation,
        ] {
            assert_eq!(outcome(&lines, code), Some(CheckOutcome::Fail), "{code:?}");
        }
        assert_eq!(
            outcome(&lines, EligibilityCode::MinAmount),
            Some(CheckOutcome::Pass)
        );
        let service = lines
            .iter()
            .find(|l| l.code == EligibilityCode::ServiceMonths)
            .unwrap();
        assert_eq!((service.actual, service.limit), (Some(20), Some(24)));
    }

    #[test]
    fn the_cap_counts_the_basic_wage_and_the_share_the_full_one() {
        let policy = LoanPolicy {
            max_wage_multiple: 2,
            ..LoanPolicy::default()
        };
        let mut f = facts();
        for (cap_wage, principal, expected) in [
            (1_000_000, 2_000_000, CheckOutcome::Pass),
            (600_000, 1_200_000, CheckOutcome::Pass),
            (600_000, 1_200_001, CheckOutcome::Fail),
        ] {
            f.cap_wage = cap_wage;
            let lines = check(&policy, &f, LoanKind::Loan, principal, 12, None, 100_000);
            let line = lines
                .iter()
                .find(|l| l.code == EligibilityCode::MaxWageMultiple)
                .unwrap();
            assert_eq!((line.outcome, line.limit), (expected, Some(2 * cap_wage)));
            // 10 % of the full wage, as Art. 92 counts it.
            let share = lines
                .iter()
                .find(|l| l.code == EligibilityCode::InstallmentShare)
                .unwrap();
            assert_eq!(share.actual, Some(1_000));
        }
    }

    #[test]
    fn no_wage_warns_instead_of_checking_the_share() {
        let mut f = facts();
        f.wage = None;
        let lines = check(
            &LoanPolicy::default(),
            &f,
            LoanKind::Loan,
            100_000,
            1,
            None,
            100_000,
        );
        assert_eq!(
            outcome(&lines, EligibilityCode::WageUnknown),
            Some(CheckOutcome::Warn)
        );
        assert_eq!(outcome(&lines, EligibilityCode::InstallmentShare), None);
    }

    #[test]
    fn installments_after_the_exit_month_warn() {
        let mut f = facts();
        f.end_date = Some(d(2027, 3, 15));
        let policy = LoanPolicy::default();
        let warn = check(
            &policy,
            &f,
            LoanKind::Loan,
            300_000,
            4,
            Some(d(2027, 4, 1)),
            75_000,
        );
        assert_eq!(
            outcome(&warn, EligibilityCode::ExitDate),
            Some(CheckOutcome::Warn)
        );
        let pass = check(
            &policy,
            &f,
            LoanKind::Loan,
            300_000,
            3,
            Some(d(2027, 3, 1)),
            100_000,
        );
        assert_eq!(
            outcome(&pass, EligibilityCode::ExitDate),
            Some(CheckOutcome::Pass)
        );
    }

    #[test]
    fn arithmetic() {
        assert_eq!(service_months(d(2025, 3, 20), d(2026, 12, 13)), 20);
        assert_eq!(service_months(d(2025, 3, 13), d(2026, 12, 13)), 21);
        assert_eq!(service_months(d(2027, 1, 1), d(2026, 12, 13)), 0);
        assert_eq!(share_bp(100_000, 1_000_000), Some(1_000));
        assert_eq!(share_bp(1, 3), Some(3_334));
        assert_eq!(share_bp(1, 0), None);
        // 5,000 in 7: the preview equals the server schedule, the last row takes the remainder.
        let rows = with_balances(&plan(500_000, 7, d(2027, 1, 1)));
        assert_eq!(rows.len(), 7);
        assert_eq!(rows[0].amount.halalas(), 71_428);
        assert_eq!(rows[6].amount.halalas(), 71_432);
        assert_eq!(rows[6].balance_after.halalas(), 0);
        assert_eq!(rows[0].balance_after.halalas(), 428_572);
    }
}
