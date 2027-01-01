//! Whether a deduction of attendance is taken at all (T-0280 S3d step 2, T-0251 S2): absence, lateness, early leave, short
//! hours and a missing punch, for the company or one pay group.
//!
//! Off: what attendance found stays on the sheet and on the payslip, and no line takes it. Unpaid leave and sick days below full
//! pay have no switch.
//!
//! **Where the company's switch is.** Of the minutes and of a missing punch it is the company setting the attendance sheet is confirmed with
//! ([`setting_key`]), so a confirmed month keeps it. Of absence it is the company's row in `payroll_item_settings`, on without
//! one. A pay group states its own there and wins, also over a sheet that is confirmed: the sheet does not know pay groups.
//! For that reason a group can switch minutes off, not on ([`crate::attendance_items`]).
//!
//! **Kept.** A run that was sent, or was ever locked, keeps what its pay group and the company stated then
//! (`payroll_runs.item_switches`), and every payslip keeps it for later differences ([`crate::attendance_month::AttendanceRates`]).

use std::collections::BTreeMap;

use db::TenantTx;
use kernel::AppError;
use tenancy::settings::{
    EARLY_LEAVE_DEDUCTION, LATE_DEDUCTION, MISSING_PUNCH_DEDUCTION, SHORT_HOURS_DEDUCTION,
    SheetDeductionRule, SheetPolicy,
};
use uuid::Uuid;

use crate::calc::{EARLY_LEAVE, SHORT_HOURS};
use crate::item_base::{ABSENCE, LATE, MISSING_PUNCH};
use crate::pay_items::PayItemKind;
use crate::query_failed;

/// Code → on or off: only what payroll states itself, over the settings of the company.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Switches(pub BTreeMap<String, bool>);

/// The company setting that is the company's switch of `code`. None: it has none there.
pub(crate) fn setting_key(code: &str) -> Option<&'static str> {
    match code {
        LATE => Some(LATE_DEDUCTION),
        EARLY_LEAVE => Some(EARLY_LEAVE_DEDUCTION),
        SHORT_HOURS => Some(SHORT_HOURS_DEDUCTION),
        MISSING_PUNCH => Some(MISSING_PUNCH_DEDUCTION),
        _ => None,
    }
}

/// The rule of `code` in the settings of the company, or in those a sheet was confirmed with.
pub(crate) fn rule_in<'a>(
    policy: &'a mut SheetPolicy,
    code: &str,
) -> Option<&'a mut SheetDeductionRule> {
    match code {
        LATE => Some(&mut policy.late_deduction),
        EARLY_LEAVE => Some(&mut policy.early_leave_deduction),
        SHORT_HOURS => Some(&mut policy.short_hours_deduction),
        MISSING_PUNCH => Some(&mut policy.missing_punch_deduction),
        _ => None,
    }
}

/// The rule that takes `code`: a missing punch costs a day, the others their minutes.
pub(crate) fn taking(code: &str) -> SheetDeductionRule {
    if code == MISSING_PUNCH {
        SheetDeductionRule::DayRate
    } else {
        SheetDeductionRule::MinuteRate
    }
}

impl Switches {
    /// `policy` with what is stated here over it.
    pub(crate) fn over(&self, mut policy: SheetPolicy) -> SheetPolicy {
        for (code, on) in &self.0 {
            if let Some(rule) = rule_in(&mut policy, code) {
                *rule = if *on {
                    taking(code)
                } else {
                    SheetDeductionRule::None
                };
            }
        }
        policy
    }

    pub(crate) fn of(&self, code: &str) -> Option<bool> {
        self.0.get(code).copied()
    }

    /// Absent days are deducted.
    pub(crate) fn absence(&self) -> bool {
        self.of(ABSENCE).unwrap_or(true)
    }
}

/// The switches of a run. `kept`: those it was last calculated with.
pub(crate) async fn of_run(
    tx: &mut TenantTx,
    run_id: Uuid,
    pay_group_id: Uuid,
    kept: bool,
) -> Result<Switches, AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    if kept {
        let kept: Option<serde_json::Value> = sqlx::query_scalar(
            "SELECT item_switches FROM payroll_runs WHERE tenant_id = $1 AND id = $2",
        )
        .bind(tenant)
        .bind(run_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(query_failed("read the switches of a run"))?;
        let kept = kept.map(serde_json::from_value).transpose();
        return Ok(Switches(
            kept.map_err(|_| AppError::internal())?.unwrap_or_default(),
        ));
    }
    // The company first, so the group is written over it.
    let stated: Vec<(String, bool)> = sqlx::query_as(
        "SELECT item_code, enabled FROM payroll_item_settings \
         WHERE tenant_id = $1 AND item_kind = $3 AND enabled IS NOT NULL AND (pay_group_id IS NULL OR pay_group_id = $2) \
         ORDER BY pay_group_id NULLS FIRST",
    )
    .bind(tenant)
    .bind(pay_group_id)
    .bind(PayItemKind::Deduction.as_db())
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the switches of attendance items"))?;
    // The switch of an entered deduction stands in the same place and is not one of these ([`crate::entry_switches`]).
    let stated = stated
        .into_iter()
        .filter(|(code, _)| code == ABSENCE || setting_key(code).is_some());
    Ok(Switches(stated.collect()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::attendance_month::tests::policy;

    #[test]
    fn what_a_group_states_stands_over_the_company_and_the_rest_stays() {
        use SheetDeductionRule::{MinuteRate, None as Never, Unset};
        let stated = Switches(BTreeMap::from([
            (LATE.to_owned(), false),
            (SHORT_HOURS.to_owned(), true),
        ]));
        let rules = |policy: SheetPolicy| {
            [
                policy.late_deduction,
                policy.early_leave_deduction,
                policy.short_hours_deduction,
            ]
        };
        assert_eq!(
            rules(stated.over(policy(Unset))),
            [Never, Unset, MinuteRate]
        );
        assert_eq!(
            Switches::default().over(policy(Unset)),
            policy(Unset),
            "nothing stated"
        );
        let punch = Switches(BTreeMap::from([(MISSING_PUNCH.to_owned(), true)]));
        let taken = punch.over(policy(Unset)).missing_punch_deduction;
        assert_eq!(taken, SheetDeductionRule::DayRate, "a day, not its minutes");
        assert!(stated.absence() && Switches::default().absence());
        let off = Switches(BTreeMap::from([(ABSENCE.to_owned(), false)]));
        assert!(!off.absence());
    }
}
