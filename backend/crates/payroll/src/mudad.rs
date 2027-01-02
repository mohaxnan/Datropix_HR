//! The Mudad pre-check of a run (card T-0244 S9a, knowledge/payroll-exports-and-part-time.md §3 R-MD-07 and §8.2):
//! before the bank file goes to the bank, the checks Mudad will run on the bank-processed file, as far as the system
//! can compute them, one finding per person and check. Read only: nothing is stored, nothing is sent, no GOSI or Mudad
//! call. The file the pre-check reads is the one [`crate::wps::export`] would make with the same wage type (same
//! people, same split), so a run can be checked before it is locked.
//!
//! | Code | Mudad (as the guide writes it) | Here |
//! |------|--------------------------------|------|
//! | NOT_SPLIT | total ≠ basic + housing + other − deductions → the row is refused | the payslip's lines do not add up |
//! | DEDUCTIONS_OVER_HALF | deductions above 50 % of total earnings → alert, to be justified | `value` = deductions, `limit` = half |
//! | BASIC_ABOVE_GOSI_WAGE | basic more than 20 % above the basic registered at GOSI (not for workers over 50) → violation | `limit` = GOSI basic × 1.2 |
//! | BASIC_BELOW_HALF_GOSI_WAGE | basic below 50 % of the wage registered at GOSI → violation | `limit` = half the whole GOSI wage (basic + housing + commission) |
//! | GOSI_WAGE_UNKNOWN | (a band above cannot be checked) | no registered GOSI wage on the employee (both bands), or only its total without the basic (the +20 % band; the 50 % band is checked) |
//!
//! The two bands compare different GOSI figures (knowledge/payroll-exports-and-part-time.md §11, T-0116 q788-1): the
//! +20 % band names the GOSI **basic** (R-MB-01), the 50 % band "the wage registered at GOSI" (R-MB-02), read as the
//! whole registered wage, the literal and stricter reading.
//! | NOT_IN_FILE | a registered worker without a paid row → "not paid", to be justified | `skip_reason` says why |
//! | PAID_TWICE | two wage payments in one month → alert | a locked run of another legal entity paid him this month |
//! | OVER_30_DAYS_SINCE_LAST_WAGE | more than 30 days since the last monthly wage → red alert | his last paid month is older than the previous one |
//! | CASH_NOT_EXEMPT | (wages go through a bank, Art. 90) | paid in cash while the company has no recorded exemption (any more) |
//!
//! Needs `payroll.run.read` (the reader sees every amount of the run anyway); no account or identity number is read.

use std::collections::{HashMap, HashSet};

use access::Caller;
use chrono::{Datelike, NaiveDate};
use db::TenantTx;
use kernel::{AppError, Money};
use serde::Serialize;
use uuid::Uuid;

use crate::group_rights::{GroupRight, on_run};
use crate::payments::not_to_send;
use crate::payslips::{Payslip, payslips_of};
use crate::runs::{PayrollRun, RunStatus, load};
use crate::wps::{SkipReason, Split, WageType, skip_reasons, split};
use crate::{Payroll, conflict, query_failed};

/// What Mudad will say of a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum MudadFindingCode {
    NotSplit,
    DeductionsOverHalf,
    BasicAboveGosiWage,
    BasicBelowHalfGosiWage,
    GosiWageUnknown,
    NotInFile,
    PaidTwice,
    #[serde(rename = "OVER_30_DAYS_SINCE_LAST_WAGE")]
    Over30DaysSinceLastWage,
    /// Recorded as paid in cash while the company has no recorded exemption from paying through a bank (d788-3).
    CashNotExempt,
}

/// How Mudad treats it (the guide's tables).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum MudadLevel {
    /// The row is refused.
    Error,
    /// A violation of the labour rules, to be justified.
    Violation,
    /// An alert.
    Alert,
    /// Not checked: a fact is missing in the system.
    Unchecked,
}

impl MudadFindingCode {
    pub const fn level(self) -> MudadLevel {
        match self {
            MudadFindingCode::NotSplit | MudadFindingCode::CashNotExempt => MudadLevel::Error,
            MudadFindingCode::BasicAboveGosiWage
            | MudadFindingCode::BasicBelowHalfGosiWage
            | MudadFindingCode::NotInFile => MudadLevel::Violation,
            MudadFindingCode::DeductionsOverHalf
            | MudadFindingCode::PaidTwice
            | MudadFindingCode::Over30DaysSinceLastWage => MudadLevel::Alert,
            MudadFindingCode::GosiWageUnknown => MudadLevel::Unchecked,
        }
    }
}

