//! The named items of a run (card T-0180): the total columns of the run page opened into one column
//! per line code and kind. Read from the stored payslips, nothing is calculated again, so the
//! columns add up exactly to the run's totals. Codes are never merged by name.
//!
//! Each column carries its group (T-0235): the fixed pay of the contract and of the employee's recurring
//! pay components, what was added this month, deductions, the employer's share. The group comes from the
//! item's own definition, never from its name; the totals of the groups per person and for the run are
//! sums of the same stored lines, so fixed pay + additions = gross, exactly.

use std::collections::{BTreeSet, HashMap, HashSet};

use access::Caller;
use db::TenantTx;
use kernel::{AppError, Money, Timestamp};
use serde::Serialize;
use uuid::Uuid;

use crate::calc::{LineKind, LineUnit, PayLine};
use crate::entry_names::{is_remembered, is_reserved_code};
use crate::exclusions::PayrollExclusionReason;
use crate::one_calculation::Calculation;
use crate::payslip_pdf::SYSTEM_LABELS;
use crate::payslips::{PayComponentName, Payslip, free_names};
use crate::reporting::printed_names;
use crate::{Payroll, RUN_READ};

/// Where an item of a run stands on the run page and in its Excel file (T-0235).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RunColumnGroup {
    /// An earning of the contract (BASIC, HOUSING, OTHER) or of a recurring pay component of the employee.
    FixedPay,
    /// Any other earning: overtime, entries of the month, days added, differences of earlier months,
    /// corrections, refunds.
    Addition,
    /// Every line of kind DEDUCTION.
    Deduction,
    /// The employer's share (kind EMPLOYER): not the employee's pay.
    Employer,
    /// Net and how it is paid. Never the group of an item: the band of the Excel file and the page.
    Payment,
}

/// The contract's own earnings.
const CONTRACT_CODES: [&str; 3] = ["BASIC", "HOUSING", "OTHER"];

/// One item of a run over all its payslips.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RunColumn {
    /// The line code. An employee's cell is the sum of his payslip `lines` with this `code` and `kind`.
    pub code: String,
    pub kind: LineKind,
    /// FIXED_PAY, ADDITION (both of kind EARNING), DEDUCTION or EMPLOYER (T-0235). Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub group: RunColumnGroup,
    /// The printed name, as on the payslip PDF. Two codes may carry the same name: never merge them.
    pub name_ar: String,
    /// As `name_ar`, in English (the Arabic name when there is no English one).
    pub name_en: String,
    /// The sum over the run.
    pub amount: Money,
    /// Payslips with this item.
    pub employee_count: i64,
}

/// The sums of the groups (T-0235). `fixed_pay` + `additions` = `gross`; `gross` − `deductions` = `net`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RunGroupTotals {
    /// The items of group FIXED_PAY: the total salary.
    pub fixed_pay: Money,
    /// The items of group ADDITION: the total additions.
    pub additions: Money,
    /// Every earning: the payslip's `gross_amount`.
    pub gross: Money,
    /// Every deduction: the payslip's `deduction_amount`.
    pub deductions: Money,
    /// The payslip's `net_amount` (may be negative).
    pub net: Money,
    /// The employer's share: the payslip's `employer_contribution`.
    pub employer: Money,
    /// The cost (T-0278): `fixed_pay` + `additions` − `deductions` + `employer`, that is `net` + `employer`. The
    /// employee's own share of the social insurance is one of the deductions, so it is not in this figure although
    /// the company pays it to the insurance. Left out only when the summary is `breakdown_withheld`.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "openapi", schema(nullable = false))]
    pub net_plus_employer: Option<Money>,
}

/// The sums of the groups of one payslip of the run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RunRowTotals {
    pub employee_id: Uuid,
    /// Why the run does not pay him (T-0278), as in listPayrollRunExclusions; null for somebody it pays. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub left_out: Option<PayrollExclusionReason>,
    pub totals: RunGroupTotals,
}

