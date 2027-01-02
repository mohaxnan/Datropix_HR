//! What a company states about settlements (T-0290 S-C, migration 0156). Read with `eos.settlement.read`, changed with
//! `eos.rule.manage`.
//!
//! - **Stored only.** No calculation and no sending reads a value of this module yet. Every answer names the settings without an
//!   effect ([`SettlementSettings::not_in_effect`]), so no page shows one as active. The slice that gives a setting its effect takes
//!   it out of `NOT_IN_EFFECT`.
//! - **The minimum of leave days** governs the request for leave pay in advance only. The leave that is paid at the end of service
//!   never reads it: unused leave is owed whatever its length (Art. 111).
//! - **What leave pay is counted on**, per pay group: the full wage, which is what a group has that states nothing, or the basic
//!   salary with named allowances. The law knows the full wage only (Art. 109). What leaves something out is stored, and every
//!   answer says it is below it (`below_full_wage`, `left_out`); the slice that pays by it decides what may be paid.

use std::collections::{BTreeMap, BTreeSet};

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use db::TenantTx;
use kernel::{AppError, ErrorCode, FieldError};
use payroll::pay_groups::PayGroup;
use payroll::pay_items::KnownAllowance;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::{
    Eos, RULE_MANAGE, SETTLEMENT_READ, conflict, field_error, invalid, query_failed,
    settlement_sheet_job,
};

pub const SETTINGS_UPDATED: Action = Action::new("eos.settlement_settings.update");
pub const LEAVE_PAY_UPDATED: Action = Action::new("eos.group_leave_pay.update");

const MIN_DAYS: std::ops::RangeInclusive<i32> = 1..=31;
/// As the CHECK of 0156.
const MAX_ALLOWANCES: usize = 200;

/// A setting of this module.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SettlementSettingName {
    FinalNeedsSheet,
    LeaveNeedsSheet,
    AdvanceMinDays,
    LeavePayBasis,
}

/// Saved and read by nothing yet.
const NOT_IN_EFFECT: [SettlementSettingName; 3] = [
    SettlementSettingName::LeaveNeedsSheet,
    SettlementSettingName::AdvanceMinDays,
    SettlementSettingName::LeavePayBasis,
];

/// What the pay of a leave is counted on. FULL: the basic salary and every allowance, what the law asks for. BASIC_PLUS: the
/// basic salary and the allowances named.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LeavePayBasis {
    Full,
    BasicPlus,
}

impl LeavePayBasis {
    const fn db_value(self) -> &'static str {
        match self {
            LeavePayBasis::Full => "FULL",
            LeavePayBasis::BasicPlus => "BASIC_PLUS",
        }
    }

    fn from_db(value: &str) -> Result<Self, AppError> {
        match value {
            "FULL" => Ok(LeavePayBasis::Full),
            "BASIC_PLUS" => Ok(LeavePayBasis::BasicPlus),
            _ => Err(AppError::internal()),
        }
    }
}

/// An allowance by its item code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LeavePayAllowance {
    /// HOUSING and OTHER are the two of the contract.
    pub code: String,
    pub name_ar: String,
    /// Null: no English name, the Arabic one is shown.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub name_en: Option<String>,
    /// Somebody has it, today or from a later day on. False: it is only switched on. Always true for HOUSING and OTHER, which are not
    /// counted here.
    pub held: bool,
}

impl From<&KnownAllowance> for LeavePayAllowance {
    fn from(known: &KnownAllowance) -> Self {
        LeavePayAllowance {
            code: known.code.clone(),
            name_ar: known.name_ar.clone(),
            name_en: known.name_en.clone(),
            held: known.held,
        }
    }
}