/// One finding about one person.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct MudadFinding {
    pub employee_id: Uuid,
    pub employee_code: String,
    pub code: MudadFindingCode,
    pub level: MudadLevel,
    /// The amount checked (halalas), when the check compares one.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub value: Option<Money>,
    /// The limit it was compared with (halalas).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub limit: Option<Money>,
    /// Only with NOT_IN_FILE: why the bank file leaves him out.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub skip_reason: Option<SkipReason>,
}

/// The people per finding code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct MudadCount {
    pub code: MudadFindingCode,
    pub level: MudadLevel,
    pub people: i64,
}

/// The pre-check of one run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct MudadCheck {
    pub run_id: Uuid,
    /// `YYYY-MM`.
    pub month: String,
    pub wage_type: WageType,
    /// People the bank file would pay.
    pub people_in_file: i64,
    /// By employee code, then code.
    pub findings: Vec<MudadFinding>,
    /// Only codes with people, in code order.
    pub counts: Vec<MudadCount>,
}

/// What one person's row is compared with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Person {
    split: Split,
    net: i64,
    /// `None` = in the file.
    left_out: Option<SkipReason>,
    /// The basic registered at GOSI; `None` when unknown (also on a row that holds only the total).
    gosi_basic: Option<i64>,
    /// The whole wage registered at GOSI.
    gosi_total: Option<i64>,
    over_fifty: bool,
    paid_elsewhere: bool,
    /// The last month paid before this run ends more than a month before it starts.
    gap: bool,
    /// Paid in cash although the company has no recorded cash exemption.
    cash_not_exempt: bool,
}

/// The findings of one person, in code order.
fn findings_of(person: &Person) -> Vec<(MudadFindingCode, Option<i64>, Option<i64>)> {
    use MudadFindingCode as C;
    let mut found = Vec::new();
    if let Some(reason) = person.left_out {
        // Paid already from this run: not "not paid".
        if reason != SkipReason::AlreadyPaid {
            found.push((C::NotInFile, None, None));
        }
        if reason == SkipReason::Cash && person.cash_not_exempt {
            found.push((C::CashNotExempt, None, None));
        }
        return found;
    }
    let parts = person.split;
    if parts.net() != person.net {
        found.push((C::NotSplit, Some(person.net), Some(parts.net())));
    }
    // deductions > 50 % of earnings  ⇔  2 × deductions > earnings.
    if 2 * parts.deductions > parts.earnings() {
        found.push((
            C::DeductionsOverHalf,
            Some(parts.deductions),
            Some(parts.earnings() / 2),
        ));
    }
    // basic > GOSI basic × 1.2  ⇔  5 × basic > 6 × GOSI basic (i128: no overflow on any i64).
    let basic = i128::from(parts.basic);
    match person.gosi_basic {
        Some(gosi_basic) => {
            if !person.over_fifty && parts.basic > 0 && 5 * basic > 6 * i128::from(gosi_basic) {
                found.push((
                    C::BasicAboveGosiWage,
                    Some(parts.basic),
                    Some(gosi_basic.saturating_mul(6) / 5),
                ));
            }
        }
        None => found.push((C::GosiWageUnknown, None, None)),
    }
    // basic < GOSI total / 2  ⇔  2 × basic < GOSI total.
    if let Some(gosi_total) = person.gosi_total
        && parts.basic > 0
        && 2 * basic < i128::from(gosi_total)
    {
        found.push((
            C::BasicBelowHalfGosiWage,
            Some(parts.basic),
            Some(gosi_total / 2),
        ));
    }
    if person.paid_elsewhere {
        found.push((C::PaidTwice, None, None));
    }
    if person.gap {
        found.push((C::Over30DaysSinceLastWage, None, None));
    }
    found
}

/// Full years between `birth` and `day`.
fn age_on(birth: NaiveDate, day: NaiveDate) -> i32 {
    let years = day.year() - birth.year();
    if (day.month(), day.day()) < (birth.month(), birth.day()) {
        years - 1
    } else {
        years
    }
}