/// The named items of a run (T-0180). The amounts of kind EARNING add up exactly to the run's
/// `gross_total`, DEDUCTION to `deduction_total`, EMPLOYER to `employer_contribution_total`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RunColumns {
    pub run_id: Uuid,
    /// When the figures were calculated (T-0278); null before the first calculation. The whole answer is of this one
    /// calculation. An answer of listPayslips or getPayrollRunSummary with another value (compare for equality) is of
    /// another calculation: read both again. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub calculated_at: Option<Timestamp>,
    /// Earnings (FIXED_PAY before ADDITION), then deductions, then the employer's share; in each the system's
    /// own lines first, the others in payslip order.
    pub columns: Vec<RunColumn>,
    /// The sums of the groups over the run (T-0235): equal to the run's totals. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub totals: RunGroupTotals,
    /// The sums of the groups over the people the run pays (T-0278): the `rows` without `left_out`. With the rows that
    /// have it they add up to `totals`; equal to the summary's `in_run`. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub totals_in_run: RunGroupTotals,
    /// The sums of the groups of each payslip, by employee code (T-0235); match them to a payslip by
    /// `employee_id`. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub rows: Vec<RunRowTotals>,
}

/// Needs `payroll.run.read`. 404 unknown run; no columns before the first calculation.
pub async fn run_columns(
    module: &Payroll,
    caller: &Caller<'_>,
    run_id: Uuid,
) -> Result<RunColumns, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RUN_READ).await?;
    let calculation = Calculation::read(&mut tx, run_id).await?;
    let columns = columns_in(&mut tx, &calculation).await?;
    tx.commit().await?;
    Ok(columns)
}

/// The columns of one calculation of a run, in the caller's transaction (no permission check): what [`run_columns`]
/// answers and the run summary reads (T-0244).
pub(crate) async fn columns_in(
    tx: &mut TenantTx,
    calculation: &Calculation,
) -> Result<RunColumns, AppError> {
    let payslips = calculation.payslips.as_slice();
    let groups = Groups::read(tx, payslips).await?;
    let mut columns = columns_of(payslips, &groups);
    let codes: BTreeSet<String> = columns.iter().map(|c| c.code.clone()).collect();
    let codes: Vec<String> = codes.into_iter().collect();
    let names: HashMap<String, PayComponentName> = printed_names(tx, &codes, &free_names(payslips))
        .await?
        .into_iter()
        .map(|name| (name.code.clone(), name))
        .collect();
    for column in &mut columns {
        if let Some(name) = names.get(&column.code) {
            column.name_ar.clone_from(&name.name_ar);
            column.name_en.clone_from(&name.name_en);
        }
    }
    let rows = rows_of(calculation, &groups);
    Ok(RunColumns {
        run_id: calculation.run.id,
        calculated_at: calculation.run.calculated_at,
        columns,
        totals: sum_of_rows(&rows),
        totals_in_run: sum_of_rows(rows.iter().filter(|row| calculation.pays(row))),
        rows,
    })
}

/// The sums of the groups over everybody of a calculation, and over the people it pays: the `totals` and
/// `totals_in_run` of [`columns_in`].
pub(crate) async fn totals_in(
    tx: &mut TenantTx,
    calculation: &Calculation,
) -> Result<(RunGroupTotals, RunGroupTotals), AppError> {
    let groups = Groups::read(tx, &calculation.payslips).await?;
    let rows = rows_of(calculation, &groups);
    Ok((
        sum_of_rows(&rows),
        sum_of_rows(rows.iter().filter(|row| calculation.pays(row))),
    ))
}

/// The sums of the groups of each payslip.
fn rows_of(calculation: &Calculation, groups: &Groups) -> Vec<RunRowTotals> {
    calculation
        .payslips
        .iter()
        .map(|slip| RunRowTotals {
            employee_id: slip.employee_id,
            left_out: calculation.left_out.get(&slip.employee_id).copied(),
            totals: groups.totals_of(slip),
        })
        .collect()
}

/// The group of every item (code and kind) of some payslips.
#[derive(Debug, Clone, Default)]
pub(crate) struct Groups(HashMap<(String, LineKind), RunColumnGroup>);

