//! The named items of a run (card T-0180): the total columns of the run page opened into one column
//! per line code and kind. Read from the stored payslips, nothing is calculated again, so the
//! columns add up exactly to the run's totals. Codes are never merged by name.
//!
//! Each column carries its group (T-0235): the fixed pay of the contract and of the employee's recurring
//! pay components, what was added this month, deductions, the employer's share. The group comes from the
//! item's own definition, never from its name; the totals of the groups per person and for the run are
//! sums of the same stored lines, so fixed pay + additions = gross, exactly.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use access::Caller;
use db::TenantTx;
use kernel::{AppError, Money, Timestamp};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::Payroll;
use crate::calc::{
    JOINER_DIFFERENCE_BASIC, LineKind, LineUnit, PAID_LEAVE_BASIC, PayLine, SALARY_CHANGE_BASIC,
    is_joiner_difference, is_part_of_component, is_salary_change,
};
use crate::entry_names::{is_remembered, is_reserved_code};
use crate::entry_ways::OutsideRunAmount;
use crate::exclusions::PayrollExclusionReason;
use crate::group_rights::{GroupRight, on_run};
use crate::loan_columns::{LoanTypes, RunColumnLoanType, RunRowLoanType};
use crate::one_calculation::Calculation;
use crate::pay_items::{PayItem, PayItemKind};
use crate::payslip_pdf::SYSTEM_LABELS;
use crate::payslips::{PayComponentName, Payslip, column_names, words_of};
use crate::reporting::printed_names;

/// Where an item of a run stands on the run page and in its Excel file (T-0235).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RunColumnGroup {
    /// An earning of the contract (BASIC, HOUSING, OTHER) or of a recurring pay component of the employee, and what a
    /// joiner is not paid of them for the days before (JOINER_DIFFERENCE_BASIC, JOINER_DIFFERENCE_ALLOWANCE, below zero;
    /// T-0278 S7), and the days of annual leave shown apart from them (PAID_LEAVE_BASIC, PAID_LEAVE_ALLOWANCE; T-0280 S7): the
    /// total is what is paid. Last the basic salary and the allowances of earlier months ([`RunColumnPart`]).
    FixedPay,
    /// Any other earning: overtime, entries of the month, days added, differences of earlier months
    /// and corrections without a [`RunColumnPart`], refunds.
    Addition,
    /// Every line of kind DEDUCTION.
    Deduction,
    /// The employer's share (kind EMPLOYER): not the employee's pay.
    Employer,
    /// Net and how it is paid. Never the group of an item: the band of the Excel file and the page.
    Payment,
}

/// The fixed pay that money of an earlier month belongs to (T-0278): BASIC = the basic salary, ALLOWANCES = an allowance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RunColumnPart {
    Basic,
    Allowances,
}

impl RunColumnPart {
    /// Of a line that pays `code` of an earlier month. `None`: no fixed pay (days and hours).
    pub(crate) fn of(code: &str) -> Option<Self> {
        if code == "BASIC" {
            return Some(Self::Basic);
        }
        // The calculation paid it for the days of its month, as this month's fixed pay.
        let fixed = code != crate::salary_preview::DAYS_AND_HOURS
            && group_of(code, LineKind::Earning, true, &HashSet::new()) == RunColumnGroup::FixedPay;
        fixed.then_some(Self::Allowances)
    }

    /// The name of the column of this part of the item `name`.
    fn name_of(self, name: &str, ar: bool) -> String {
        let part = match (self, ar) {
            (Self::Basic, true) => "الراتب الأساسي",
            (Self::Basic, false) => "basic salary",
            (Self::Allowances, true) => "البدلات",
            (Self::Allowances, false) => "allowances",
        };
        format!("{name}: {part}")
    }
}

/// The name of the column of `part` of the item `name`.
pub(crate) fn part_name(name: &str, part: Option<RunColumnPart>, ar: bool) -> String {
    part.map_or_else(|| name.to_owned(), |part| part.name_of(name, ar))
}

/// The contract's own earnings.
const CONTRACT_CODES: [&str; 3] = ["BASIC", "HOUSING", "OTHER"];