/// What leave pay is counted on in one pay group.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct GroupLeavePay {
    pub pay_group_id: Uuid,
    pub legal_entity_id: Uuid,
    pub name_ar: String,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub name_en: Option<String>,
    pub is_default: bool,
    /// The pay group is on.
    pub active: bool,
    /// FULL while the group states nothing.
    pub basis: LeavePayBasis,
    /// BASIC_PLUS: what counts beside the basic salary. Empty with FULL.
    pub allowances: Vec<LeavePayAllowance>,
    /// BASIC_PLUS: the allowances that are in use, or that somebody has, and do not count.
    pub left_out: Vec<LeavePayAllowance>,
    /// True when somebody has an allowance of `left_out` (`held`): his leave pay would be below the full wage that the law asks for. Say
    /// it wherever the choice is shown. Whether it may be paid like this has no legal answer yet.
    pub below_full_wage: bool,
    /// Sent back as `expected_version`. 0: the group states nothing.
    pub version: i32,
}

/// What the company states about settlements.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SettlementSettings {
    /// The system asks for the attendance sheet of every final settlement, and one is sent for its approval only once its sheet is confirmed
    /// or dismissed (409 ATTENDANCE_SHEET_MISSING / _CHANGED). Turned on, the sheets of the drafts that exist are asked for within minutes.
    /// Off: a settlement says that the sheet is missing and is sent all the same.
    pub final_needs_sheet: bool,
    /// A confirmed attendance sheet is a condition of the leave settlement.
    pub leave_needs_sheet: bool,
    /// From how many days of leave on an employee may ask for his leave pay in advance, 1-31; null = no minimum. Never a condition of
    /// what is paid at the end of service.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub advance_min_days: Option<i32>,
    /// Of the three above, sent back as `expected_version`. 0: nothing was stated yet.
    pub version: i32,
    /// Every pay group, by legal entity, the default one first; also those turned off.
    pub groups: Vec<GroupLeavePay>,
    /// The settings that are saved and have NO EFFECT yet: show each of them as coming, never as active.
    pub not_in_effect: Vec<SettlementSettingName>,
    /// The caller may change them.
    pub may_change: bool,
}

/// A value that may be null but not left out.
pub(crate) fn stated<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::deserialize(deserializer)
}

/// The three company-wide settings from now on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct SettlementSettingsInput {
    pub final_needs_sheet: bool,
    pub leave_needs_sheet: bool,
    /// 1-31 (OUT_OF_RANGE), or null for no minimum.
    #[cfg_attr(
        feature = "openapi",
        schema(required = true, minimum = 1, maximum = 31)
    )]
    #[serde(deserialize_with = "stated")]
    pub advance_min_days: Option<i32>,
    /// The `version` that was read: 409 STALE_VERSION when somebody saved meanwhile.
    pub expected_version: i32,
}

/// What leave pay is counted on in the group from now on.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct GroupLeavePayInput {
    pub basis: LeavePayBasis,
    /// BASIC_PLUS: 1-200 item codes of allowances (REQUIRED: the basic salary alone is never leave pay; TOO_MANY). `[n]` NOT_FOUND,
    /// DUPLICATE, or STOPPED for one that is off and was not chosen before. FULL: none (NOT_ALLOWED).
    pub allowance_codes: Vec<String>,
    /// The `version` that was read: 409 STALE_VERSION when somebody saved meanwhile.
    pub expected_version: i32,
}

/// What stands for a group: basis, codes, version.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Stated {
    basis: LeavePayBasis,
    codes: Vec<String>,
    version: i32,
}

impl Default for Stated {
    fn default() -> Self {
        Stated {
            basis: LeavePayBasis::Full,
            codes: Vec::new(),
            version: 0,
        }
    }
}

fn group_leave_pay(group: PayGroup, stated: &Stated, known: &[KnownAllowance]) -> GroupLeavePay {
    let chosen = |one: &&KnownAllowance| stated.codes.contains(&one.code);
    let left_out: Vec<LeavePayAllowance> = match stated.basis {
        LeavePayBasis::Full => Vec::new(),
        LeavePayBasis::BasicPlus => known
            .iter()
            .filter(|one| (one.in_use || one.held) && !chosen(one))
            .map(LeavePayAllowance::from)
            .collect(),
    };
    GroupLeavePay {
        pay_group_id: group.id,
        legal_entity_id: group.legal_entity_id,
        name_ar: group.name_ar,
        name_en: group.name_en,
        is_default: group.is_default,
        active: group.active,
        basis: stated.basis,
        allowances: known
            .iter()
            .filter(chosen)
            .map(LeavePayAllowance::from)
            .collect(),
        below_full_wage: left_out.iter().any(|one| one.held),
        left_out,
        version: stated.version,
    }
}

