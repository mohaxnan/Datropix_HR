//! A column of a loan per loan type (T-0280): every instalment has the line code of its rule, so two types of one rule are one
//! column of the run. Which type a part of it is of comes from the records behind the line (`PayslipSource`), and the type from the
//! loan itself, by the names it has now. Nothing is stored for it and no amount of the run changes: the parts of a column add up to it.
//!
//! What no loan stands behind is a part of its own without a type: an advance taken back by an entry of the month, which has the line
//! code of the loans module too, and a payslip calculated before the records were kept (T-0278).

use std::collections::{BTreeMap, BTreeSet, HashMap};

use db::TenantTx;
use kernel::{AppError, Money};
use loans::types::LoanTypeRef;
use serde::Serialize;
use uuid::Uuid;

use crate::calc::LineKind;
use crate::columns::RunColumn;
use crate::payslips::{Payslip, PayslipSourceKind};

/// A part of a column of a loan: the instalments or payouts of one loan type.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RunColumnLoanType {
    /// Null = what no loan is on record for: an entry typed by hand, or a payslip calculated before the records were kept.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub loan_type_id: Option<Uuid>,
    /// The name the type has now; of the part without a type, the name of the column and that it is without one. Two types may carry
    /// the same name. In a column of LOAN_PAYOUT it is the name of the type alone too; the file of the table writes «صرف …» / "… paid out".
    pub name_ar: String,
    pub name_en: String,
    /// The sum over the run.
    pub amount: Money,
    /// Payslips with this part.
    pub employee_count: i64,
}

/// One part of a loan column of one person.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RunRowLoanType {
    /// The line code: LOAN_INSTALLMENT, ADVANCE_RECOVERY or LOAN_PAYOUT.
    pub code: String,
    /// Null as in `RunColumnLoanType`.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub loan_type_id: Option<Uuid>,
    pub amount: Money,
}

/// A line of a loan: an instalment taken back, or the loan paid out with the run.
pub(crate) fn is_of_loans(code: &str, kind: LineKind) -> bool {
    match kind {
        LineKind::Deduction => loans::payroll::is_line_code(code),
        LineKind::Earning => code == loans::run_payout::LINE_CODE,
        LineKind::Employer => false,
    }
}

/// The name of the part without a type of the item `name`: beside the column of a type, the name alone would read as the whole (q1140-2).
pub(crate) fn rest_name(name: &str, ar: bool) -> String {
    let without = if ar {
        "بلا نوع سلفة"
    } else {
        "without a loan type"
    };
    format!("{name} ({without})")
}

/// The name of a payout of the loan type `name`: the line of a payslip and the column of the file.
pub(crate) fn paid_out_name(name: &str, ar: bool) -> String {
    if ar {
        format!("صرف {name}")
    } else {
        format!("{name} paid out")
    }
}

/// The type of each loan behind some payslips.
#[derive(Debug, Clone, Default)]
pub(crate) struct LoanTypes(HashMap<Uuid, LoanTypeRef>);

impl LoanTypes {
    pub(crate) async fn read(tx: &mut TenantTx, payslips: &[Payslip]) -> Result<Self, AppError> {
        let loans: BTreeSet<Uuid> = payslips
            .iter()
            .flat_map(|slip| &slip.facts.sources)
            .filter(|source| source.record_kind == PayslipSourceKind::Loan)
            .map(|source| source.record_id)
            .collect();
        let loans: Vec<Uuid> = loans.into_iter().collect();
        Ok(Self(loans::types::of_loans(tx, &loans).await?))
    }

    #[cfg(test)]
    pub(crate) fn of(loans: impl IntoIterator<Item = (Uuid, LoanTypeRef)>) -> Self {
        Self(loans.into_iter().collect())
    }

    /// The loan lines of one payslip by code and type, the part without a type first. They add up to the lines of each code.
    pub(crate) fn of_slip(&self, slip: &Payslip) -> Vec<RunRowLoanType> {
        let mut lines: BTreeMap<&str, i64> = BTreeMap::new();
        for line in &slip.lines {
            if is_of_loans(&line.code, line.kind) {
                *lines.entry(line.code.as_str()).or_default() += line.amount;
            }
        }
        let mut found = Vec::new();
        for (code, whole) in lines {
            let mut parts: BTreeMap<Option<Uuid>, i64> = BTreeMap::new();
            for source in &slip.facts.sources {
                let is_loan = source.record_kind == PayslipSourceKind::Loan && source.code == code;
                if let (true, Some(of), Some(amount)) =
                    (is_loan, self.0.get(&source.record_id), source.amount)
                {
                    *parts.entry(Some(of.id)).or_default() += amount;
                }
            }
            let rest = whole - parts.values().sum::<i64>();
            if rest < 0 {
                // The records say more than the line: none of them tells what the line is of.
                parts.clear();
                parts.insert(None, whole);
            } else if rest > 0 || parts.is_empty() {
                parts.insert(None, rest);
            }
            found.extend(
                parts
                    .into_iter()
                    .map(|(loan_type_id, amount)| RunRowLoanType {
                        code: code.to_owned(),
                        loan_type_id,
                        amount: Money::from_halalas(amount),
                    }),
            );
        }
        found
    }

