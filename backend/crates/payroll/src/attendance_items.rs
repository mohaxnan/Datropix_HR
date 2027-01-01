//! The deductions that attendance and leave work out, as the company and each pay group set them (T-0280 S3d, migration 0135,
//! ADR-0018 amendment 1, rows 4, 7 and 10): what a day or an hour of each is priced from, and whether it is taken at all
//! ([`crate::item_switches`]).
//!
//! The company writes the BASE only; the frame around it belongs to the program, is stored with it and shown
//! ([`crate::item_base`]). The pay group wins over the company; where neither states anything the base is the full wage (of a
//! penalty the basic salary).
//! A base is made of the full wage, the basic salary and allowances in use: at most 60 parts and 10 brackets inside each other. What only says how many days or hours are taken off is not offered in it.
//!
//! **The law holds over it**: no line takes more than the same days at the full wage ([`crate::item_base::at_its_base`]).
//!
//! **A penalty** is fixed when it is recorded and told to the employee: its base (built in: the basic salary) is read then, and a
//! change reaches no penalty that is recorded. **Overtime** has a floor in place of the limit ([`crate::calc`]).
//!
//! Stored in `payroll_item_settings` as a DEDUCTION (overtime: an ADDITION) with the code of its payslip line. A
//! change marks the calculated runs it reaches; a run that was sent, or was ever locked, keeps what it was calculated with.
//!
//! Rights as the pay items: read `payroll.run.read`, change and check `payroll.component.manage`. Changes are audited with the
//! rule in words.

use access::Caller;
use audit::{Actor, AuditEvent, RequestMeta};
use db::TenantTx;
use kernel::AppError;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tenancy::settings::{SheetPolicy, sheet_policy};
use uuid::Uuid;

use crate::calc::{EARLY_LEAVE, SHORT_HOURS};
use crate::company_names::lock_open_runs;
use crate::components::hold_allowance_codes;
use crate::entry_names::label;
use crate::formula::{Formula, Limits, Part, Problem, Variable, Vocabulary};
use crate::item_base::{self, ABSENCE, BASE_ITEMS, LATE, PENALTY, kind_of};
use crate::item_settings::{
    self, FormulaCheck, FormulaWords, ITEM_SETTING_UPDATED, ItemFormula, NOT_OFFERED, Names,
    Stated, allowances, known_group, mark_runs, names_of,
};
use crate::item_switches::{rule_in, setting_key, taking};
use crate::pay_items::{PayItem, PayItemCalculation, PayItemKind};
use crate::{COMPONENT_MANAGE, Payroll, RUN_READ, conflict, invalid, query_failed};

/// What a base may name beside the allowances.
const OF_A_BASE: [Variable; 2] = [Variable::FullPackage, Variable::BasicSalary];

