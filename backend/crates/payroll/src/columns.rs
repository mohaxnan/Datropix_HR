//! The named items of a run (card T-0180): the total columns of the run page opened into one column
//! per line code and kind. Read from the stored payslips, nothing is calculated again, so the
//! columns add up exactly to the run's totals. Codes are never merged by name.

use std::collections::{BTreeSet, HashMap};

use access::Caller;
use kernel::{AppError, Money};
use serde::Serialize;
use uuid::Uuid;

use crate::calc::LineKind;
use crate::payslip_pdf::SYSTEM_LABELS;
use crate::payslips::{PayComponentName, Payslip, free_names, payslips_of};
use crate::reporting::printed_names;
use crate::runs::load;
use crate::{Payroll, RUN_READ};

/// One item of a run over all its payslips.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RunColumn {
    /// The line code. An employee's cell is the sum of his payslip `lines` with this `code` and `kind`.
    pub code: String,
    pub kind: LineKind,
    /// The printed name, as on the payslip PDF. Two codes may carry the same name: never merge them.
    pub name_ar: String,
    /// As `name_ar`, in English (the Arabic name when there is no English one).
    pub name_en: String,
    /// The sum over the run.
    pub amount: Money,
    /// Payslips with this item.
    pub employee_count: i64,
}

/// The named items of a run (T-0180). The amounts of kind EARNING add up exactly to the run's
/// `gross_total`, DEDUCTION to `deduction_total`, EMPLOYER to `employer_contribution_total`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RunColumns {
    pub run_id: Uuid,
    /// Earnings, then deductions, then the employer's share; in each the system's own lines first, the
    /// others in payslip order.
    pub columns: Vec<RunColumn>,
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
    load(&mut tx, run_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    let payslips = payslips_of(&mut tx, run_id, None).await?;
    let mut columns = columns_of(&payslips);
    let codes: BTreeSet<String> = columns.iter().map(|c| c.code.clone()).collect();
    let codes: Vec<String> = codes.into_iter().collect();
    let names: HashMap<String, PayComponentName> =
        printed_names(&mut tx, &codes, &free_names(&payslips))
            .await?
            .into_iter()
            .map(|name| (name.code.clone(), name))
            .collect();
    tx.commit().await?;
    for column in &mut columns {
        if let Some(name) = names.get(&column.code) {
            column.name_ar.clone_from(&name.name_ar);
            column.name_en.clone_from(&name.name_en);
        }
    }
    Ok(RunColumns { run_id, columns })
}

/// The columns without their names.
fn columns_of(payslips: &[Payslip]) -> Vec<RunColumn> {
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
    columns.sort_by_key(|c| (c.kind, system(&c.code)));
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
        }
    }

    #[test]
    fn one_column_per_code_and_kind() {
        use LineKind::{Deduction, Earning, Employer};
        let columns = columns_of(&[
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
        ]);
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
        assert!(columns_of(&[]).is_empty());
    }
}