impl Groups {
    /// Reads which codes of these payslips are the company's recurring pay components.
    pub(crate) async fn read(tx: &mut TenantTx, payslips: &[Payslip]) -> Result<Self, AppError> {
        let codes: BTreeSet<&str> = payslips
            .iter()
            .flat_map(|slip| &slip.lines)
            .filter(|line| line.kind == LineKind::Earning)
            .map(|line| line.code.as_str())
            .collect();
        let codes: Vec<String> = codes.into_iter().map(str::to_owned).collect();
        let components: Vec<(String,)> = sqlx::query_as(
            "SELECT DISTINCT code FROM payroll_pay_components WHERE tenant_id = $1 AND code = ANY($2)",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(&codes)
        .fetch_all(&mut **tx)
        .await
        .map_err(crate::query_failed("read pay component codes"))?;
        let components: HashSet<String> = components.into_iter().map(|(code,)| code).collect();
        Ok(Self::of(payslips, &components))
    }

    /// `components` = the codes the company has recurring pay components of.
    pub(crate) fn of(payslips: &[Payslip], components: &HashSet<String>) -> Self {
        let mut counted: HashMap<(String, LineKind), bool> = HashMap::new();
        for line in payslips.iter().flat_map(|slip| &slip.lines) {
            *counted.entry((line.code.clone(), line.kind)).or_default() |= by_month_days(line);
        }
        Groups(
            counted
                .into_iter()
                .map(|((code, kind), counted)| {
                    let group = group_of(&code, kind, counted, components);
                    ((code, kind), group)
                })
                .collect(),
        )
    }

    pub(crate) fn of_line(&self, line: &PayLine) -> RunColumnGroup {
        self.get(&line.code, line.kind)
    }

    pub(crate) fn get(&self, code: &str, kind: LineKind) -> RunColumnGroup {
        self.0
            .get(&(code.to_owned(), kind))
            .copied()
            .unwrap_or_else(|| group_of(code, kind, false, &HashSet::new()))
    }

    /// The sums of the groups of one payslip.
    pub(crate) fn totals_of(&self, slip: &Payslip) -> RunGroupTotals {
        let earnings_of = |group: RunColumnGroup| -> i64 {
            slip.lines
                .iter()
                .filter(|line| line.kind == LineKind::Earning && self.of_line(line) == group)
                .map(|line| line.amount)
                .sum()
        };
        RunGroupTotals {
            fixed_pay: Money::from_halalas(earnings_of(RunColumnGroup::FixedPay)),
            additions: Money::from_halalas(earnings_of(RunColumnGroup::Addition)),
            gross: slip.gross_amount,
            deductions: slip.deduction_amount,
            net: slip.net_amount,
            employer: slip.employer_contribution,
            net_plus_employer: Some(cost_of(slip.net_amount, slip.employer_contribution)),
        }
    }
}

/// A line the calculation pays for the days of the employment: how it writes the contract's earnings and the
/// recurring components. An entry of the month is never written so, so a component deleted since keeps its
/// group on the payslips that paid it.
fn by_month_days(line: &PayLine) -> bool {
    line.quantity.is_some() && line.unit == Some(LineUnit::Days)
}

/// The group of an item. An earning is fixed pay when it is the contract's own, or a code that only a
/// recurring pay component can carry (no code of the calculation, no remembered entry name) and either the
/// company has such a component or the calculation paid it for the days of the month.
fn group_of(
    code: &str,
    kind: LineKind,
    by_month_days: bool,
    components: &HashSet<String>,
) -> RunColumnGroup {
    match kind {
        LineKind::Employer => RunColumnGroup::Employer,
        LineKind::Deduction => RunColumnGroup::Deduction,
        LineKind::Earning if CONTRACT_CODES.contains(&code) => RunColumnGroup::FixedPay,
        LineKind::Earning
            if !is_reserved_code(code)
                && !is_remembered(code)
                && (by_month_days || components.contains(code)) =>
        {
            RunColumnGroup::FixedPay
        }
        LineKind::Earning => RunColumnGroup::Addition,
    }
}

/// What a payslip costs: earnings + additions − deductions (= the net) + the employer's share.
fn cost_of(net: Money, employer: Money) -> Money {
    Money::from_halalas(net.halalas() + employer.halalas())
}

/// The sums of the groups over `rows`.
fn sum_of_rows<'a>(rows: impl IntoIterator<Item = &'a RunRowTotals>) -> RunGroupTotals {
    let rows: Vec<&RunGroupTotals> = rows.into_iter().map(|row| &row.totals).collect();
    let sum = |pick: fn(&RunGroupTotals) -> Money| {
        Money::from_halalas(rows.iter().map(|totals| pick(totals).halalas()).sum())
    };
    let (net, employer) = (sum(|t| t.net), sum(|t| t.employer));
    RunGroupTotals {
        fixed_pay: sum(|t| t.fixed_pay),
        additions: sum(|t| t.additions),
        gross: sum(|t| t.gross),
        deductions: sum(|t| t.deductions),
        net,
        employer,
        net_plus_employer: Some(cost_of(net, employer)),
    }
}

