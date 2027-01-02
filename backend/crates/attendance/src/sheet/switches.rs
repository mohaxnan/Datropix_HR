//! What a pay group states about the minutes and the missing punches of its people, over the company's policy (T-0280 S3i,
//! migration 0140).
//!
//! Payroll owns pay groups, so an open sheet asks it ([`crate::PayrollLocks::sheet_switches`]). A confirmation keeps the answer with
//! the version, beside the policy. From then on the sheet, its differences and payroll all read the kept one: a punch corrected
//! later is judged by what the month was paid with, and a change of the group reaches the month only when it is opened again.
//!
//! A version confirmed before 0140 has none (NULL): its differences are judged by the company's policy alone, as before.

use std::collections::HashMap;

use db::TenantTx;
use kernel::AppError;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tenancy::settings::{SheetDeductionRule, SheetPolicy};
use uuid::Uuid;

use super::Records;
use super::{Scope, SheetKey, scope_of};
use crate::query_failed;

/// Taken or not, for one person. None: as the company.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SheetSwitches {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub late: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub early_leave: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub short_hours: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub missing_punch: Option<bool>,
}

impl SheetSwitches {
    /// `policy` with what is stated here over it.
    pub fn over(&self, policy: SheetPolicy) -> SheetPolicy {
        let rule = |stated: Option<bool>, company, taking| match stated {
            None => company,
            Some(true) => taking,
            Some(false) => SheetDeductionRule::None,
        };
        use SheetDeductionRule::{DayRate, MinuteRate};
        SheetPolicy {
            late_deduction: rule(self.late, policy.late_deduction, MinuteRate),
            early_leave_deduction: rule(self.early_leave, policy.early_leave_deduction, MinuteRate),
            short_hours_deduction: rule(self.short_hours, policy.short_hours_deduction, MinuteRate),
            missing_punch_deduction: rule(
                self.missing_punch,
                policy.missing_punch_deduction,
                DayRate,
            ),
            ..policy
        }
    }
}

/// By employee; who is missing follows the company.
pub type SwitchesOf = HashMap<Uuid, SheetSwitches>;

/// Those a version was confirmed with; None before 0140.
pub(super) async fn kept(tx: &mut TenantTx, version: Uuid) -> Result<Option<SwitchesOf>, AppError> {
    let kept: Option<Value> = sqlx::query_scalar(
        "SELECT switches FROM time_sheet_versions WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(version)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("read the switches of a confirmed sheet"))?;
    kept.map(read).transpose()
}

/// A stored value; one that does not read is an error, never "as the company".
pub(super) fn read<T: serde::de::DeserializeOwned>(value: Value) -> Result<T, AppError> {
    serde_json::from_value(value).map_err(|_| {
        tracing::error!("the switches of a confirmed attendance sheet are not readable");
        AppError::internal()
    })
}

impl Records {
    /// The policy `employee` is judged by on the sheet of `scope`.
    pub(super) fn policy(&self, scope: &Scope, employee: Uuid) -> SheetPolicy {
        self.switches
            .as_ref()
            .and_then(|switches| switches.get(&employee))
            .map_or(scope.policy, |own| own.over(scope.policy))
    }
}

/// The policy `employee` is judged by on `sheet`.
pub(crate) async fn policy_at(
    payroll: &dyn crate::PayrollLocks,
    tx: &mut TenantTx,
    (employee, sheet): (Uuid, SheetKey),
    now: chrono::DateTime<chrono::Utc>,
) -> Result<SheetPolicy, AppError> {
    let scope = scope_of(payroll, tx, sheet.of, sheet.month, now).await?;
    let scope = scope.ok_or_else(AppError::not_found)?;
    let switches = match scope.version() {
        Some(version) => kept(tx, version.id).await?,
        None => {
            payroll
                .sheet_switches(tx, scope.month, std::slice::from_ref(&employee))
                .await?
        }
    };
    let own = switches.and_then(|switches| switches.get(&employee).copied());
    Ok(own.unwrap_or_default().over(scope.policy))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_group_states_stands_over_the_company_and_the_rest_stays() {
        let unset = crate::sheet::value::tests::policy(SheetDeductionRule::Unset, 0);
        let own = SheetSwitches {
            late: Some(false),
            short_hours: Some(true),
            missing_punch: Some(true),
            ..SheetSwitches::default()
        };
        let judged = own.over(unset);
        assert_eq!(
            [
                judged.late_deduction,
                judged.early_leave_deduction,
                judged.short_hours_deduction,
                judged.missing_punch_deduction,
            ],
            [
                SheetDeductionRule::None,
                unset.early_leave_deduction,
                SheetDeductionRule::MinuteRate,
                SheetDeductionRule::DayRate,
            ]
        );
        assert_eq!(SheetSwitches::default().over(unset), unset);
        let stored = serde_json::to_value(own).unwrap_or_default();
        assert_eq!(
            stored,
            serde_json::json!({"late": false, "short_hours": true, "missing_punch": true})
        );
    }
}
