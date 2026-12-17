//! Hints about the special limits of the Labor Law on deductions HR types by hand (card T-0170, D20). They
//! are hints to check: nothing is refused, no amount changes, and the calculation knows nothing of them.
//!
//! Sources (`ai-workspace/knowledge/saudi-labor-rules.md`, official text, confidence HIGH):
//! - R-DD-01 (Art. 92): a loan from the employer, at most 10 % of the wage in one deduction; a court debt, at
//!   most a quarter of the wage in a month unless the judgment says otherwise;
//! - R-DD-03 (Art. 91): property damaged by the employee, at most the wage of 5 days in a month; the day is the
//!   month / 30 (Art. 2).
//!
//! "The wage" of the first two is the wage due of the month, as for the half of Art. 93
//! ([`crate::calc::wage_due`]); the wage of a day comes from the full monthly wage. Both are read from the
//! last calculation, so an employee without a payslip gets no hint.

use std::collections::HashMap;

use kernel::Money;
use uuid::Uuid;

use crate::calc::wage_due_of;
use crate::company_names::{DeductionBasis, EntryLegalWarning, LegalGap};
use crate::payslips::Payslip;
use crate::runs::{EntryKind, RunEntry};

/// The listed type that says by itself that company property was damaged or lost.
const DAMAGE_OR_LOSS: &str = "DAMAGE_OR_LOSS";

/// Which limit is about this deduction. `basis`: of the company's name it carries. The other listed types
/// are left out: whether the recovery of an advance is a loan of Art. 92 is not confirmed.
pub(crate) fn limit_of(entry: &RunEntry, basis: Option<DeductionBasis>) -> Option<LegalGap> {
    if entry.kind != EntryKind::Deduction {
        return None;
    }
    match basis {
        Some(DeductionBasis::EmployerLoan) => Some(LegalGap::LoanAboveTenth),
        Some(DeductionBasis::CourtOrder) => Some(LegalGap::CourtDebtAboveQuarter),
        Some(DeductionBasis::ViolationOrDamage) => Some(LegalGap::DamageAboveFiveDays),
        Some(_) => None,
        None => (entry.code == DAMAGE_OR_LOSS).then_some(LegalGap::DamageAboveFiveDays),
    }
}

/// The entries of `limited` that are above their limit. A loan is looked at entry by entry; court debts and
/// damages by what the employee's entries of that limit take together, and then each of them is named.
pub(crate) fn above(
    limited: &[(&RunEntry, LegalGap)],
    payslips: &[Payslip],
) -> Vec<EntryLegalWarning> {
    let payslips: HashMap<Uuid, &Payslip> = payslips.iter().map(|p| (p.employee_id, p)).collect();
    let amount = |entry: &RunEntry| entry.amount.map_or(0, Money::halalas);
    limited
        .iter()
        .filter_map(|(entry, gap)| {
            let limit = limit(*gap, payslips.get(&entry.employee_id)?)?;
            let taken = match gap {
                LegalGap::LoanAboveTenth => amount(entry),
                _ => limited
                    .iter()
                    .filter(|(other, kind)| kind == gap && other.employee_id == entry.employee_id)
                    .map(|(other, _)| amount(other))
                    .sum(),
            };
            (taken > limit).then(|| EntryLegalWarning {
                entry_id: entry.id,
                gap: *gap,
                amount: Some(Money::from_halalas(taken)),
                limit: Some(Money::from_halalas(limit)),
            })
        })
        .collect()
}

/// The most the law allows, in whole halalas (rounded down). `None` without a wage to compare with.
fn limit(gap: LegalGap, payslip: &Payslip) -> Option<i64> {
    let due = wage_due_of(payslip.gross_amount.halalas(), &payslip.lines);
    let month = payslip.facts.employment.as_ref().map(|e| e.monthly_wage);
    let (wage, limit) = match gap {
        LegalGap::LoanAboveTenth => (due, due / 10),
        LegalGap::CourtDebtAboveQuarter => (due, due / 4),
        // month / 30 × 5
        LegalGap::DamageAboveFiveDays => (month?, month? / 6),
        LegalGap::BasisMissing | LegalGap::ConsentFileMissing => return None,
    };
    (wage > 0).then_some(limit)
}