/// The three company-wide values and their version.
type Company = (bool, bool, Option<i32>, i32);

async fn company(tx: &mut TenantTx) -> Result<Company, AppError> {
    let row: Option<Company> = sqlx::query_as(
        "SELECT final_needs_sheet, leave_needs_sheet, advance_min_days, version FROM eos_settlement_settings \
         WHERE tenant_id = $1",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read settlement settings"))?;
    Ok(row.unwrap_or((false, false, None, 0)))
}

async fn stated_of(tx: &mut TenantTx) -> Result<BTreeMap<Uuid, Stated>, AppError> {
    let rows: Vec<(Uuid, String, Vec<String>, i32)> = sqlx::query_as(
        "SELECT pay_group_id, basis, allowance_codes, version FROM eos_group_leave_pay WHERE tenant_id = $1",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read what leave pay is counted on"))?;
    rows.into_iter()
        .map(|(group, basis, codes, version)| {
            let basis = LeavePayBasis::from_db(&basis)?;
            Ok((
                group,
                Stated {
                    basis,
                    codes,
                    version,
                },
            ))
        })
        .collect()
}

async fn may_change(tx: &mut TenantTx, caller: &Caller<'_>) -> Result<bool, AppError> {
    match caller.require(tx, RULE_MANAGE).await {
        Ok(()) => Ok(true),
        Err(error) if error.code == ErrorCode::Forbidden => Ok(false),
        Err(error) => Err(error),
    }
}

/// A settlement is sent only once its attendance sheet is decided ([`crate::settlement_sheets`]).
pub(crate) async fn needs_sheet(tx: &mut TenantTx) -> Result<bool, AppError> {
    Ok(company(tx).await?.0)
}

/// Everything as it is now. The caller is allowed to read it.
async fn now(
    module: &Eos,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
) -> Result<SettlementSettings, AppError> {
    let (final_needs_sheet, leave_needs_sheet, advance_min_days, version) = company(tx).await?;
    let stated = stated_of(tx).await?;
    let known = payroll::pay_items::known_allowances(tx, module.today()).await?;
    let none = Stated::default();
    let groups = payroll::pay_groups::all(tx, None)
        .await?
        .into_iter()
        .map(|group| {
            let stated = stated.get(&group.id).unwrap_or(&none);
            group_leave_pay(group, stated, &known)
        })
        .collect();
    Ok(SettlementSettings {
        final_needs_sheet,
        leave_needs_sheet,
        advance_min_days,
        version,
        groups,
        not_in_effect: NOT_IN_EFFECT.to_vec(),
        may_change: may_change(tx, caller).await?,
    })
}

/// Needs `eos.settlement.read`.
pub async fn get(module: &Eos, caller: &Caller<'_>) -> Result<SettlementSettings, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, SETTLEMENT_READ).await?;
    let answer = now(module, &mut tx, caller).await?;
    tx.commit().await?;
    Ok(answer)
}

fn stale() -> AppError {
    conflict(
        "Somebody else changed these settings. Read them again.",
        "expected_version",
        "STALE_VERSION",
    )
}

/// Needs `eos.rule.manage`. 400 `advance_min_days` OUT_OF_RANGE; 409 `expected_version` STALE_VERSION. Audited with the old and
/// the new values; saving what stands changes nothing. When `final_needs_sheet` is turned on a job asks for the sheets of the drafts.
pub async fn set(
    module: &Eos,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &SettlementSettingsInput,
) -> Result<SettlementSettings, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RULE_MANAGE).await?;
    if input
        .advance_min_days
        .is_some_and(|days| !MIN_DAYS.contains(&days))
    {
        return Err(invalid("advance_min_days", "OUT_OF_RANGE"));
    }
    let before = company(&mut tx).await?;
    if before.3 != input.expected_version {
        return Err(stale());
    }
    let wanted = (
        input.final_needs_sheet,
        input.leave_needs_sheet,
        input.advance_min_days,
    );
    if wanted != (before.0, before.1, before.2) {
        // The version decides again under the lock of the row, or of the unique key for a first one.
        let saved: Option<Uuid> = sqlx::query_scalar(
            "INSERT INTO eos_settlement_settings AS s (tenant_id, final_needs_sheet, leave_needs_sheet, advance_min_days, \
                    updated_by_membership_id) VALUES ($1, $2, $3, $4, $5) \
             ON CONFLICT (tenant_id) DO UPDATE SET final_needs_sheet = $2, leave_needs_sheet = $3, advance_min_days = $4, \
                    updated_by_membership_id = $5, updated_at = now(), version = s.version + 1 \
             WHERE s.version = $6 RETURNING id",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(input.final_needs_sheet)
        .bind(input.leave_needs_sheet)
        .bind(input.advance_min_days)
        .bind(caller.principal.membership_id)
        .bind(input.expected_version)
        .fetch_optional(&mut *tx)
        .await
        .map_err(query_failed("save settlement settings"))?;
        let id = saved.ok_or_else(stale)?;
        if input.final_needs_sheet && !before.0 {
            jobs::enqueue(&mut tx, settlement_sheet_job::first()).await?;
        }
        let told = |(last, leave, days): (bool, bool, Option<i32>)| {
            json!({
                "final_needs_sheet": last, "leave_needs_sheet": leave, "advance_min_days": days,
            })
        };
        audit::record(
            &mut tx,
            &Actor::from_principal(&caller.principal),
            meta,
            AuditEvent {
                action: SETTINGS_UPDATED,
                entity_type: "eos_settlement_settings",
                entity_id: Some(id),
                before: Some(told((before.0, before.1, before.2))),
                after: Some(told(wanted)),
            },
        )
        .await?;
    }
    let answer = now(module, &mut tx, caller).await?;
    tx.commit().await?;
    Ok(answer)
}

fn check(
    input: &GroupLeavePayInput,
    known: &[KnownAllowance],
    before: &Stated,
) -> Result<(), AppError> {
    let codes = &input.allowance_codes;
    match input.basis {
        LeavePayBasis::Full if codes.is_empty() => return Ok(()),
        LeavePayBasis::Full => return Err(invalid("allowance_codes", "NOT_ALLOWED")),
        LeavePayBasis::BasicPlus if codes.is_empty() => {
            return Err(invalid("allowance_codes", "REQUIRED"));
        }
        LeavePayBasis::BasicPlus if codes.len() > MAX_ALLOWANCES => {
            return Err(invalid("allowance_codes", "TOO_MANY"));
        }
        LeavePayBasis::BasicPlus => {}
    }
    let mut seen = BTreeSet::new();
    let problems: Vec<FieldError> = codes
        .iter()
        .enumerate()
        .filter_map(|(index, code)| {
            let found = known.iter().find(|one| one.code == *code);
            let problem = match found {
                None => "NOT_FOUND",
                Some(_) if !seen.insert(code) => "DUPLICATE",
                Some(one) if !one.in_use && !before.codes.contains(code) => "STOPPED",
                Some(_) => return None,
            };
            Some(field_error(format!("allowance_codes[{index}]"), problem))
        })
        .collect();
    if problems.is_empty() {
        Ok(())
    } else {
        Err(AppError::validation(problems))
    }
}

/// Needs `eos.rule.manage`. 404 unknown pay group; 400 as [`GroupLeavePayInput`] says; 409 `expected_version` STALE_VERSION. What is
/// below the full wage is saved and marked. Audited with the old and the new values; saving what stands changes nothing.
pub async fn set_group(
    module: &Eos,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    pay_group_id: Uuid,
    input: &GroupLeavePayInput,
) -> Result<SettlementSettings, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RULE_MANAGE).await?;
    let groups = payroll::pay_groups::all(&mut tx, None).await?;
    if !groups.iter().any(|group| group.id == pay_group_id) {
        return Err(AppError::not_found());
    }
    let before = stated_of(&mut tx)
        .await?
        .remove(&pay_group_id)
        .unwrap_or_default();
    if before.version != input.expected_version {
        return Err(stale());
    }
    let known = payroll::pay_items::known_allowances(&mut tx, module.today()).await?;
    check(input, &known, &before)?;
    let mut codes = input.allowance_codes.clone();
    codes.sort_unstable();
    if (input.basis, &codes) != (before.basis, &before.codes) {
        let saved: Option<Uuid> = sqlx::query_scalar(
            "INSERT INTO eos_group_leave_pay AS g (tenant_id, pay_group_id, basis, allowance_codes, updated_by_membership_id) \
             VALUES ($1, $2, $3, $4, $5) \
             ON CONFLICT (tenant_id, pay_group_id) DO UPDATE SET basis = $3, allowance_codes = $4, \
                    updated_by_membership_id = $5, updated_at = now(), version = g.version + 1 \
             WHERE g.version = $6 RETURNING id",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(pay_group_id)
        .bind(input.basis.db_value())
        .bind(&codes)
        .bind(caller.principal.membership_id)
        .bind(input.expected_version)
        .fetch_optional(&mut *tx)
        .await
        .map_err(query_failed("save what leave pay is counted on"))?;
        if saved.is_none() {
            return Err(stale());
        }
        audit::record(
            &mut tx,
            &Actor::from_principal(&caller.principal),
            meta,
            AuditEvent {
                action: LEAVE_PAY_UPDATED,
                entity_type: "payroll_pay_group",
                entity_id: Some(pay_group_id),
                before: Some(json!({ "basis": before.basis, "allowance_codes": before.codes })),
                after: Some(json!({ "basis": input.basis, "allowance_codes": codes })),
            },
        )
        .await?;
    }
    let answer = now(module, &mut tx, caller).await?;
    tx.commit().await?;
    Ok(answer)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(code: &str, in_use: bool, held: bool) -> KnownAllowance {
        KnownAllowance {
            code: code.to_owned(),
            name_ar: "بدل".to_owned(),
            name_en: None,
            in_use,
            held,
        }
    }

    fn input(basis: LeavePayBasis, codes: &[&str]) -> GroupLeavePayInput {
        GroupLeavePayInput {
            basis,
            allowance_codes: codes.iter().map(|code| (*code).to_owned()).collect(),
            expected_version: 0,
        }
    }

    #[test]
    fn the_basic_salary_alone_is_refused_and_every_code_is_known() {
        let list = [known("HOUSING", true, false), known("OLD", false, true)];
        let told = |basis, codes: &[&str], before: &Stated| -> Vec<(String, String)> {
            check(&input(basis, codes), &list, before)
                .err()
                .map(|error| error.details)
                .unwrap_or_default()
                .into_iter()
                .map(|one| (one.field, one.code))
                .collect()
        };
        let none = Stated::default();
        let one = |field: &str, code: &str| vec![(field.to_owned(), code.to_owned())];
        assert_eq!(told(LeavePayBasis::Full, &[], &none), []);
        assert_eq!(
            told(LeavePayBasis::Full, &["HOUSING"], &none),
            one("allowance_codes", "NOT_ALLOWED")
        );
        assert_eq!(
            told(LeavePayBasis::BasicPlus, &[], &none),
            one("allowance_codes", "REQUIRED")
        );
        assert_eq!(told(LeavePayBasis::BasicPlus, &["HOUSING"], &none), []);
        assert_eq!(
            told(
                LeavePayBasis::BasicPlus,
                &["HOUSING", "HOUSING", "NONE", "OLD"],
                &none
            ),
            [
                ("allowance_codes[1]".to_owned(), "DUPLICATE".to_owned()),
                ("allowance_codes[2]".to_owned(), "NOT_FOUND".to_owned()),
                ("allowance_codes[3]".to_owned(), "STOPPED".to_owned()),
            ]
        );
        let chosen = Stated {
            basis: LeavePayBasis::BasicPlus,
            codes: vec!["OLD".to_owned()],
            version: 1,
        };
        assert_eq!(told(LeavePayBasis::BasicPlus, &["OLD"], &chosen), []);
    }
}