/// One item of a run over all its payslips.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RunColumn {
    /// The line code. An employee's cell is the sum of his payslip `lines` with this `code` and `kind` and the `part` as their
    /// `column_part`. One code may have up to three columns: without a part, BASIC and ALLOWANCES.
    pub code: String,
    /// Only of EARLIER_MONTH_PAY and CORRECTION_ADDED (T-0278): the lines with this `column_part`, in group FIXED_PAY, and the name
    /// says which part it is. Null = the lines without one, and every other item. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub part: Option<RunColumnPart>,
    pub kind: LineKind,
    /// FIXED_PAY, ADDITION (both of kind EARNING), DEDUCTION or EMPLOYER (T-0235). Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub group: RunColumnGroup,
    /// The printed name, as on the payslip PDF. Two codes may carry the same name: never merge them.
    pub name_ar: String,
    /// As `name_ar`, in English (the Arabic name when there is no English one).
    pub name_en: String,
    /// The sum over the run; below zero for JOINER_DIFFERENCE_BASIC and JOINER_DIFFERENCE_ALLOWANCE, and it can be for
    /// SALARY_CHANGE_BASIC and SALARY_CHANGE_ALLOWANCE.
    pub amount: Money,
    /// Payslips with this item.
    pub employee_count: i64,
    /// Only of LOAN_INSTALLMENT, ADVANCE_RECOVERY and LOAN_PAYOUT, and empty for every other item: its parts by loan type, which add
    /// up to `amount`. By Arabic name, the part without a type last. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub loan_types: Vec<RunColumnLoanType>,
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
    /// `fixed_pay` without the basic wage (BASIC, PAID_LEAVE_BASIC, JOINER_DIFFERENCE_BASIC, SALARY_CHANGE_BASIC, and every line with
    /// `column_part` BASIC): the total allowances (T-0278 S10). Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub allowances: Money,
    /// What the month costs the company (T-0278 S10, T-0280 s3w-12): earnings + additions without `loan_payouts` − deductions
    /// without `loan_installments` + the employer's share. Money lent and money that comes back are no cost, so
    /// `cost` = `net` + `employer` − `loan_payouts` + `loan_installments`. The employee's own social insurance share is among
    /// the deductions, so it is not in it although the company pays it over too. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub cost: Money,
    /// Loans paid out with the salary (LOAN_PAYOUT), part of `additions` and no cost. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub loan_payouts: Money,
    /// Installments of loans and advances taken back (LOAN_INSTALLMENT, ADVANCE_RECOVERY), part of `deductions`; they do not
    /// lower the cost. An advance that HR gave as an ordinary addition is not known as a loan: it counts as cost when it is
    /// given, and its ADVANCE_RECOVERY does not take it out again. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub loan_installments: Money,
}

/// The fixed pay that is no allowance.
const BASIC_CODES: [&str; 4] = [
    "BASIC",
    PAID_LEAVE_BASIC,
    JOINER_DIFFERENCE_BASIC,
    SALARY_CHANGE_BASIC,
];

impl RunGroupTotals {
    /// The cost, see [`RunGroupTotals::cost`]. The one place it is calculated.
    pub(crate) fn net_plus_employer(&self) -> Money {
        Money::from_halalas(
            self.fixed_pay.halalas() + self.additions.halalas() - self.deductions.halalas()
                + self.employer.halalas()
                - self.loan_payouts.halalas()
                + self.loan_installments.halalas(),
        )
    }
}

/// The sums of the groups of one payslip of the run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RunRowTotals {
    pub employee_id: Uuid,
    /// Why the run does not pay him (T-0278), as in listPayrollRunExclusions; null for somebody it pays. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub left_out: Option<PayrollExclusionReason>,
    pub totals: RunGroupTotals,
    /// What he gets by hand outside the run (T-0280), the amounts above zero: in none of `totals`. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub outside_run: Money,
    /// What was recorded too much for him by hand (T-0280), never below zero: not taken off `outside_run`, and nothing takes it
    /// back by itself. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub outside_run_excess: Money,
    /// The notes of the payroll team on him in this run (T-0280 S5); 0 on the caller's own row. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub note_count: i64,
    /// His parts of the columns with `loan_types`, by code; a type he does not have is not here. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub loan_types: Vec<RunRowLoanType>,
}

/// An addition recorded in the run and paid by hand outside it (T-0280), over all its payslips. It is no column of the run: no
/// total, cost or net has it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RunOutsideItem {
    pub code: String,
    pub name_ar: String,
    /// The Arabic name when there is no English one.
    pub name_en: String,
    /// What is to be paid by hand: the amounts above zero, one per person.
    pub amount: Money,
    /// The people `amount` is for.
    pub employee_count: i64,
    /// What was recorded too much by hand, when a later change took more overtime back than it gave: the amounts below zero,
    /// without their sign. Not taken off `amount`, and nothing takes it back by itself. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub excess: Money,
    /// The people `excess` is of. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub excess_employee_count: i64,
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
    /// The other pay items of the company in use (T-0278 S10), as in listPayItems without those that are off: nobody in this
    /// calculation has them, also not outside the run, so `amount` and `employee_count` are 0. Allowances, additions, deductions. Empty before the
    /// first calculation. The Excel file of the table refuses them (NOT_IN_RUN). Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub items_nobody_has: Vec<RunColumn>,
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
    /// What was recorded in the run and is paid by hand outside it (T-0280), by code: shown beside the run, in none of its
    /// figures. Whether it was handed over is in the outside payments of the run. Empty when there is none. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub outside_run: Vec<RunOutsideItem>,
    /// What is to be paid by hand: the sum of `amount` of `outside_run`. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub outside_run_total: Money,
    /// What was recorded too much by hand: the sum of `excess` of `outside_run`, never below zero. It is not taken off
    /// `outside_run_total`, and nothing takes it back by itself. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub outside_run_excess: Money,
    /// Of `outside_run_total`, what belongs to the people the run leaves out (the `rows` with `left_out`). Leaving somebody out
    /// stops his salary only: these amounts are outside the run, so nothing here holds them back. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub outside_run_left_out: Money,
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
    on_run(&mut tx, caller, GroupRight::View, run_id).await?;
    let calculation = Calculation::read(&mut tx, run_id).await?;
    let mut columns = columns_in(&mut tx, &calculation).await?;
    let notes = crate::run_notes::counts(&mut tx, caller, run_id).await?;
    for row in &mut columns.rows {
        row.note_count = notes.get(&row.employee_id).copied().unwrap_or(0);
    }
    if columns.calculated_at.is_some() {
        columns.items_nobody_has = items_nobody_has(module, &mut tx, &columns).await?;
    }
    tx.commit().await?;
    Ok(columns)
}