/// Needs `payroll.run.read`. 404 unknown run; 409 `status` NOT_CALCULATED for a DRAFT run.
pub async fn check(
    module: &Payroll,
    caller: &Caller<'_>,
    run_id: Uuid,
    wage_type: WageType,
) -> Result<MudadCheck, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    on_run(&mut tx, caller, GroupRight::View, run_id).await?;
    let run = load(&mut tx, run_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    if run.status == RunStatus::Draft {
        return Err(conflict(
            "The run has no payslips yet: calculate it first.",
            "status",
            "NOT_CALCULATED",
        ));
    }
    let payslips = payslips_of(&mut tx, run_id, None).await?;
    let ids: Vec<Uuid> = payslips.iter().map(|p| p.employee_id).collect();
    let end = run.period_end.as_naive();
    // A prepared transfer has its own file: the person is in that one (T-0261).
    let mut left_out = not_to_send(&mut tx, run_id, None).await?;
    left_out.retain(|_, reason| *reason != SkipReason::InTransfer);
    let bank = people::payroll::bank_facts(&mut tx, &ids).await?;
    let facts = people::payroll::pay_facts(&mut tx, &ids, end).await?;
    let elsewhere = paid_elsewhere(&mut tx, &run, &ids).await?;
    let gaps = with_gap(&mut tx, &run, &ids).await?;
    let cash_exempt = tenancy::settings::pays_wages_in_cash(&mut tx).await?;
    tx.commit().await?;

    let mut findings = Vec::new();
    let mut in_file = 0i64;
    for payslip in &payslips {
        let person = person_of(
            payslip,
            wage_type,
            left_out.get(&payslip.employee_id).copied(),
            bank.get(&payslip.employee_id),
            facts.get(&payslip.employee_id),
            end,
        );
        let person = Person {
            paid_elsewhere: elsewhere.contains(&payslip.employee_id),
            gap: gaps.contains(&payslip.employee_id),
            cash_not_exempt: !cash_exempt,
            ..person
        };
        if person.left_out.is_none() {
            in_file += 1;
        }
        for (code, value, limit) in findings_of(&person) {
            findings.push(MudadFinding {
                employee_id: payslip.employee_id,
                employee_code: payslip.employee_code.clone(),
                code,
                level: code.level(),
                value: value.map(Money::from_halalas),
                limit: limit.map(Money::from_halalas),
                skip_reason: (code == MudadFindingCode::NotInFile)
                    .then_some(person.left_out)
                    .flatten(),
            });
        }
    }
    findings.sort_by(|a, b| (&a.employee_code, a.code).cmp(&(&b.employee_code, b.code)));
    let mut by_code: HashMap<MudadFindingCode, HashSet<Uuid>> = HashMap::new();
    for finding in &findings {
        by_code
            .entry(finding.code)
            .or_default()
            .insert(finding.employee_id);
    }
    let mut counts: Vec<MudadCount> = by_code
        .into_iter()
        .map(|(code, people)| MudadCount {
            code,
            level: code.level(),
            people: i64::try_from(people.len()).unwrap_or(i64::MAX),
        })
        .collect();
    counts.sort_by_key(|count| count.code);
    Ok(MudadCheck {
        run_id,
        month: run.month,
        wage_type,
        people_in_file: in_file,
        findings,
        counts,
    })
}

/// One person as the bank file would carry him (the same reasons as [`crate::wps::export`]).
fn person_of(
    payslip: &Payslip,
    wage_type: WageType,
    paid: Option<SkipReason>,
    bank: Option<&people::payroll::BankFacts>,
    facts: Option<&people::payroll::PayFacts>,
    end: NaiveDate,
) -> Person {
    let parts = split(payslip, wage_type);
    let destination = bank.map_or(
        people::payroll_details::SalaryDestination::BankAccountKsa,
        |b| b.destination,
    );
    let left_out = paid.or_else(|| {
        skip_reasons(
            payslip.net_amount,
            destination,
            bank.is_some_and(|b| b.account_complete),
            bank.is_some_and(|b| b.has_id_number),
        )
        .first()
        .copied()
    });
    Person {
        split: parts,
        net: payslip.net_amount.halalas(),
        left_out,
        gosi_total: facts.and_then(|f| f.gosi_registered_wage),
        // The basic only with its total (the table CHECK keeps them together; a lone basic is never read).
        gosi_basic: facts
            .filter(|f| f.gosi_registered_wage.is_some())
            .and_then(|f| f.gosi_registered_basic),
        over_fifty: facts
            .and_then(|f| f.birth_date)
            .is_some_and(|birth| age_on(birth, end) > 50),
        paid_elsewhere: false,
        gap: false,
        cash_not_exempt: false,
    }
}

