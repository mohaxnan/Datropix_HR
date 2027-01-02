//! How an addition reaches the employee (T-0280 S3f, migration 0138): with the salary of the run, or by hand outside it.
//!
//! The item says which ways it has, for the company or one pay group ([`crate::item_settings`]); the rule is the one of the loan
//! types ([`loans::types::chosen_ways`]). Each entry of a run keeps the way it was saved with: a later change of the setting
//! moves no entry, so no amount changes by itself.
//!
//! **Overtime** has the same ways (T-0280 S3o, migration 0146). An entry of it keeps its way like any other; the overtime of the
//! attendance sheets takes the default of the pay group when the run is calculated ([`sheet_overtime_way`]), and a run that was
//! sent, or was ever locked, keeps the one it was calculated with.
//!
//! **Outside the run.** The entry is recorded and shown ([`OutsideRunAmount`]), and that is all: the calculation leaves it out, so
//! it is in no line of the payslip, not in gross, net, the bank file, the cost, the reports, or the wage that a limit, the social
//! insurance or the end of service is counted on. That it was handed over is recorded apart ([`crate::outside_payments`]).

use std::collections::HashMap;

use db::TenantTx;
use kernel::AppError;
use loans::types::{WayProblem, chosen_ways};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::calc::{CorrectedPayslip, OvertimeBasis, PayLine};
use crate::entry_names::ready_type;
use crate::item_base::OVERTIME;
use crate::item_rules::LineFormula;
use crate::item_settings::PaymentWay;
use crate::payslip_pdf::{PayslipLanguage, line_label};
use crate::runs::{EntryKind, RunEntry};
use crate::{conflict, invalid, query_failed};

/// 409 detail code (field `payment_way`): the item does not have this way in the run's pay group.
pub const WAY_NOT_ALLOWED: &str = "PAYMENT_WAY_NOT_ALLOWED";

/// The way one entry takes. In this order the first one is the default when none is stated.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EntryPaymentWay {
    /// With the salary, in the payroll run.
    #[default]
    InRun,
    /// By hand, outside the run: recorded, in no total.
    OutsideRun,
}

impl EntryPaymentWay {
    pub(crate) const fn as_db(self) -> &'static str {
        match self {
            EntryPaymentWay::InRun => "IN_RUN",
            EntryPaymentWay::OutsideRun => "OUTSIDE_RUN",
        }
    }

    pub(crate) fn from_db(value: &str) -> Option<Self> {
        [EntryPaymentWay::InRun, EntryPaymentWay::OutsideRun]
            .into_iter()
            .find(|way| way.as_db() == value)
    }
}

impl PaymentWay {
    const fn ways(self) -> &'static [EntryPaymentWay] {
        match self {
            PaymentWay::InRun => &[EntryPaymentWay::InRun],
            PaymentWay::OutsideRun => &[EntryPaymentWay::OutsideRun],
            PaymentWay::Both => &[EntryPaymentWay::InRun, EntryPaymentWay::OutsideRun],
        }
    }
}

/// The ways of an item and the one an entry takes when nobody chooses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ItemWays {
    pub way: PaymentWay,
    pub default: EntryPaymentWay,
}

impl ItemWays {
    /// In the run: what an item has that is not ready.
    pub(crate) const BUILT_IN: ItemWays = ItemWays {
        way: PaymentWay::InRun,
        default: EntryPaymentWay::InRun,
    };

    /// What an item has until somebody states something: a ready addition can start outside the run.
    pub(crate) fn built_in(kind: EntryKind, code: &str) -> Self {
        let ready = ready_type(code).filter(|_| kind == EntryKind::Addition);
        ready.map_or(ItemWays::BUILT_IN, |ready| {
            ItemWays::stored(ready.way, None)
        })
    }

    /// 400 `default_payment_way` NOT_ALLOWED when it is not one of the ways.
    pub(crate) fn of(way: PaymentWay, default: Option<EntryPaymentWay>) -> Result<Self, AppError> {
        match chosen_ways(way.ways(), default) {
            Ok((_, default)) => Ok(ItemWays { way, default }),
            Err(WayProblem::DefaultNotAllowed) => {
                Err(invalid("default_payment_way", "NOT_ALLOWED"))
            }
            Err(WayProblem::NoWay) => Err(AppError::internal()),
        }
    }