/// The pay items in use that are not among the columns or outside the run, each code and kind once: an allowance and an addition
/// may share a code.
/// Names only: nothing about a person, a basis or its note.
async fn items_nobody_has(
    module: &Payroll,
    tx: &mut TenantTx,
    columns: &RunColumns,
) -> Result<Vec<RunColumn>, AppError> {
    let outside: HashSet<&str> = columns
        .outside_run
        .iter()
        .map(|one| one.code.as_str())
        .collect();
    let mut in_use = crate::pay_items::in_use(module, tx).await?;
    in_use
        .retain(|item| item.kind != PayItemKind::Addition || !outside.contains(item.code.as_str()));
    Ok(others_than(&columns.columns, in_use))
}

fn others_than(columns: &[RunColumn], in_use: Vec<PayItem>) -> Vec<RunColumn> {
    let mut others: Vec<RunColumn> = Vec::new();
    for item in in_use {
        let (kind, group) = match item.kind {
            PayItemKind::Allowance => (LineKind::Earning, RunColumnGroup::FixedPay),
            PayItemKind::Addition => (LineKind::Earning, RunColumnGroup::Addition),
            PayItemKind::Deduction => (LineKind::Deduction, RunColumnGroup::Deduction),
        };
        if columns
            .iter()
            .chain(&others)
            .any(|column| column.code == item.code && column.kind == kind)
        {
            continue;
        }
        others.push(RunColumn {
            name_en: item.name_en.unwrap_or_else(|| item.name_ar.clone()),
            name_ar: item.name_ar,
            code: item.code,
            part: None,
            kind,
            group,
            amount: Money::from_halalas(0),
            employee_count: 0,
            loan_types: Vec::new(),
        });
    }
    others
}

/// The columns of one calculation of a run, in the caller's transaction (no permission check): what [`run_columns`]
/// answers and the run summary reads (T-0244).
pub(crate) async fn columns_in(
    tx: &mut TenantTx,
    calculation: &Calculation,
) -> Result<RunColumns, AppError> {
    let groups = Groups::read(tx, &calculation.payslips).await?;
    columns_with(tx, calculation, &groups).await
}

/// [`columns_in`] with the groups of the items given: of a part of the people, whose own lines may not tell them.
pub(crate) async fn columns_with(
    tx: &mut TenantTx,
    calculation: &Calculation,
    groups: &Groups,
) -> Result<RunColumns, AppError> {
    let payslips = calculation.payslips.as_slice();
    let mut columns = columns_of(payslips, groups);
    let codes: BTreeSet<String> = columns.iter().map(|c| c.code.clone()).collect();
    let codes: Vec<String> = codes.into_iter().collect();
    let names: HashMap<String, PayComponentName> =
        printed_names(tx, &codes, &column_names(payslips), words_of(payslips))
            .await?
            .into_iter()
            .map(|name| (name.code.clone(), name))
            .collect();
    for column in &mut columns {
        if let Some(name) = names.get(&column.code) {
            column.name_ar = part_name(&name.name_ar, column.part, true);
            column.name_en = part_name(&name.name_en, column.part, false);
        }
    }
    groups.loan_types.fill(&mut columns, payslips);
    let rows = rows_of(calculation, groups);
    Ok(RunColumns {
        run_id: calculation.run.id,
        calculated_at: calculation.run.calculated_at,
        columns,
        items_nobody_has: Vec::new(),
        totals: sum_of_rows(&rows),
        totals_in_run: sum_of_rows(rows.iter().filter(|row| calculation.pays(row))),
        outside_run: outside_items(payslips),
        outside_run_total: Money::from_halalas(rows.iter().map(|r| r.outside_run.halalas()).sum()),
        outside_run_excess: Money::from_halalas(
            rows.iter().map(|r| r.outside_run_excess.halalas()).sum(),
        ),
        outside_run_left_out: Money::from_halalas(
            rows.iter()
                .filter(|row| !calculation.pays(row))
                .map(|row| row.outside_run.halalas())
                .sum(),
        ),
        rows,
    })
}

/// The sums of the groups over everybody of a calculation, and over the people it pays: the `totals` and
/// `totals_in_run` of [`columns_in`].
pub(crate) fn totals_with(
    calculation: &Calculation,
    groups: &Groups,
) -> (RunGroupTotals, RunGroupTotals) {
    let rows = rows_of(calculation, groups);
    (
        sum_of_rows(&rows),
        sum_of_rows(rows.iter().filter(|row| calculation.pays(row))),
    )
}

/// The sums of the groups of each payslip.
fn rows_of(calculation: &Calculation, groups: &Groups) -> Vec<RunRowTotals> {
    calculation
        .payslips
        .iter()
        .map(|slip| {
            let outside = OutsideSum::of(&slip.facts.outside_run);
            RunRowTotals {
                employee_id: slip.employee_id,
                left_out: calculation.left_out.get(&slip.employee_id).copied(),
                totals: groups.totals_of(slip),
                outside_run: Money::from_halalas(outside.due),
                outside_run_excess: Money::from_halalas(outside.excess),
                note_count: 0,
                loan_types: groups.loan_types.of_slip(slip),
            }
        })
        .collect()
}

/// What one person gets outside the run and what was recorded too much for him, in halalas. An amount is the sum of one code, as in
/// the outside payments. The two are never set off: nobody takes the excess back from what is handed over (s3m4-1).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct OutsideSum {
    pub due: i64,
    /// Never below zero.
    pub excess: i64,
}