/// The people of `ids` paid this month by a LOCKED run of another legal entity.
async fn paid_elsewhere(
    tx: &mut TenantTx,
    run: &PayrollRun,
    ids: &[Uuid],
) -> Result<HashSet<Uuid>, AppError> {
    let rows: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT p.employee_id FROM payroll_payslips p \
         JOIN payroll_runs r ON r.tenant_id = p.tenant_id AND r.id = p.run_id \
         WHERE p.tenant_id = $1 AND r.period_start = $2 AND r.id <> $3 AND r.status = 'LOCKED' \
           AND p.net_amount > 0 AND p.employee_id = ANY($4)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run.period_start.as_naive())
    .bind(run.id)
    .bind(ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read payslips of the month elsewhere"))?;
    Ok(rows.into_iter().collect())
}

/// The people of `ids` whose last paid month (a LOCKED run before this one) ended more than a day before this run
/// starts: the month before was not paid (more than 30 days since the last wage).
async fn with_gap(
    tx: &mut TenantTx,
    run: &PayrollRun,
    ids: &[Uuid],
) -> Result<HashSet<Uuid>, AppError> {
    let rows: Vec<Uuid> = sqlx::query_scalar(
        "SELECT p.employee_id FROM payroll_payslips p \
         JOIN payroll_runs r ON r.tenant_id = p.tenant_id AND r.id = p.run_id \
         WHERE p.tenant_id = $1 AND r.status = 'LOCKED' AND r.period_start < $2 AND p.net_amount > 0 \
           AND p.employee_id = ANY($3) \
         GROUP BY p.employee_id HAVING max(r.period_end) < $2 - 1",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run.period_start.as_naive())
    .bind(ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the last paid month"))?;
    Ok(rows.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use MudadFindingCode as C;

    fn paid(basic: i64, housing: i64, other: i64, deductions: i64) -> Person {
        let split = Split {
            basic,
            housing,
            other,
            deductions,
        };
        Person {
            split,
            net: split.net(),
            left_out: None,
            gosi_basic: Some(basic),
            gosi_total: Some(basic + housing),
            over_fifty: false,
            paid_elsewhere: false,
            gap: false,
            cash_not_exempt: false,
        }
    }

    fn codes(person: &Person) -> Vec<MudadFindingCode> {
        findings_of(person)
            .into_iter()
            .map(|(code, ..)| code)
            .collect()
    }

    #[test]
    fn a_clean_row_has_no_finding() {
        assert!(codes(&paid(1_000_000, 250_000, 0, 121_875)).is_empty());
    }

    #[test]
    fn deductions_above_half_of_the_earnings() {
        // Earnings 10 000, deductions 5 000: exactly half is no alert; one halala more is.
        assert!(codes(&paid(1_000_000, 0, 0, 500_000)).is_empty());
        let over = paid(1_000_000, 0, 0, 500_001);
        assert_eq!(codes(&over), [C::DeductionsOverHalf]);
        assert_eq!(
            findings_of(&over)[0],
            (C::DeductionsOverHalf, Some(500_001), Some(500_000))
        );
    }

    #[test]
    fn the_basic_wage_against_the_gosi_wage() {
        let at = |basic: i64, gosi: i64, over_fifty: bool| Person {
            gosi_basic: Some(gosi),
            gosi_total: Some(gosi),
            over_fifty,
            ..paid(basic, 0, 0, 0)
        };
        // 20 % above is allowed, more is a violation; not for a worker over 50.
        assert!(codes(&at(1_200_000, 1_000_000, false)).is_empty());
        assert_eq!(
            codes(&at(1_200_001, 1_000_000, false)),
            [C::BasicAboveGosiWage]
        );
        assert!(codes(&at(1_200_001, 1_000_000, true)).is_empty());
        // Below half of the GOSI wage.
        assert!(codes(&at(500_000, 1_000_000, false)).is_empty());
        assert_eq!(
            codes(&at(499_999, 1_000_000, false)),
            [C::BasicBelowHalfGosiWage]
        );
        let unknown = Person {
            gosi_basic: None,
            gosi_total: None,
            ..paid(1_000_000, 0, 0, 0)
        };
        assert_eq!(codes(&unknown), [C::GosiWageUnknown]);
    }

    /// GOSI registered basic 10 000 + housing 2 500 (q788-1, knowledge §11.2 / §11.3).
    fn registered(basic: i64) -> Person {
        Person {
            gosi_basic: Some(1_000_000),
            gosi_total: Some(1_250_000),
            ..paid(basic, 0, 0, 0)
        }
    }

    #[test]
    fn a_basic_above_the_gosi_basic_by_more_than_a_fifth_is_flagged_even_inside_the_total() {
        // WPS basic 14 000: above 12 000 (GOSI basic × 1.2), below 15 000 (the total × 1.2) → Mudad flags it.
        let over = registered(1_400_000);
        assert_eq!(codes(&over), [C::BasicAboveGosiWage]);
        assert_eq!(
            findings_of(&over)[0],
            (C::BasicAboveGosiWage, Some(1_400_000), Some(1_200_000))
        );
    }

    #[test]
    fn a_basic_inside_the_band_of_the_gosi_basic_is_not_flagged() {
        // 12 000 = exactly GOSI basic × 1.2; basic + housing (12 500 + 0) would not change it either.
        assert!(codes(&registered(1_200_000)).is_empty());
        // A worker whose basic + housing (paid) is above the band, the basic alone inside it.
        let person = Person {
            gosi_basic: Some(1_000_000),
            gosi_total: Some(1_250_000),
            ..paid(1_150_000, 300_000, 0, 0)
        };
        assert!(codes(&person).is_empty());
    }

    #[test]
    fn the_half_band_compares_with_the_whole_registered_wage_at_its_edge() {
        // Half of 12 500 = 6 250: exactly half is no violation, one halala less is.
        assert!(codes(&registered(625_000)).is_empty());
        let below = registered(624_999);
        assert_eq!(codes(&below), [C::BasicBelowHalfGosiWage]);
        assert_eq!(
            findings_of(&below)[0],
            (C::BasicBelowHalfGosiWage, Some(624_999), Some(625_000))
        );
    }

    #[test]
    fn a_row_with_only_the_old_total_leaves_the_fifth_band_unchecked() {
        let old = |basic: i64| Person {
            gosi_basic: None,
            gosi_total: Some(1_250_000),
            ..paid(basic, 0, 0, 0)
        };
        // Above any band: not guessed, reported as not checked.
        assert_eq!(codes(&old(2_000_000)), [C::GosiWageUnknown]);
        assert_eq!(C::GosiWageUnknown.level(), MudadLevel::Unchecked);
        // The half band still runs on the total.
        assert_eq!(
            codes(&old(600_000)),
            [C::GosiWageUnknown, C::BasicBelowHalfGosiWage]
        );
    }

    #[test]
    fn people_not_in_the_file_paid_twice_or_after_a_gap() {
        let cash = Person {
            left_out: Some(SkipReason::Cash),
            ..paid(1_000_000, 0, 0, 0)
        };
        assert_eq!(codes(&cash), [C::NotInFile]);
        // d788-3: cash without the company's recorded exemption (or after it was removed) is an error.
        let not_exempt = Person {
            cash_not_exempt: true,
            ..cash
        };
        assert_eq!(codes(&not_exempt), [C::NotInFile, C::CashNotExempt]);
        assert_eq!(C::CashNotExempt.level(), MudadLevel::Error);
        let already = Person {
            left_out: Some(SkipReason::AlreadyPaid),
            ..paid(1_000_000, 0, 0, 0)
        };
        assert!(codes(&already).is_empty());
        let both = Person {
            paid_elsewhere: true,
            gap: true,
            ..paid(1_000_000, 0, 0, 0)
        };
        assert_eq!(codes(&both), [C::PaidTwice, C::Over30DaysSinceLastWage]);
        let wrong = Person {
            net: 1,
            ..paid(1_000_000, 0, 0, 0)
        };
        assert_eq!(codes(&wrong), [C::NotSplit]);
        assert_eq!(C::NotSplit.level(), MudadLevel::Error);
        assert_eq!(C::NotInFile.level(), MudadLevel::Violation);
    }

    #[test]
    fn age_is_counted_in_full_years() {
        let day = |y, m, d| NaiveDate::from_ymd_opt(y, m, d).unwrap();
        assert_eq!(age_on(day(1976, 12, 1), day(2026, 11, 30)), 49);
        assert_eq!(age_on(day(1976, 11, 30), day(2026, 11, 30)), 50);
        assert_eq!(age_on(day(1975, 11, 30), day(2026, 11, 30)), 51);
    }
}