    /// As stored. With one way the stored default is not read.
    pub(crate) fn stored(way: PaymentWay, default: Option<EntryPaymentWay>) -> Self {
        let default = default.filter(|_| way == PaymentWay::Both);
        ItemWays {
            way,
            default: default.unwrap_or(way.ways()[0]),
        }
    }
}

/// The ways of every addition in one pay group: what the group states, else what the company states.
#[derive(Debug, Clone, Default)]
pub(crate) struct Ways(HashMap<String, ItemWays>);

impl Ways {
    /// `pay_group_id` None: what the company states.
    pub(crate) async fn read(
        tx: &mut TenantTx,
        pay_group_id: Option<Uuid>,
    ) -> Result<Self, AppError> {
        // The company's row first, so the one of the group takes its place.
        let rows: Vec<(String, String, Option<String>)> = sqlx::query_as(
            "SELECT item_code, payment_way, default_way FROM payroll_item_settings \
             WHERE tenant_id = $1 AND item_kind = 'ADDITION' AND payment_way IS NOT NULL \
               AND (pay_group_id IS NULL OR pay_group_id = $2) ORDER BY pay_group_id NULLS FIRST",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(pay_group_id)
        .fetch_all(&mut **tx)
        .await
        .map_err(query_failed("read the payment ways of additions"))?;
        let mut ways = HashMap::new();
        for (code, way, default) in rows {
            let way = PaymentWay::from_db(&way).ok_or_else(AppError::internal)?;
            let default = default
                .map(|way| EntryPaymentWay::from_db(&way).ok_or_else(AppError::internal))
                .transpose()?;
            ways.insert(code, ItemWays::stored(way, default));
        }
        Ok(Ways(ways))
    }

    pub(crate) fn of(&self, kind: EntryKind, code: &str) -> ItemWays {
        self.0
            .get(code)
            .filter(|_| kind != EntryKind::Deduction)
            .copied()
            .unwrap_or_else(|| ItemWays::built_in(kind, code))
    }

    /// The way an entry of this item takes. 409 [`WAY_NOT_ALLOWED`].
    pub(crate) fn choose(
        &self,
        kind: EntryKind,
        code: &str,
        wanted: Option<EntryPaymentWay>,
    ) -> Result<EntryPaymentWay, AppError> {
        let item = self.of(kind, code);
        let way = wanted.unwrap_or(item.default);
        if item.way.ways().contains(&way) {
            return Ok(way);
        }
        Err(conflict(
            "This addition is not paid this way. Choose the other way, or change the setting of the addition.",
            "payment_way",
            WAY_NOT_ALLOWED,
        ))
    }
}

/// How the overtime of the attendance sheets is paid by this run. `kept`: as it was last calculated.
pub(crate) async fn sheet_overtime_way(
    tx: &mut TenantTx,
    run_id: Uuid,
    pay_group_id: Uuid,
    kept: bool,
) -> Result<EntryPaymentWay, AppError> {
    if !kept {
        let ways = Ways::read(tx, Some(pay_group_id)).await?;
        return Ok(ways.of(EntryKind::Overtime, OVERTIME).default);
    }
    let way: String = sqlx::query_scalar(
        "SELECT sheet_overtime_way FROM payroll_runs WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed(
        "read how a run paid the overtime of its sheets",
    ))?;
    EntryPaymentWay::from_db(&way).ok_or_else(AppError::internal)
}

/// An addition that was recorded in the run and is paid outside it, or overtime that is, also of a closed month that a later
/// raise made dearer. Not part of the payslip: in no line and
/// no total.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct OutsideRunAmount {
    /// The code of the addition; OVERTIME for all hours of this month that are paid by hand; the code of the line of an earlier
    /// month for a later change of its overtime; SALARY_DIFFERENCE_yyyy_mm for what a salary change adds to the overtime of a
    /// closed month.
    pub code: String,
    /// Its name when the run was calculated.
    pub name_ar: String,
    /// The Arabic name when there is no English one.
    pub name_en: String,
    /// Halalas. Below zero only for overtime of an earlier month: he got more by hand than is right now.
    pub amount: i64,
    /// Only with SALARY_DIFFERENCE_yyyy_mm: the correction of the payslip of that month it comes with. Not sent otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub correction: Option<CorrectedPayslip>,
    /// Only with OVERTIME: the minutes. Not sent otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minutes: Option<i64>,
    /// Only with OVERTIME: how the hour was priced, as on a line. Not sent otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overtime: Option<OvertimeBasis>,
    /// Only with OVERTIME that is not priced from the full wage, as on a line: the rule and its values, for all hours of the month,
    /// those in the run too. So is its `raised_to`. Not sent otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub formula: Option<LineFormula>,
}