/// A deduction that attendance or leave works out, a disciplinary penalty or overtime, for the company or for one pay group.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AttendanceItem {
    /// The code of its payslip line: UNPAID_LEAVE, SICK_LEAVE_REDUCED, ABSENCE, LATE, EARLY_LEAVE, SHORT_HOURS,
    /// MISSING_PUNCH, DISCIPLINARY_DEDUCTION or OVERTIME. Of a missing punch only the days that somebody settled as not worked
    /// on the attendance sheet are taken; every other one costs nothing. DISCIPLINARY_DEDUCTION is every penalty that takes
    /// money: its base is read when a violation is recorded, and a recorded one keeps its amount.
    pub code: String,
    /// ADDITION for OVERTIME, DEDUCTION for the others.
    pub kind: PayItemKind,
    pub name_ar: String,
    pub name_en: String,
    /// Null: the company.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub pay_group_id: Option<Uuid>,
    /// Sent back as `expected_version`. 0: nothing is stated here yet.
    pub version: i32,
    /// It is deducted. False: what attendance finds stays on the sheet, and no line takes it.
    pub enabled: bool,
    /// Not stated here: a pay group follows the company, the company the built-in value.
    pub enabled_inherited: bool,
    /// `enabled` can be sent here. Never for unpaid leave, sick days, penalties and overtime. Of the minutes and of a missing
    /// punch the company's switch is a company setting: `setting_key`.
    pub may_switch: bool,
    /// `enabled: true` can be sent here as well. False with `may_switch`: a pay group can only send false, or null to follow the
    /// company. So it is for LATE, EARLY_LEAVE and SHORT_HOURS: the attendance sheet counts minutes by the company's switch.
    pub may_switch_on: bool,
    /// Only for LATE, EARLY_LEAVE, SHORT_HOURS and MISSING_PUNCH: the key of the company setting that is the company's switch, changed like every
    /// setting. A month whose attendance sheet is confirmed keeps the value of that time, unless the pay group states its own.
    /// Early leave, short hours and a missing punch are only ever taken from a confirmed or open sheet, never from live
    /// attendance.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub setting_key: Option<String>,
    /// What a day or an hour is priced from, as the company writes it. In force here, maybe the company's or the built-in one:
    /// the full wage, of a penalty the basic salary.
    pub base: Vec<Part>,
    /// Not stated here: a pay group follows the company, the company the built-in base.
    pub base_inherited: bool,
    /// The whole formula, the base in its frame. Nobody is charged more than the same days or minutes at the full wage, and no
    /// hour of overtime pays less than the hour of the full wage and half the hour of the basic salary.
    pub formula: ItemFormula,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AttendanceItemList {
    /// Always all of them, in the order to show them.
    pub items: Vec<AttendanceItem>,
    /// What a base may be made of: the same for every item.
    pub base_words: FormulaWords,
}

/// What the company or the pay group states about the item from now on. It replaces what was stated.
#[derive(Debug, Clone, Default, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct AttendanceItemInput {
    /// The `version` that was read.
    pub expected_version: i32,
    /// Null or left out: not stated here. NOT_OFFERED where `may_switch` is false, and true where `may_switch_on` is.
    #[serde(default)]
    pub enabled: Option<bool>,
    /// At most 60 parts. Null or left out: not stated here, so the base of the company, or the built-in one, is in force.
    #[serde(default)]
    pub base: Option<Vec<Part>>,
}

/// A base to look at without saving it.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct AttendanceItemCheckInput {
    pub base: Vec<Part>,
}

fn vocabulary(allowances: &[PayItem]) -> Vocabulary {
    Vocabulary {
        variables: OF_A_BASE.to_vec(),
        items: item_settings::items_in_use(allowances),
        own: String::new(),
    }
}

fn problems_of(base: &[Part], known: &Vocabulary) -> Vec<Problem> {
    Formula::read(base, Limits::BASE, Some(known))
        .err()
        .unwrap_or_default()
}

fn known(code: &str) -> Result<&'static str, AppError> {
    BASE_ITEMS
        .into_iter()
        .find(|known| *known == code)
        .ok_or_else(AppError::not_found)
}

fn may_switch(code: &str, pay_group_id: Option<Uuid>) -> bool {
    code == ABSENCE || (pay_group_id.is_some() && setting_key(code).is_some())
}

/// The sheet reconciles the minutes by the company's policy only. Were they taken for a group alone, a punch corrected after the
/// lock would open no difference, and nobody would be paid back.
fn may_switch_on(code: &str, pay_group_id: Option<Uuid>) -> bool {
    may_switch(code, pay_group_id) && !matches!(code, LATE | EARLY_LEAVE | SHORT_HOURS)
}