impl OutsideSum {
    /// `outside` = of one person in one run.
    pub(crate) fn of(outside: &[OutsideRunAmount]) -> Self {
        let mut sum = Self::default();
        for amount in by_code(outside).into_values() {
            sum.due += amount.max(0);
            sum.excess += (-amount).max(0);
        }
        sum
    }
}

fn by_code(outside: &[OutsideRunAmount]) -> BTreeMap<&str, i64> {
    let mut amounts = BTreeMap::new();
    for one in outside {
        *amounts.entry(one.code.as_str()).or_default() += one.amount;
    }
    amounts
}

/// One payslip per person, as a calculation has them.
fn outside_items(payslips: &[Payslip]) -> Vec<RunOutsideItem> {
    let mut items: BTreeMap<&str, RunOutsideItem> = BTreeMap::new();
    for slip in payslips {
        for one in &slip.facts.outside_run {
            items.entry(&one.code).or_insert_with(|| RunOutsideItem {
                code: one.code.clone(),
                name_ar: one.name_ar.clone(),
                name_en: one.name_en.clone(),
                amount: Money::from_halalas(0),
                employee_count: 0,
                excess: Money::from_halalas(0),
                excess_employee_count: 0,
            });
        }
        for (code, amount) in by_code(&slip.facts.outside_run) {
            let Some(item) = items.get_mut(code) else {
                continue;
            };
            if amount > 0 {
                item.amount = Money::from_halalas(item.amount.halalas() + amount);
                item.employee_count += 1;
            } else if amount < 0 {
                item.excess = Money::from_halalas(item.excess.halalas() - amount);
                item.excess_employee_count += 1;
            }
        }
    }
    items.into_values().collect()
}

/// What the items of some payslips are, beyond their lines.
#[derive(Debug, Clone, Default)]
pub(crate) struct Groups {
    /// The group of every item (code and kind).
    of_items: HashMap<(String, LineKind), RunColumnGroup>,
    /// The types of the loans behind them.
    pub(crate) loan_types: LoanTypes,
}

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
        Ok(Self {
            loan_types: LoanTypes::read(tx, payslips).await?,
            ..Self::of(payslips, &components)
        })
    }

    /// `components` = the codes the company has recurring pay components of.
    pub(crate) fn of(payslips: &[Payslip], components: &HashSet<String>) -> Self {
        let mut counted: HashMap<(String, LineKind), bool> = HashMap::new();
        for line in payslips.iter().flat_map(|slip| &slip.lines) {
            *counted.entry((line.code.clone(), line.kind)).or_default() |= by_month_days(line);
        }
        Groups {
            of_items: counted
                .into_iter()
                .map(|((code, kind), counted)| {
                    let group = group_of(&code, kind, counted, components);
                    ((code, kind), group)
                })
                .collect(),
            loan_types: LoanTypes::default(),
        }
    }

    pub(crate) fn of_line(&self, line: &PayLine) -> RunColumnGroup {
        self.get(&line.code, line.kind, line.column_part)
    }

    /// The group of the column of `code`, `kind` and `part`.
    pub(crate) fn get(
        &self,
        code: &str,
        kind: LineKind,
        part: Option<RunColumnPart>,
    ) -> RunColumnGroup {
        if kind == LineKind::Earning && part.is_some() {
            return RunColumnGroup::FixedPay;
        }
        self.of_items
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
        let basic: i64 = slip
            .lines
            .iter()
            .filter(|line| line.kind == LineKind::Earning)
            .filter(|line| BASIC_CODES.contains(&line.code.as_str()) || line.is_basic_pay())
            .map(|line| line.amount)
            .sum();
        let fixed_pay = earnings_of(RunColumnGroup::FixedPay);
        let loans = |kind: LineKind, is: fn(&str) -> bool| -> Money {
            let lines = slip.lines.iter();
            let of = lines.filter(|line| line.kind == kind && is(&line.code));
            Money::from_halalas(of.map(|line| line.amount).sum())
        };
        let mut totals = RunGroupTotals {
            fixed_pay: Money::from_halalas(fixed_pay),
            allowances: Money::from_halalas(fixed_pay - basic),
            additions: Money::from_halalas(earnings_of(RunColumnGroup::Addition)),
            gross: slip.gross_amount,
            deductions: slip.deduction_amount,
            net: slip.net_amount,
            employer: slip.employer_contribution,
            cost: Money::from_halalas(0),
            loan_payouts: loans(LineKind::Earning, |code| {
                code == loans::run_payout::LINE_CODE
            }),
            loan_installments: loans(LineKind::Deduction, loans::payroll::is_line_code),
        };
        totals.cost = totals.net_plus_employer();
        totals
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
        LineKind::Earning if CONTRACT_CODES.contains(&code) || is_part_of_component(code) => {
            RunColumnGroup::FixedPay
        }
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

/// The sums of the groups over `rows`.
fn sum_of_rows<'a>(rows: impl IntoIterator<Item = &'a RunRowTotals>) -> RunGroupTotals {
    let rows: Vec<&RunGroupTotals> = rows.into_iter().map(|row| &row.totals).collect();
    let sum = |pick: fn(&RunGroupTotals) -> Money| {
        Money::from_halalas(rows.iter().map(|totals| pick(totals).halalas()).sum())
    };
    RunGroupTotals {
        fixed_pay: sum(|t| t.fixed_pay),
        additions: sum(|t| t.additions),
        gross: sum(|t| t.gross),
        deductions: sum(|t| t.deductions),
        net: sum(|t| t.net),
        employer: sum(|t| t.employer),
        allowances: sum(|t| t.allowances),
        cost: sum(|t| t.cost),
        loan_payouts: sum(|t| t.loan_payouts),
        loan_installments: sum(|t| t.loan_installments),
    }
}