impl OutsideRunAmount {
    /// The overtime of this month that is paid by hand, from [`crate::calc::EmployeeMonth::overtime_by_hand`].
    pub(crate) fn of_overtime(line: PayLine) -> Self {
        OutsideRunAmount {
            name_ar: line_label(OVERTIME, PayslipLanguage::Ar),
            name_en: line_label(OVERTIME, PayslipLanguage::En),
            code: line.code,
            amount: line.amount,
            correction: None,
            minutes: line.quantity,
            overtime: line.overtime,
            formula: line.formula,
        }
    }

    /// `None` for an entry the run pays, and for overtime, whose hours are priced together.
    pub(crate) fn of(entry: &RunEntry) -> Option<Self> {
        if entry.payment_way == EntryPaymentWay::InRun || entry.kind == EntryKind::Overtime {
            return None;
        }
        let printed = |language| line_label(&entry.code, language);
        let name_ar = entry.name_ar.clone();
        Some(OutsideRunAmount {
            code: entry.code.clone(),
            name_en: entry
                .name_en
                .clone()
                .or_else(|| name_ar.clone())
                .unwrap_or_else(|| printed(PayslipLanguage::En)),
            name_ar: name_ar.unwrap_or_else(|| printed(PayslipLanguage::Ar)),
            amount: entry.amount.map_or(0, kernel::Money::halalas),
            correction: None,
            minutes: None,
            overtime: None,
            formula: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use EntryKind::{Addition, Deduction};
    use EntryPaymentWay::{InRun, OutsideRun};

    fn code_of(error: AppError) -> (String, String) {
        let detail = error.details.into_iter().next().unwrap();
        (detail.field, detail.code)
    }

    #[test]
    fn the_default_is_one_of_the_ways_and_the_run_when_nothing_is_said() {
        let default = |way, said| ItemWays::of(way, said).map(|ways| ways.default);
        for (way, said, expected) in [
            (PaymentWay::InRun, None, InRun),
            (PaymentWay::InRun, Some(InRun), InRun),
            (PaymentWay::OutsideRun, None, OutsideRun),
            (PaymentWay::Both, None, InRun),
            (PaymentWay::Both, Some(OutsideRun), OutsideRun),
        ] {
            assert_eq!(default(way, said).unwrap(), expected);
        }
        for (way, said) in [
            (PaymentWay::InRun, OutsideRun),
            (PaymentWay::OutsideRun, InRun),
        ] {
            assert_eq!(
                code_of(default(way, Some(said)).unwrap_err()),
                ("default_payment_way".to_owned(), "NOT_ALLOWED".to_owned())
            );
        }
        // Left behind by a release that writes the way alone: not read.
        assert_eq!(
            ItemWays::stored(PaymentWay::InRun, Some(OutsideRun)),
            ItemWays::BUILT_IN
        );
    }

    #[test]
    fn an_item_with_one_way_refuses_the_other() {
        let ways = Ways(HashMap::from([
            (
                "BONUS".to_owned(),
                ItemWays::stored(PaymentWay::OutsideRun, None),
            ),
            (
                "COMMISSION".to_owned(),
                ItemWays::stored(PaymentWay::Both, Some(OutsideRun)),
            ),
        ]));
        let refused = (
            "payment_way".to_owned(),
            "PAYMENT_WAY_NOT_ALLOWED".to_owned(),
        );
        assert_eq!(ways.choose(Addition, "BONUS", None).unwrap(), OutsideRun);
        assert_eq!(
            code_of(ways.choose(Addition, "BONUS", Some(InRun)).unwrap_err()),
            refused
        );
        assert_eq!(
            ways.choose(Addition, "COMMISSION", None).unwrap(),
            OutsideRun
        );
        assert_eq!(
            ways.choose(Addition, "COMMISSION", Some(InRun)).unwrap(),
            InRun
        );
        // Nothing stated: the run, and only the run. A deduction never has another way.
        assert_eq!(
            ways.choose(Addition, "OTHER_ADDITION", None).unwrap(),
            InRun
        );
        for (kind, code) in [(Addition, "OTHER_ADDITION"), (Deduction, "BONUS")] {
            assert_eq!(
                code_of(ways.choose(kind, code, Some(OutsideRun)).unwrap_err()),
                refused
            );
        }
    }
}