    /// The names of a type of these loans.
    pub(crate) fn name(&self, id: Uuid) -> Option<(&str, &str)> {
        let of = self.0.values().find(|of| of.id == id)?;
        Some((&of.name_ar, &of.name_en))
    }

    /// Puts the parts on the columns of loans, which have their names already: by Arabic name, the part without a type last.
    pub(crate) fn fill(&self, columns: &mut [RunColumn], payslips: &[Payslip]) {
        let mut sums: HashMap<(String, Option<Uuid>), (i64, i64)> = HashMap::new();
        for part in payslips.iter().flat_map(|slip| self.of_slip(slip)) {
            let sum = sums.entry((part.code, part.loan_type_id)).or_default();
            sum.0 += part.amount.halalas();
            sum.1 += 1;
        }
        for column in columns {
            if !is_of_loans(&column.code, column.kind) {
                continue;
            }
            let rest = (
                rest_name(&column.name_ar, true),
                rest_name(&column.name_en, false),
            );
            let mut parts: Vec<RunColumnLoanType> = sums
                .iter()
                .filter(|((code, _), _)| *code == column.code)
                .map(|((_, id), (amount, people))| {
                    let (name_ar, name_en) = id
                        .and_then(|id| self.name(id))
                        .unwrap_or((&rest.0, &rest.1));
                    RunColumnLoanType {
                        loan_type_id: *id,
                        name_ar: name_ar.to_owned(),
                        name_en: name_en.to_owned(),
                        amount: Money::from_halalas(*amount),
                        employee_count: *people,
                    }
                })
                .collect();
            parts.sort_by(|a, b| {
                let key = |one: &RunColumnLoanType| {
                    (
                        one.loan_type_id.is_none(),
                        one.name_ar.clone(),
                        one.loan_type_id,
                    )
                };
                key(a).cmp(&key(b))
            });
            column.loan_types = parts;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::payslips::PayslipSource;

    fn line(code: &str, kind: LineKind, amount: i64) -> crate::calc::PayLine {
        crate::calc::line(code, kind, amount)
    }

    fn loan(id: Uuid, code: &str, amount: i64) -> PayslipSource {
        PayslipSource {
            code: code.to_owned(),
            record_kind: PayslipSourceKind::Loan,
            record_id: id,
            amount: Some(amount),
            loan_type: None,
        }
    }

    /// The parts add up to the line: by the records, the rest without a type, and all of it without one when the records say more.
    #[test]
    fn the_parts_of_a_loan_line_add_up_to_it() {
        let (first, second, unknown) = (Uuid::from_u128(1), Uuid::from_u128(2), Uuid::from_u128(3));
        let (one, two) = (Uuid::from_u128(11), Uuid::from_u128(12));
        let of = |id| LoanTypeRef {
            id,
            name_ar: "نوع".to_owned(),
            name_en: "Type".to_owned(),
        };
        let types = LoanTypes::of([(first, of(one)), (second, of(two))]);
        let parts = |paid: i64, sources: Vec<PayslipSource>| -> Vec<(Option<Uuid>, i64)> {
            let mut slip = crate::columns::tests::payslip(&[]);
            slip.lines = vec![
                line("BASIC", LineKind::Earning, 900),
                line("LOAN_INSTALLMENT", LineKind::Deduction, paid),
            ];
            slip.facts.sources = sources;
            let parts = types.of_slip(&slip).into_iter();
            parts
                .map(|part| (part.loan_type_id, part.amount.halalas()))
                .collect()
        };
        let code = "LOAN_INSTALLMENT";
        let both = || vec![loan(first, code, 30), loan(second, code, 20)];
        assert_eq!(parts(50, both()), [(Some(one), 30), (Some(two), 20)]);
        assert_eq!(
            parts(57, both()),
            [(None, 7), (Some(one), 30), (Some(two), 20)]
        );
        assert_eq!(parts(40, both()), [(None, 40)]);
        assert_eq!(parts(50, vec![loan(unknown, code, 50)]), [(None, 50)]);
        assert_eq!(parts(50, Vec::new()), [(None, 50)]);
        // A record behind another line is none of this one.
        assert_eq!(
            parts(50, vec![loan(first, "LOAN_PAYOUT", 50)]),
            [(None, 50)]
        );
    }
}