/// The columns without their names.
fn columns_of(payslips: &[Payslip], groups: &Groups) -> Vec<RunColumn> {
    let mut columns: Vec<RunColumn> = Vec::new();
    let mut place: HashMap<(&str, LineKind), usize> = HashMap::new();
    for payslip in payslips {
        let mut counted: BTreeSet<usize> = BTreeSet::new();
        for line in &payslip.lines {
            let at = *place
                .entry((line.code.as_str(), line.kind))
                .or_insert_with(|| {
                    columns.push(RunColumn {
                        code: line.code.clone(),
                        kind: line.kind,
                        group: groups.of_line(line),
                        name_ar: String::new(),
                        name_en: String::new(),
                        amount: Money::from_halalas(0),
                        employee_count: 0,
                    });
                    columns.len() - 1
                });
            let column = &mut columns[at];
            column.amount = Money::from_halalas(column.amount.halalas() + line.amount);
            if counted.insert(at) {
                column.employee_count += 1;
            }
        }
    }
    let system = |code: &str| {
        SYSTEM_LABELS
            .iter()
            .position(|(c, _, _)| *c == code)
            .unwrap_or(usize::MAX)
    };
    // Stable: what has no place of its own keeps the payslip order.
    columns.sort_by_key(|c| (c.kind, c.group, system(&c.code)));
    columns
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calc::PayLine;
    use crate::payslips::PayslipFacts;

    fn payslip(lines: &[(&str, LineKind, i64)]) -> Payslip {
        Payslip {
            work_days: crate::work_days::work_days(30, 30, true, &[], None),
            id: Uuid::nil(),
            run_id: Uuid::nil(),
            employee_id: Uuid::nil(),
            employee_code: "E1".to_owned(),
            gosi_regime: None,
            days_in_period: 30,
            employed_days: 30,
            gross_amount: Money::from_halalas(0),
            deduction_amount: Money::from_halalas(0),
            net_amount: Money::from_halalas(0),
            employer_contribution: Money::from_halalas(0),
            lines: lines
                .iter()
                .map(|(code, kind, amount)| PayLine {
                    code: (*code).to_owned(),
                    kind: *kind,
                    amount: *amount,
                    quantity: None,
                    quantity_x100: None,
                    unit: None,
                    rate_bp: None,
                    name_ar: None,
                    name_en: None,
                    overtime: None,
                    correction: None,
                })
                .collect(),
            facts: PayslipFacts {
                employment: None,
                attendance: None,
                deduction_limit: None,
                absent_days: 0,
                late_minutes: 0,
                unpaid_leave_days: 0,
                days_x100: None,
                early_leave_minutes: 0,
                short_minutes: 0,
                missing_punch_days: 0,
                overtime_minutes: 0,
                attendance_computed_to: None,
                carried_forward: Vec::new(),
            },
            warnings: Vec::new(),
            component_names: Vec::new(),
            payment: None,
            held_amount: None,
        }
    }

    /// As the calculation stores it: amounts by kind, the earnings of the contract and of components paid
    /// for the days of the month.
    fn stored(lines: &[(&str, LineKind, i64)], by_days: &[&str]) -> Payslip {
        let mut slip = payslip(lines);
        for line in &mut slip.lines {
            if by_days.contains(&line.code.as_str()) {
                line.quantity = Some(30);
                line.unit = Some(LineUnit::Days);
            }
        }
        let of = |kind: LineKind| -> i64 {
            slip.lines
                .iter()
                .filter(|l| l.kind == kind)
                .map(|l| l.amount)
                .sum()
        };
        let (gross, deductions, employer) = (
            of(LineKind::Earning),
            of(LineKind::Deduction),
            of(LineKind::Employer),
        );
        slip.gross_amount = Money::from_halalas(gross);
        slip.deduction_amount = Money::from_halalas(deductions);
        slip.net_amount = Money::from_halalas(gross - deductions);
        slip.employer_contribution = Money::from_halalas(employer);
        slip
    }

    #[test]
    fn the_group_comes_from_the_definition_of_the_item() {
        use LineKind::{Deduction, Earning, Employer};
        use RunColumnGroup::{Addition, Deduction as Taken, Employer as Company, FixedPay};
        let components: HashSet<String> = ["TRANSPORT", "PAY_1A2B", "BONUS", "OVERTIME", "NAME_X"]
            .into_iter()
            .map(str::to_owned)
            .collect();
        let none: HashSet<String> = HashSet::new();
        for (code, kind, by_days, known, group) in [
            ("BASIC", Earning, false, &none, FixedPay),
            ("HOUSING", Earning, true, &none, FixedPay),
            ("OTHER", Earning, true, &none, FixedPay),
            // A recurring component: the company has it, or the calculation paid it for the days.
            ("TRANSPORT", Earning, true, &components, FixedPay),
            ("PAY_1A2B", Earning, false, &components, FixedPay),
            ("PAY_DELETED", Earning, true, &none, FixedPay),
            // An entry of the month: never paid for the days, the company has no component of it.
            ("BONUS", Earning, false, &none, Addition),
            ("COMMISSION", Earning, false, &components, Addition),
            // Codes of the calculation and remembered names are never a component, whatever else is known.
            ("OVERTIME", Earning, false, &components, Addition),
            ("WORK_DAYS_ADDED", Earning, true, &none, Addition),
            (
                "ATTENDANCE_DIFFERENCE_2026_10",
                Earning,
                true,
                &none,
                Addition,
            ),
            ("CORRECTION_ADDED", Earning, false, &none, Addition),
            ("DISCIPLINARY_REFUND", Earning, false, &none, Addition),
            ("NAME_X", Earning, true, &components, Addition),
            ("TRANSPORT", Deduction, true, &components, Taken),
            ("ABSENCE", Deduction, true, &none, Taken),
            ("GOSI_EMPLOYER", Employer, false, &none, Company),
        ] {
            assert_eq!(group_of(code, kind, by_days, known), group, "{code}");
        }
    }

    #[test]
    fn the_groups_add_up_to_the_stored_payslip() {
        use LineKind::{Deduction, Earning, Employer};
        let slips = [
            stored(
                &[
                    ("BASIC", Earning, 1_000_001),
                    ("HOUSING", Earning, 250_000),
                    ("TRANSPORT", Earning, 60_003),
                    ("OVERTIME", Earning, 7_934),
                    ("BONUS", Earning, 10),
                    ("BONUS", Earning, 5),
                    ("GOSI_EMPLOYEE", Deduction, 121_875),
                    ("ABSENCE", Deduction, 33_334),
                    ("GOSI_EMPLOYER", Employer, 146_875),
                ],
                &["BASIC", "HOUSING", "TRANSPORT"],
            ),
            // Deductions above the gross: a negative net stays as stored.
            stored(
                &[("BASIC", Earning, 0), ("NAME_LOAN", Deduction, 9)],
                &["BASIC"],
            ),
            stored(&[], &[]),
        ];
        let groups = Groups::of(&slips, &HashSet::new());
        let rows: Vec<RunRowTotals> = slips
            .iter()
            .map(|slip| RunRowTotals {
                employee_id: slip.employee_id,
                left_out: None,
                totals: groups.totals_of(slip),
            })
            .collect();
        let first = rows[0].totals;
        assert_eq!(first.fixed_pay.halalas(), 1_310_004);
        assert_eq!(first.additions.halalas(), 7_949);
        assert_eq!(first.deductions.halalas(), 155_209);
        assert_eq!(first.employer.halalas(), 146_875);
        assert_eq!(rows[1].totals.net.halalas(), -9);
        assert_eq!(
            rows[2].totals,
            RunGroupTotals {
                net_plus_employer: Some(Money::from_halalas(0)),
                ..RunGroupTotals::default()
            }
        );
        for (row, slip) in rows.iter().zip(&slips) {
            let t = row.totals;
            assert_eq!(
                t.fixed_pay.halalas() + t.additions.halalas(),
                t.gross.halalas()
            );
            assert_eq!(t.gross, slip.gross_amount);
            assert_eq!(t.gross.halalas() - t.deductions.halalas(), t.net.halalas());
            assert_eq!(
                t.net_plus_employer.map(|cost| cost.halalas()),
                Some(
                    t.fixed_pay.halalas() + t.additions.halalas() - t.deductions.halalas()
                        + t.employer.halalas()
                )
            );
        }
        let run = sum_of_rows(&rows);
        assert_eq!(run.fixed_pay.halalas(), 1_310_004);
        assert_eq!(run.gross.halalas(), 1_317_953);
        assert_eq!(run.net.halalas(), 1_317_953 - 155_218);
        assert_eq!(
            run.net_plus_employer.map(|cost| cost.halalas()),
            Some(1_317_953 - 155_218 + 146_875)
        );
        // The columns of a group add up to the group.
        let columns = columns_of(&slips, &groups);
        let of = |group: RunColumnGroup| -> i64 {
            columns
                .iter()
                .filter(|c| c.group == group)
                .map(|c| c.amount.halalas())
                .sum()
        };
        assert_eq!(of(RunColumnGroup::FixedPay), run.fixed_pay.halalas());
        assert_eq!(of(RunColumnGroup::Addition), run.additions.halalas());
        assert_eq!(of(RunColumnGroup::Deduction), run.deductions.halalas());
        assert_eq!(of(RunColumnGroup::Employer), run.employer.halalas());
        // Fixed pay first, then the additions, the system's own lines first in each.
        let earnings: Vec<&str> = columns
            .iter()
            .filter(|c| c.kind == Earning)
            .map(|c| c.code.as_str())
            .collect();
        assert_eq!(
            earnings,
            ["BASIC", "HOUSING", "TRANSPORT", "OVERTIME", "BONUS"]
        );
    }

    #[test]
    fn one_column_per_code_and_kind() {
        use LineKind::{Deduction, Earning, Employer};
        let slips = [
            payslip(&[
                ("BASIC", Earning, 1_000),
                ("NAME_B", Deduction, 10),
                ("NAME_A", Deduction, 20),
                ("NAME_B", Deduction, 5),
                ("ABSENCE", Deduction, 7),
                ("GOSI_EMPLOYER", Employer, 90),
            ]),
            payslip(&[
                ("SAME", Deduction, 3),
                ("SAME", Earning, 4),
                ("BASIC", Earning, 2_000),
            ]),
            payslip(&[]),
        ];
        let columns = columns_of(&slips, &Groups::of(&slips, &HashSet::new()));
        let found: Vec<_> = columns
            .iter()
            .map(|c| {
                (
                    c.code.as_str(),
                    c.kind,
                    c.amount.halalas(),
                    c.employee_count,
                )
            })
            .collect();
        assert_eq!(
            found,
            [
                ("BASIC", Earning, 3_000, 2),
                ("SAME", Earning, 4, 1),
                ("ABSENCE", Deduction, 7, 1),
                ("NAME_B", Deduction, 15, 1),
                ("NAME_A", Deduction, 20, 1),
                ("SAME", Deduction, 3, 1),
                ("GOSI_EMPLOYER", Employer, 90, 1),
            ]
        );
        assert!(columns_of(&[], &Groups::default()).is_empty());
    }
}