fn answer(
    code: &str,
    pay_group_id: Option<Uuid>,
    (company, group): &(Stated, Stated),
    (names, mut policy): (&Names, SheetPolicy),
) -> Result<AttendanceItem, AppError> {
    let own = if pay_group_id.is_some() {
        group
    } else {
        company
    };
    let stated = own.formula.as_ref().or(company.formula.as_ref());
    let built_in = || item_base::whole(code, &item_base::built_in(code));
    let parts = stated
        .cloned()
        .or_else(built_in)
        .ok_or_else(AppError::internal)?;
    let base = item_base::base_in(code, &parts)
        .ok_or_else(|| {
            tracing::error!(item = %code, "the stored base of an attendance item does not read");
            AppError::internal()
        })?
        .to_vec();
    let of_company = match rule_in(&mut policy, code) {
        Some(rule) => *rule == taking(code),
        None => company.enabled.unwrap_or(true),
    };
    let (name_ar, name_en) = label(code).ok_or_else(AppError::internal)?;
    Ok(AttendanceItem {
        code: code.to_owned(),
        kind: kind_of(code),
        name_ar: name_ar.to_owned(),
        name_en: name_en.to_owned(),
        pay_group_id,
        version: own.version,
        enabled: own.enabled.unwrap_or(of_company),
        enabled_inherited: own.enabled.is_none(),
        may_switch: may_switch(code, pay_group_id),
        may_switch_on: may_switch_on(code, pay_group_id),
        setting_key: setting_key(code).map(str::to_owned),
        base,
        base_inherited: own.formula.is_none(),
        formula: ItemFormula {
            sentence: crate::formula::sentence(&parts, code, names),
            parts,
        },
    })
}

/// Needs `payroll.run.read`. 404 for a pay group the company does not have.
pub async fn list(
    module: &Payroll,
    caller: &Caller<'_>,
    pay_group_id: Option<Uuid>,
) -> Result<AttendanceItemList, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RUN_READ).await?;
    known_group(&mut tx, pay_group_id).await?;
    let allowances = allowances(module, &mut tx).await?;
    let names = names_of(&allowances);
    let policy = sheet_policy(&mut tx).await?;
    let mut items = Vec::with_capacity(BASE_ITEMS.len());
    for code in BASE_ITEMS {
        let stated = item_settings::read(&mut tx, kind_of(code), code, pay_group_id).await?;
        items.push(answer(code, pay_group_id, &stated, (&names, policy))?);
    }
    tx.commit().await?;
    Ok(AttendanceItemList {
        items,
        base_words: item_settings::words_of(&OF_A_BASE, allowances, "", Limits::BASE),
    })
}

/// Needs `payroll.component.manage`. Every problem of a base, and the whole formula with it in words; nothing is saved. 404
/// unknown item.
pub async fn check(
    module: &Payroll,
    caller: &Caller<'_>,
    code: &str,
    input: &AttendanceItemCheckInput,
) -> Result<FormulaCheck, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, COMPONENT_MANAGE).await?;
    let code = known(code)?;
    let allowances = allowances(module, &mut tx).await?;
    tx.commit().await?;
    let problems = problems_of(&input.base, &vocabulary(&allowances));
    // A list that is too long is not read out.
    let said = &input.base[..input.base.len().min(Limits::BASE.parts)];
    let parts = item_base::whole(code, said).ok_or_else(AppError::internal)?;
    Ok(FormulaCheck::of(
        &problems,
        crate::formula::sentence(&parts, code, &names_of(&allowances)),
    ))
}