/// The columns without their names.
fn columns_of(payslips: &[Payslip], groups: &Groups) -> Vec<RunColumn> {
    let mut columns: Vec<RunColumn> = Vec::new();
    let mut place: HashMap<(&str, LineKind, Option<RunColumnPart>), usize> = HashMap::new();
    for payslip in payslips {
        let mut counted: BTreeSet<usize> = BTreeSet::new();
        for line in &payslip.lines {
            let at = *place
                .entry((line.code.as_str(), line.kind, line.column_part))
                .or_insert_with(|| {
                    columns.push(RunColumn {
                        code: line.code.clone(),
                        part: line.column_part,
                        kind: line.kind,
                        group: groups.of_line(line),
                        name_ar: String::new(),
                        name_en: String::new(),
                        amount: Money::from_halalas(0),
                        employee_count: 0,
                        loan_types: Vec::new(),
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
    // Stable: what has no place of its own keeps the payslip order. The days of annual leave and, last, the days
    // before joining close the fixed pay of the month; the pay of earlier months comes after it.
    columns.sort_by_key(|c| {
        (
            c.kind,
            c.group,
            c.part.is_some(),
            is_part_of_component(&c.code),
            is_joiner_difference(&c.code),
            is_salary_change(&c.code),
            system(&c.code),
            c.part,
        )
    });
    columns
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// q994-6: an allowance and an addition of one code are one column.
    #[test]
    fn a_code_of_two_kinds_of_earning_is_listed_once() {
        let item = |kind: PayItemKind, code: &str| crate::pay_items::ready_for_tests(kind, code);
        let in_use = vec![
            item(PayItemKind::Allowance, "FOOD"),
            item(PayItemKind::Addition, "FOOD"),
            item(PayItemKind::Deduction, "FOOD"),
            item(PayItemKind::Addition, "BONUS"),
        ];
        let others = others_than(&[], in_use.clone());
        let keys = |columns: &[RunColumn]| -> Vec<(String, LineKind, RunColumnGroup)> {
            columns
                .iter()
                .map(|column| (column.code.clone(), column.kind, column.group))
                .collect()
        };
        let expected = [
            ("FOOD", LineKind::Earning, RunColumnGroup::FixedPay),
            ("FOOD", LineKind::Deduction, RunColumnGroup::Deduction),
            ("BONUS", LineKind::Earning, RunColumnGroup::Addition),
        ]
        .map(|(code, kind, group)| (code.to_owned(), kind, group));
        assert_eq!(keys(&others), expected);
        // What the run has is not repeated either.
        assert_eq!(keys(&others_than(&others[..2], in_use)), expected[2..]);
    }
    use crate::calc::PayLine;
    use crate::payslips::PayslipFacts;

    pub(crate) fn payslip(lines: &[(&str, LineKind, i64)]) -> Payslip {
        Payslip {
            work_days: crate::work_days::work_days(30, 30, true, &[], None, Default::default()),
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
                    earlier_month: None,
                    column_part: None,
                    of_code: None,
                    formula: None,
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
                sources: Vec::new(),
                component_names: Vec::new(),
                formula_stops: Vec::new(),
                insurable_wage: None,
                insurable_commission: None,
                gosi_basis: None,
                gosi_reduction: None,
                gosi_branches: Vec::new(),
                outside_run: Vec::new(),
                salary_changes: Vec::new(),
                words: 1,
            },
            warnings: Vec::new(),
            component_names: Vec::new(),
            payment: None,
            held_amount: None,
            social_insurance: None,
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
            ("LOAN_PAYOUT", Earning, false, &components, Addition),
            ("EARLIER_MONTH_PAY", Earning, false, &none, Addition),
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
                outside_run: Money::from_halalas(0),
                outside_run_excess: Money::from_halalas(0),
                note_count: 0,
                loan_types: Vec::new(),
            })
            .collect();
        let first = rows[0].totals;
        assert_eq!(first.fixed_pay.halalas(), 1_310_004);
        assert_eq!(first.additions.halalas(), 7_949);
        assert_eq!(first.deductions.halalas(), 155_209);
        assert_eq!(first.employer.halalas(), 146_875);
        assert_eq!(rows[1].totals.net.halalas(), -9);
        assert_eq!(rows[2].totals, RunGroupTotals::default());
        for (row, slip) in rows.iter().zip(&slips) {
            let t = row.totals;
            assert_eq!(
                t.fixed_pay.halalas() + t.additions.halalas(),
                t.gross.halalas()
            );
            assert_eq!(t.gross, slip.gross_amount);
            assert_eq!(t.gross.halalas() - t.deductions.halalas(), t.net.halalas());
            assert_eq!(
                t.net_plus_employer().halalas(),
                t.net.halalas() + t.employer.halalas()
            );
        }
        let run = sum_of_rows(&rows);
        assert_eq!(run.fixed_pay.halalas(), 1_310_004);
        assert_eq!(run.gross.halalas(), 1_317_953);
        assert_eq!(run.net.halalas(), 1_317_953 - 155_218);
        assert_eq!(
            run.net_plus_employer().halalas(),
            1_317_953 - 155_218 + 146_875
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

    /// s3m4-1: 300.00 to hand over and 50.00 recorded too much are two figures, on one person and on two.
    #[test]
    fn what_was_recorded_too_much_is_not_taken_off_what_is_to_be_paid() {
        let amount = |code: &str, amount: i64| OutsideRunAmount {
            code: code.to_owned(),
            name_ar: "بند تجريبي".to_owned(),
            name_en: "Synthetic item".to_owned(),
            amount,
            correction: None,
            minutes: None,
            overtime: None,
            formula: None,
        };
        let person = |amounts: Vec<OutsideRunAmount>| {
            let mut slip = payslip(&[]);
            slip.facts.outside_run = amounts;
            slip
        };
        let of = |slip: &Payslip| {
            let sum = OutsideSum::of(&slip.facts.outside_run);
            (sum.due, sum.excess)
        };
        let shown = |slips: &[Payslip]| -> Vec<(String, i64, i64, i64, i64)> {
            outside_items(slips)
                .into_iter()
                .map(|item| {
                    (
                        item.code,
                        item.amount.halalas(),
                        item.employee_count,
                        item.excess.halalas(),
                        item.excess_employee_count,
                    )
                })
                .collect()
        };
        let one = person(vec![amount("BONUS", 30_000), amount("DIFFERENCE", -5_000)]);
        assert_eq!(of(&one), (30_000, 5_000));
        assert_eq!(
            shown(&[one]),
            [
                ("BONUS".to_owned(), 30_000, 1, 0, 0),
                ("DIFFERENCE".to_owned(), 0, 0, 5_000, 1)
            ]
        );
        // The same item, of two people.
        let two = [
            person(vec![amount("DIFFERENCE", 30_000)]),
            person(vec![amount("DIFFERENCE", -5_000)]),
        ];
        assert_eq!(two.each_ref().map(of), [(30_000, 0), (0, 5_000)]);
        assert_eq!(
            shown(&two),
            [("DIFFERENCE".to_owned(), 30_000, 1, 5_000, 1)]
        );
        // Entries of one item of one person are one amount, as where its payment is recorded.
        let same = person(vec![amount("BONUS", 30_000), amount("BONUS", -5_000)]);
        assert_eq!(of(&same), (25_000, 0));
        assert_eq!(shown(&[same]), [("BONUS".to_owned(), 25_000, 1, 0, 0)]);
        assert_eq!(of(&person(Vec::new())), (0, 0));
    }

    /// s3w-12: 10,000 + a loan of 3,000 paid out − 500 and 200 taken back − 100 absence + 1,175 of the employer.
    #[test]
    fn money_lent_and_returned_is_no_cost() {
        use LineKind::{Deduction, Earning, Employer};
        let slips = [stored(
            &[
                ("BASIC", Earning, 1_000_000),
                ("LOAN_PAYOUT", Earning, 300_000),
                ("LOAN_INSTALLMENT", Deduction, 50_000),
                ("ADVANCE_RECOVERY", Deduction, 20_000),
                ("ABSENCE", Deduction, 10_000),
                ("GOSI_EMPLOYER", Employer, 117_500),
            ],
            &["BASIC"],
        )];
        let t = Groups::of(&slips, &HashSet::new()).totals_of(&slips[0]);
        assert_eq!(t.cost.halalas(), 1_000_000 - 10_000 + 117_500);
        assert_eq!(t.loan_payouts.halalas(), 300_000);
        assert_eq!(t.loan_installments.halalas(), 70_000);
        // The rest is as before, and the two sums lead from the cost to the net.
        assert_eq!(t.additions.halalas(), 300_000);
        assert_eq!(t.deductions.halalas(), 80_000);
        assert_eq!(t.net.halalas(), 1_220_000);
        assert_eq!(
            t.cost.halalas() - t.employer.halalas() + t.loan_payouts.halalas()
                - t.loan_installments.halalas(),
            t.net.halalas()
        );
        let row = RunRowTotals {
            outside_run: Money::from_halalas(0),
            outside_run_excess: Money::from_halalas(0),
            employee_id: slips[0].employee_id,
            left_out: None,
            totals: t,
            note_count: 0,
            loan_types: Vec::new(),
        };
        assert_eq!(
            sum_of_rows([&row, &row]).cost.halalas(),
            2 * t.cost.halalas()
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

    /// T-0278 S7: two columns for the days before joining, at the end of the fixed pay, whose total is what is paid.
    #[test]
    fn the_days_before_joining_are_two_columns_of_the_fixed_pay() {
        use crate::calc::{JoinerDifference, joiner_lines};
        let slip = |difference| {
            let mut slip = stored(&[("BASIC", LineKind::Earning, 696_129 - 10_000)], &[]);
            slip.lines = joiner_lines(difference);
            slip
        };
        let slips = [
            slip(JoinerDifference::OwnLines),
            stored(&[("BASIC", LineKind::Earning, 500_000)], &["BASIC"]),
        ];
        let groups = Groups::of(&slips, &HashSet::new());
        let found: Vec<_> = columns_of(&slips, &groups)
            .into_iter()
            .map(|c| (c.code, c.group, c.amount.halalas(), c.employee_count))
            .collect();
        let of = |code: &str, group, amount, people| (code.to_owned(), group, amount, people);
        assert_eq!(
            found,
            [
                of("BASIC", RunColumnGroup::FixedPay, 1_500_000, 2),
                of("HOUSING", RunColumnGroup::FixedPay, 250_000, 1),
                of("TRANSPORT", RunColumnGroup::FixedPay, 60_000, 1),
                of(
                    "JOINER_DIFFERENCE_BASIC",
                    RunColumnGroup::FixedPay,
                    -483_871,
                    1
                ),
                of(
                    "JOINER_DIFFERENCE_ALLOWANCE",
                    RunColumnGroup::FixedPay,
                    -120_968 - 29_032,
                    1
                ),
                of("BONUS", RunColumnGroup::Addition, 10_000, 1),
            ]
        );
        let own = groups.totals_of(&slips[0]);
        assert_eq!(own.fixed_pay.halalas(), 516_129 + 129_032 + 30_968);
        assert_eq!(own.additions.halalas(), 10_000);
        let in_pay = [slip(JoinerDifference::InPay)];
        let groups = Groups::of(&in_pay, &HashSet::new());
        assert_eq!(groups.totals_of(&in_pay[0]), own);
    }

    /// T-0280 S7: two columns for the days of annual leave, in the fixed pay after its components.
    #[test]
    fn annual_leave_is_two_columns_of_the_fixed_pay() {
        use crate::calc::{PaidLeaveDifference, leave_lines};
        let slip = |difference| {
            let mut slip = stored(&[("BASIC", LineKind::Earning, 1_310_000)], &[]);
            slip.lines = leave_lines(difference);
            slip
        };
        let slips = [slip(PaidLeaveDifference::OwnLines)];
        let groups = Groups::of(&slips, &HashSet::new());
        let columns = columns_of(&slips, &groups);
        let found: Vec<_> = columns
            .iter()
            .map(|c| (c.code.as_str(), c.group, c.amount.halalas()))
            .collect();
        let fixed = RunColumnGroup::FixedPay;
        assert_eq!(
            found,
            [
                ("BASIC", fixed, 666_667),
                ("HOUSING", fixed, 166_667),
                ("TRANSPORT", fixed, 40_000),
                ("PAID_LEAVE_BASIC", fixed, 333_333),
                ("PAID_LEAVE_ALLOWANCE", fixed, 83_333 + 20_000),
                ("BONUS", RunColumnGroup::Addition, 10_000),
            ]
        );
        let own = groups.totals_of(&slips[0]);
        assert_eq!(own.allowances.halalas(), 310_000);
        let in_pay = [slip(PaidLeaveDifference::InPay)];
        let groups = Groups::of(&in_pay, &HashSet::new());
        assert_eq!(groups.totals_of(&in_pay[0]), own);
    }

    /// A line of an earlier month as the calculation writes it now: `code` is what it pays, `None` the whole of it.
    pub(crate) fn of_earlier(line_code: &str, code: Option<&str>, amount: i64) -> PayLine {
        PayLine {
            column_part: code.and_then(RunColumnPart::of),
            ..crate::calc::line(line_code, LineKind::Earning, amount)
        }
    }

    /// T-0278: one person with every kind of pay of an earlier month.
    pub(crate) fn of_earlier_months() -> Payslip {
        use LineKind::{Deduction, Earning, Employer};
        let (pay, raise) = ("EARLIER_MONTH_PAY", "CORRECTION_ADDED");
        let mut slip = stored(&[], &[]);
        slip.lines = vec![
            crate::calc::line("BASIC", Earning, 600_000),
            crate::calc::line("HOUSING", Earning, 150_000),
            crate::calc::line("OVERTIME", Earning, 7),
            of_earlier(pay, Some("BASIC"), 200_001),
            of_earlier(pay, Some("HOUSING"), 50_002),
            of_earlier(pay, Some("PHONE"), 3),
            of_earlier(raise, Some("BASIC"), 70_000),
            of_earlier(raise, Some("HOUSING"), 10_000),
            of_earlier(raise, Some("DAYS_AND_HOURS"), 400),
            of_earlier(raise, None, 9_000),
            crate::calc::line("CORRECTION_DEDUCTED", Deduction, 30_000),
            crate::calc::line("GOSI_EMPLOYER", Employer, 11),
        ];
        let sum = |kind| -> i64 {
            let lines = slip.lines.iter().filter(|line| line.kind == kind);
            lines.map(|line| line.amount).sum()
        };
        let (gross, deductions, employer) = (sum(Earning), sum(Deduction), sum(Employer));
        slip.gross_amount = Money::from_halalas(gross);
        slip.deduction_amount = Money::from_halalas(deductions);
        slip.net_amount = Money::from_halalas(gross - deductions);
        slip.employer_contribution = Money::from_halalas(employer);
        slip
    }

    /// The same payslip, calculated before the lines had a part.
    pub(crate) fn as_before(slip: &Payslip) -> Payslip {
        let mut slip = slip.clone();
        for line in &mut slip.lines {
            line.column_part = None;
        }
        slip
    }

    /// T-0278: every amount of an earlier month is in exactly one column, and the columns add up to gross and net.
    #[test]
    fn the_pay_of_earlier_months_stands_in_the_fixed_pay_by_its_part() {
        use RunColumnGroup::{Addition, Deduction as Taken, FixedPay};
        use RunColumnPart::{Allowances, Basic};
        let (pay, raise) = ("EARLIER_MONTH_PAY", "CORRECTION_ADDED");
        let now = of_earlier_months();
        let old = as_before(&now);
        let shown =
            |slips: &[Payslip]| -> Vec<(String, Option<RunColumnPart>, RunColumnGroup, i64, i64)> {
                let groups = Groups::of(slips, &HashSet::new());
                let columns = columns_of(slips, &groups);
                let all: RunGroupTotals = {
                    let of: Vec<_> = slips.iter().map(|slip| groups.totals_of(slip)).collect();
                    for (slip, totals) in slips.iter().zip(&of) {
                        assert_eq!(
                            totals.fixed_pay.halalas() + totals.additions.halalas(),
                            slip.gross_amount.halalas()
                        );
                    }
                    let sum = |pick: fn(&RunGroupTotals) -> Money| {
                        Money::from_halalas(of.iter().map(|one| pick(one).halalas()).sum())
                    };
                    RunGroupTotals {
                        fixed_pay: sum(|t| t.fixed_pay),
                        additions: sum(|t| t.additions),
                        gross: sum(|t| t.gross),
                        deductions: sum(|t| t.deductions),
                        net: sum(|t| t.net),
                        ..RunGroupTotals::default()
                    }
                };
                let of = |group| -> i64 {
                    let columns = columns.iter().filter(|column| column.group == group);
                    columns.map(|column| column.amount.halalas()).sum()
                };
                assert_eq!(of(FixedPay), all.fixed_pay.halalas());
                assert_eq!(of(Addition), all.additions.halalas());
                assert_eq!(of(FixedPay) + of(Addition), all.gross.halalas());
                assert_eq!(of(FixedPay) + of(Addition) - of(Taken), all.net.halalas());
                // The cells as the page reads them: each line is in one column.
                for line in slips.iter().flat_map(|slip| &slip.lines) {
                    let has = |c: &&RunColumn| {
                        (c.code.as_str(), c.kind, c.part)
                            == (line.code.as_str(), line.kind, line.column_part)
                    };
                    assert_eq!(columns.iter().filter(has).count(), 1, "{}", line.code);
                }
                columns
                    .into_iter()
                    .filter(|c| [pay, raise, "CORRECTION_DEDUCTED"].contains(&c.code.as_str()))
                    .map(|c| {
                        (
                            c.code,
                            c.part,
                            c.group,
                            c.amount.halalas(),
                            c.employee_count,
                        )
                    })
                    .collect()
            };
        let of = |code: &str, part, group, amount, people| {
            (code.to_owned(), part, group, amount, people)
        };
        let taken = |people| of("CORRECTION_DEDUCTED", None, Taken, 30_000 * people, people);
        assert_eq!(
            shown(std::slice::from_ref(&now)),
            [
                of(raise, Some(Basic), FixedPay, 70_000, 1),
                of(raise, Some(Allowances), FixedPay, 10_000, 1),
                of(pay, Some(Basic), FixedPay, 200_001, 1),
                of(pay, Some(Allowances), FixedPay, 50_005, 1),
                of(raise, None, Addition, 9_400, 1),
                taken(1),
            ]
        );
        // Calculated before: as it looked then.
        assert_eq!(
            shown(std::slice::from_ref(&old)),
            [
                of(raise, None, Addition, 89_400, 1),
                of(pay, None, Addition, 250_006, 1),
                taken(1),
            ]
        );
        // Both in one run: still nothing twice and nothing missing.
        assert_eq!(shown(&[now.clone(), old.clone()]).len(), 7);

        let groups = Groups::of(&[now.clone(), old.clone()], &HashSet::new());
        let (own, then) = (groups.totals_of(&now), groups.totals_of(&old));
        assert_eq!(own.fixed_pay.halalas(), 750_000 + 250_006 + 80_000);
        assert_eq!(own.allowances.halalas(), 150_000 + 50_005 + 10_000);
        assert_eq!(own.additions.halalas(), 7 + 9_400);
        assert_eq!(then.fixed_pay.halalas(), 750_000);
        assert_eq!(then.allowances.halalas(), 150_000);
        // The money itself does not move.
        let same: [fn(&RunGroupTotals) -> Money; 5] = [
            |t| t.gross,
            |t| t.deductions,
            |t| t.net,
            |t| t.employer,
            |t| t.cost,
        ];
        for pick in same {
            assert_eq!(pick(&own), pick(&then));
        }
    }

    /// What is no fixed pay never gets a part, and a payslip of before is read without one.
    #[test]
    fn only_the_basic_salary_and_allowances_are_parts() {
        use RunColumnPart::{Allowances, Basic};
        for (code, part) in [
            ("BASIC", Some(Basic)),
            ("HOUSING", Some(Allowances)),
            ("TRANSPORT", Some(Allowances)),
            ("PAY_1A2B", Some(Allowances)),
            ("DAYS_AND_HOURS", None),
            ("OVERTIME", None),
            ("WORK_DAYS_ADDED", None),
            ("NAME_X", None),
        ] {
            assert_eq!(RunColumnPart::of(code), part, "{code}");
        }
        let now = of_earlier("EARLIER_MONTH_PAY", Some("BASIC"), 5);
        let mut stored = serde_json::to_value(&now).unwrap();
        assert_eq!(stored["column_part"], "BASIC");
        assert_eq!(
            serde_json::from_value::<PayLine>(stored.clone()).unwrap(),
            now
        );
        stored.as_object_mut().unwrap().remove("column_part");
        let old: PayLine = serde_json::from_value(stored).unwrap();
        assert_eq!(old.column_part, None);
        let none = serde_json::to_value(&old).unwrap();
        assert!(none.get("column_part").is_none());
    }
}