/// Needs `payroll.component.manage`. What the company (`pay_group_id` None) or one pay group states about the item from now on.
/// 404 unknown item or pay group. 400 `enabled` NOT_OFFERED; `base` or `base.<place of the part>` with a [`crate::formula::ProblemCode`]. 409 `expected_version`
/// STALE_VERSION. Audited.
pub async fn set(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    code: &str,
    pay_group_id: Option<Uuid>,
    input: &AttendanceItemInput,
) -> Result<AttendanceItem, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, COMPONENT_MANAGE).await?;
    let code = known(code)?;
    known_group(&mut tx, pay_group_id).await?;
    // An allowance the base names is neither deleted nor switched off meanwhile.
    hold_allowance_codes(&mut tx).await?;
    lock_open_runs(&mut tx).await?;
    let before = item_settings::read(&mut tx, kind_of(code), code, pay_group_id).await?;
    let own = if pay_group_id.is_some() {
        &before.1
    } else {
        &before.0
    };
    if own.version != input.expected_version {
        return Err(conflict(
            "Somebody else changed this setting. Read it again.",
            "expected_version",
            "STALE_VERSION",
        ));
    }
    let offered = match input.enabled {
        Some(true) => may_switch_on(code, pay_group_id),
        Some(false) => may_switch(code, pay_group_id),
        None => true,
    };
    if !offered {
        return Err(invalid("enabled", NOT_OFFERED));
    }
    let allowances = allowances(module, &mut tx).await?;
    if let Some(base) = &input.base {
        let problems = problems_of(base, &vocabulary(&allowances));
        if !problems.is_empty() {
            let detail = |problem: &Problem| item_settings::as_detail("base", problem);
            return Err(AppError::validation(problems.iter().map(detail).collect()));
        }
    }
    let formula = input
        .base
        .as_ref()
        .and_then(|base| item_base::whole(code, base));
    let names = names_of(&allowances);
    let shown = (&names, sheet_policy(&mut tx).await?);
    let was = answer(code, pay_group_id, &before, shown)?;
    let switched = own.enabled != input.enabled;
    if own.formula == formula && !switched {
        tx.commit().await?;
        return Ok(was);
    }
    write(
        &mut tx,
        code,
        pay_group_id,
        (input.enabled, formula.as_deref()),
    )
    .await?;
    let item = (kind_of(code), code);
    if code != PENALTY {
        mark_runs(&mut tx, item, pay_group_id, switched).await?;
    }
    let after = item_settings::read(&mut tx, kind_of(code), code, pay_group_id).await?;
    let now = answer(code, pay_group_id, &after, shown)?;
    record(&mut tx, caller, meta, &was, &now).await?;
    tx.commit().await?;
    Ok(now)
}

async fn write(
    tx: &mut TenantTx,
    code: &str,
    pay_group_id: Option<Uuid>,
    (enabled, formula): (Option<bool>, Option<&[Part]>),
) -> Result<(), AppError> {
    let parts = formula
        .map(serde_json::to_value)
        .transpose()
        .map_err(|_| AppError::internal())?;
    sqlx::query(
        "INSERT INTO payroll_item_settings (tenant_id, pay_group_id, item_kind, item_code, calculation, formula, enabled) \
         VALUES ($1, $2, $3, $4, $5, $6, $7) \
         ON CONFLICT ON CONSTRAINT payroll_item_settings_scope DO UPDATE SET \
             calculation = EXCLUDED.calculation, formula = EXCLUDED.formula, enabled = EXCLUDED.enabled",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(pay_group_id)
    .bind(kind_of(code).as_db())
    .bind(code)
    .bind(formula.map(|_| PayItemCalculation::Formula.as_db()))
    .bind(parts)
    .bind(enabled)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("write the setting of an attendance item"))?;
    Ok(())
}

async fn record(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    before: &AttendanceItem,
    after: &AttendanceItem,
) -> Result<(), AppError> {
    let id = item_settings::row_id(tx, after.kind, &after.code, after.pay_group_id).await?;
    let shown = |item: &AttendanceItem| {
        json!({
            "enabled": item.enabled, "enabled_inherited": item.enabled_inherited, "formula": item.formula,
            "base_inherited": item.base_inherited,
        })
    };
    let mut stated = shown(after);
    stated["item"] =
        json!({ "kind": after.kind, "code": after.code, "pay_group_id": after.pay_group_id });
    audit::record(
        tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: ITEM_SETTING_UPDATED,
            entity_type: "payroll_item_setting",
            entity_id: Some(id),
            before: Some(shown(before)),
            after: Some(stated),
        },
    )
    .await?;
    Ok(())
}
