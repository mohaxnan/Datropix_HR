//! What the company, or one pay group, sets for a pay item (T-0280 S3a, migration 0131, ADR-0018 with amendment 1): switch,
//! payment way, way of working out and formula, as one setting with one version. The pay group wins over the company, value by
//! value; what neither states is the built-in value: on, in the run, a fixed amount per employee, and for the salary and housing
//! the formula that says how the run pays them by days ([`crate::item_rules::built_in`]).
//!
//! **What can be chosen today** is in every answer (`offered_…`); anything else is refused (400 [`NOT_OFFERED`]), so nothing is
//! stored that has no effect:
//! - way of working out: a formula for an allowance of the company's list and for the contract's housing, for the company or a
//!   pay group. Additions and deductions are amounts somebody enters. Basic and other allowances are what the contract says
//!   (409 CONTRACT_ITEM). The amount of housing stays in the contract, and no formula pays less than it ([`crate::item_rules`]).
//! - switch: the company's. It is the switch of the item itself ([`crate::pay_items`], with its refusals); of housing it can be
//!   switched off only while no contract grants it. An item whose filling page is missing is locked ([`SwitchLock`]). A pay
//!   group can state its own for an addition or a deduction that is entered, and wins with it ([`crate::entry_switches`]); not
//!   for an allowance, which stands on the employees' salaries.
//! - payment way: of an addition in the run, outside it, or both with a default ([`crate::entry_ways`]); everything else is
//!   paid in the run. The way and its default go together: both of the group, or both of the company. An entry keeps the way it
//!   was saved with, so a change marks no run.
//!
//! **Formulas.** Read and checked by [`crate::formula`]; what they give is [`crate::item_rules`]. A set of formulas that forms a
//! circle is refused for the company and for every group it would reach. An allowance that a formula in force names is neither
//! deleted nor switched off (409 [`IN_FORMULA`], and a trigger).
//!
//! **Runs.** A change of the way of working out marks every calculated run it reaches for a new calculation. A run that was
//! sent, or was ever locked, keeps the formulas it was calculated with.
//!
//! Rights: as the pay items: read `payroll.run.read`, change and check `payroll.component.manage`. Changes are audited with the
//! old and the new values. Lock order as in [`crate::pay_items`]: allowance codes, open runs, the item, the setting.

use std::collections::{BTreeMap, BTreeSet};

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use db::TenantTx;
use kernel::{AppError, FieldError};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Value as Json, json};
use uuid::Uuid;

use crate::calc::HOUSING;
use crate::company_names::lock_open_runs;
use crate::components::hold_allowance_codes;
use crate::entry_ways::{EntryPaymentWay, ItemWays};
use crate::formula::{
    Formula, ItemName, Limits, Part, Problem, ProblemCode, Sentence, TextValue, Variable,
    Vocabulary, order_of, sentence,
};
use crate::item_rules::{self, StatedFormulas, in_force, uses};
use crate::pay_items::{
    self, PayItem, PayItemCalculation, PayItemKind, PayItemPatch, PayItemSource, SwitchLock,
};
use crate::runs::EntryKind;
use crate::trip_switch::{self, Reach};
use crate::{COMPONENT_MANAGE, Payroll, RUN_READ, conflict, field_error, invalid, query_failed};

pub const ITEM_SETTING_UPDATED: Action = Action::new("payroll.pay_item_setting.update");

/// 400 detail code: a value that cannot be chosen (yet). See the module text.
pub const NOT_OFFERED: &str = "NOT_OFFERED";
/// 409 detail code (field `stopped` or `code`): a formula in force names the item. One more detail for each: field
/// `formula_of:<code of the allowance, or of the line for days and hours taken off>`, code `COMPANY` or the id of the pay group.
pub const IN_FORMULA: &str = "IN_FORMULA";

/// How an addition, an allowance or a deduction reaches the employee.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PaymentWay {
    /// With the salary, in the payroll run.
    InRun,
    /// By hand, outside the run.
    OutsideRun,
    /// The one or the other, chosen each time.
    Both,
}

impl PaymentWay {
    pub(crate) const fn as_db(self) -> &'static str {
        match self {
            PaymentWay::InRun => "IN_RUN",
            PaymentWay::OutsideRun => "OUTSIDE_RUN",
            PaymentWay::Both => "BOTH",
        }
    }

    pub(crate) fn from_db(value: &str) -> Option<Self> {
        [PaymentWay::InRun, PaymentWay::OutsideRun, PaymentWay::Both]
            .into_iter()
            .find(|way| way.as_db() == value)
    }
}

/// The payment ways that can be chosen for an item of this kind.
pub(crate) const fn offered_payment_ways(kind: PayItemKind) -> &'static [PaymentWay] {
    match kind {
        PayItemKind::Addition => &[PaymentWay::InRun, PaymentWay::OutsideRun, PaymentWay::Both],
        PayItemKind::Allowance | PayItemKind::Deduction => &[PaymentWay::InRun],
    }
}

/// A formula with its rule in words.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ItemFormula {
    pub parts: Vec<Part>,
    /// With the names the items have today.
    pub sentence: Sentence,
}

/// The setting of a pay item for the company or for one pay group.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayItemSetting {
    pub kind: PayItemKind,
    pub code: String,
    /// Null: the company.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub pay_group_id: Option<Uuid>,
    /// Sent back as `expected_version`. 0: nothing is stated here yet.
    pub version: i32,
    /// The item is in use.
    pub enabled: bool,
    /// Not stated here: a pay group follows the company, the company the built-in value. So for the next two.
    pub enabled_inherited: bool,
    pub payment_way: PaymentWay,
    /// Of `default_payment_way` too.
    pub payment_way_inherited: bool,
    /// The way a new entry takes when none is chosen: with BOTH the one that was set, else the only one. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub default_payment_way: EntryPaymentWay,
    /// FORMULA: `formula` works the amount out. Of both.
    pub calculation: PayItemCalculation,
    pub calculation_inherited: bool,
    /// The formula in force here, maybe the company's, or the built-in one of BASIC and HOUSING: what they pay when nobody
    /// states anything. Null for a fixed amount.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub formula: Option<ItemFormula>,
    /// `enabled` can be changed here: by the company, and for an addition or a deduction by a pay group too. Where a pay group
    /// cannot, send null. False also while `switch_lock` says why: send `enabled` as it is.
    pub may_switch: bool,
    /// Why it cannot be switched off here (409 `stopped` SWITCH_LOCKED). Null: nothing locks it. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub switch_lock: Option<SwitchLock>,
    /// The ways that can be chosen; another one is refused (400 NOT_OFFERED).
    pub offered_payment_ways: Vec<PaymentWay>,
    /// As `offered_payment_ways`.
    pub offered_calculations: Vec<PayItemCalculation>,
}

/// What the company or the pay group states from now on. It replaces what was stated: a value that is null or left out is not
/// stated. Only `enabled` cannot be left out where it can be changed.
#[derive(Debug, Clone, Default, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PayItemSettingInput {
    /// The `version` that was read.
    pub expected_version: i32,
    /// The company always says it (REQUIRED). For an addition or a deduction a pay group always says it too: true, false, or null to
    /// follow the company; left out it is REQUIRED, so no switch is cleared unsaid. For an allowance a pay group cannot
    /// (NOT_OFFERED): null or left out. Switching off: 409 `stopped` IN_OPEN_RUN while an open run it reaches has an amount of
    /// the item.
    #[cfg_attr(feature = "openapi", schema(value_type = Option<bool>))]
    #[serde(default, deserialize_with = "present")]
    pub enabled: Option<Option<bool>>,
    /// For an addition also OUTSIDE_RUN or BOTH. Entries that exist keep their way.
    #[serde(default)]
    pub payment_way: Option<PaymentWay>,
    /// Goes with `payment_way` and is one of its ways (else NOT_ALLOWED). Left out with BOTH: in the run.
    #[serde(default)]
    pub default_payment_way: Option<EntryPaymentWay>,
    #[serde(default)]
    pub calculation: Option<PayItemCalculation>,
    /// Needed with FORMULA (REQUIRED), NOT_ALLOWED without it. At most 400 parts.
    /// The item's own code in it means the amount entered for the employee, as FIXED_AMOUNT does, and cannot loop. Items that use
    /// each other in a circle are refused (CIRCLE).
    #[serde(default)]
    pub formula: Option<Vec<Part>>,
}

/// A field that is there (`Some`), with its value or null.
pub(crate) fn present<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    deserializer: D,
) -> Result<Option<Option<T>>, D::Error> {
    Option::<T>::deserialize(deserializer).map(Some)
}

/// A formula to look at without saving it.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct FormulaCheckInput {
    /// For which pay group; null or left out: the company. A circle is looked for there.
    #[serde(default)]
    pub pay_group_id: Option<Uuid>,
    pub parts: Vec<Part>,
}

/// One thing that is wrong with a formula.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct FormulaProblem {
    pub code: ProblemCode,
    /// The part it is about, counted from 0. Null: the formula as a whole.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub at: Option<usize>,
    pub text_ar: String,
    pub text_en: String,
    /// CIRCLE: the items of the circle, in the order they use each other. Otherwise empty.
    pub items: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct FormulaCheck {
    /// It can be saved: `problems` is empty.
    pub valid: bool,
    /// In the order of the parts.
    pub problems: Vec<FormulaProblem>,
    /// What stands there, in words; also for a formula that is not valid.
    pub sentence: Sentence,
}

/// A variable a formula may use.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct FormulaVariable {
    /// `key` of a part VARIABLE.
    pub key: Variable,
    pub name_ar: String,
    pub name_en: String,
    /// What its name does not say, to show with it. Null: the name says it all. In both languages or in none.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub description_ar: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub description_en: Option<String>,
    /// The texts it can be compared with, by `=` only. Empty: it is a number, or for FIXED_TERM_CONTRACT a condition.
    pub texts: Vec<FormulaText>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct FormulaText {
    /// `value` of a part TEXT.
    pub value: TextValue,
    pub name_ar: String,
    pub name_en: String,
}

/// An allowance a formula may use.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct FormulaItem {
    /// `code` of a part ITEM.
    pub code: String,
    pub name_ar: String,
    pub name_en: String,
}

/// What a formula of this item may be made of.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct FormulaWords {
    pub variables: Vec<FormulaVariable>,
    /// The allowances in use, without the item itself: the amount entered for the employee is the variable `FIXED_AMOUNT`.
    pub items: Vec<FormulaItem>,
    pub max_parts: usize,
    /// Brackets inside each other, those of functions included.
    pub max_depth: usize,
}

/// What an allowance may use. The full wage is not offered: the allowance is a part of it. VACATION_DAYS and DAYS_TYPE are about
/// a leave that is paid ahead, which no run does yet; their description says so ([`Variable::description`]).
const OF_AN_ALLOWANCE: [Variable; 7] = [
    Variable::FixedAmount,
    Variable::BasicSalary,
    Variable::DaysInMonth,
    Variable::WorkingDays,
    Variable::VacationDays,
    Variable::DaysType,
    Variable::HoursInDay,
];

// --- reading -------------------------------------------------------------------------------------

/// The row of one scope.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Stated {
    pub version: i32,
    pub enabled: Option<bool>,
    pub ways: Option<ItemWays>,
    calculation: Option<PayItemCalculation>,
    pub formula: Option<Vec<Part>>,
    /// Of the company's row only: what it says about an item without a row of its own.
    pub description: Option<String>,
}

#[derive(sqlx::FromRow)]
struct Row {
    pay_group_id: Option<Uuid>,
    version: i32,
    enabled: Option<bool>,
    payment_way: Option<String>,
    default_way: Option<String>,
    calculation: Option<String>,
    formula: Option<Json>,
    description: Option<String>,
}

impl Stated {
    fn of(row: Row) -> Result<Self, AppError> {
        let default = row
            .default_way
            .map(|way| EntryPaymentWay::from_db(&way).ok_or_else(AppError::internal))
            .transpose()?;
        Ok(Stated {
            version: row.version,
            enabled: row.enabled,
            description: row.description,
            ways: row
                .payment_way
                .map(|way| PaymentWay::from_db(&way).ok_or_else(AppError::internal))
                .transpose()?
                .map(|way| ItemWays::stored(way, default)),
            calculation: row
                .calculation
                .map(|way| PayItemCalculation::from_db(&way).ok_or_else(AppError::internal))
                .transpose()?,
            formula: row
                .formula
                .map(serde_json::from_value)
                .transpose()
                .map_err(|_| AppError::internal())?,
        })
    }
}

/// What the company and `pay_group_id` state about one item.
pub(crate) async fn read(
    tx: &mut TenantTx,
    kind: PayItemKind,
    code: &str,
    pay_group_id: Option<Uuid>,
) -> Result<(Stated, Stated), AppError> {
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT pay_group_id, version, enabled, payment_way, default_way, calculation, formula, description \
         FROM payroll_item_settings \
         WHERE tenant_id = $1 AND item_kind = $2 AND item_code = $3 AND (pay_group_id IS NULL OR pay_group_id = $4)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(kind.as_db())
    .bind(code)
    .bind(pay_group_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the setting of a pay item"))?;
    let (mut company, mut group) = (Stated::default(), Stated::default());
    for row in rows {
        if row.pay_group_id.is_some() {
            group = Stated::of(row)?;
        } else {
            company = Stated::of(row)?;
        }
    }
    Ok((company, group))
}

fn offered_calculations(item: &PayItem) -> Vec<PayItemCalculation> {
    if has_formula(item) {
        vec![PayItemCalculation::FixedAmount, PayItemCalculation::Formula]
    } else if item_rules::built_in(&item.code).is_some() {
        vec![PayItemCalculation::Formula]
    } else {
        vec![PayItemCalculation::FixedAmount]
    }
}

/// Whether the item can have a formula at all.
fn has_formula(item: &PayItem) -> bool {
    item.kind == PayItemKind::Allowance
        && (item.source != PayItemSource::Contract || item.code == HOUSING)
}

/// Whether the company, or this pay group, has a switch of the item. It may be locked ([`SwitchLock`]).
fn has_switch(item: &PayItem, pay_group_id: Option<Uuid>) -> bool {
    (item.source != PayItemSource::Contract || item.code == HOUSING)
        && (pay_group_id.is_none() || item.kind != PayItemKind::Allowance)
}

/// The setting as it is in force for the company or the group.
fn answer(
    item: &PayItem,
    pay_group_id: Option<Uuid>,
    (company, group): &(Stated, Stated),
    names: &BTreeMap<String, ItemName>,
) -> PayItemSetting {
    let own = if pay_group_id.is_some() {
        group
    } else {
        company
    };
    // The formula comes with the way of working out: both of the group, or both of the company.
    let by = if own.calculation.is_some() {
        own
    } else {
        company
    };
    let (calculation, parts) = match by.calculation {
        Some(calculation) => (calculation, by.formula.clone()),
        None => match item_rules::built_in(&item.code) {
            Some(parts) => (PayItemCalculation::Formula, Some(parts)),
            None => (PayItemCalculation::FixedAmount, None),
        },
    };
    let built_in = match item.kind {
        PayItemKind::Addition => ItemWays::built_in(EntryKind::Addition, &item.code),
        PayItemKind::Allowance | PayItemKind::Deduction => ItemWays::BUILT_IN,
    };
    let paid = own.ways.or(company.ways).unwrap_or(built_in);
    let enabled = own.enabled.unwrap_or(item.stopped_at.is_none());
    let switch_lock = SwitchLock::of(item.kind, &item.code, enabled);
    PayItemSetting {
        kind: item.kind,
        code: item.code.clone(),
        pay_group_id,
        version: own.version,
        enabled,
        enabled_inherited: pay_group_id.is_some() && own.enabled.is_none(),
        payment_way: paid.way,
        payment_way_inherited: own.ways.is_none(),
        default_payment_way: paid.default,
        calculation,
        calculation_inherited: own.calculation.is_none(),
        formula: parts.map(|parts| ItemFormula {
            sentence: sentence(&parts, &item.code, names),
            parts,
        }),
        may_switch: has_switch(item, pay_group_id) && switch_lock.is_none(),
        switch_lock,
        offered_payment_ways: offered_payment_ways(item.kind).to_vec(),
        offered_calculations: offered_calculations(item),
    }
}

/// Every allowance with its names, and whether it is in use.
pub(crate) async fn allowances(
    module: &Payroll,
    tx: &mut TenantTx,
) -> Result<Vec<PayItem>, AppError> {
    pay_items::items_of(module, tx, PayItemKind::Allowance).await
}

/// Code → name.
pub(crate) type Names = BTreeMap<String, ItemName>;

pub(crate) fn names_of(allowances: &[PayItem]) -> Names {
    allowances
        .iter()
        .map(|item| {
            let en = item.name_en.as_ref().unwrap_or(&item.name_ar);
            let name = ItemName {
                ar: item.name_ar.clone(),
                en: en.clone(),
            };
            (item.code.clone(), name)
        })
        .collect()
}

/// What a formula of `own` may name.
fn vocabulary(allowances: &[PayItem], own: &str) -> Vocabulary {
    Vocabulary {
        variables: OF_AN_ALLOWANCE.to_vec(),
        items: items_in_use(allowances),
        own: own.to_owned(),
    }
}

/// The allowances a formula can name, and whether each is in use. The basic salary is a variable, so there is one way to name
/// it.
pub(crate) fn items_in_use(allowances: &[PayItem]) -> BTreeMap<String, bool> {
    allowances
        .iter()
        .filter(|item| item.code != "BASIC")
        .map(|item| (item.code.clone(), item.stopped_at.is_none()))
        .collect()
}

/// 404 for a pay group the company does not have.
pub(crate) async fn known_group(
    tx: &mut TenantTx,
    pay_group_id: Option<Uuid>,
) -> Result<(), AppError> {
    let Some(id) = pay_group_id else {
        return Ok(());
    };
    let known: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM payroll_pay_groups WHERE tenant_id = $1 AND id = $2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("find the pay group of an item setting"))?;
    if known {
        Ok(())
    } else {
        Err(AppError::not_found())
    }
}

/// Needs `payroll.run.read`. 404 unknown item or pay group.
pub async fn get(
    module: &Payroll,
    caller: &Caller<'_>,
    kind: PayItemKind,
    code: &str,
    pay_group_id: Option<Uuid>,
) -> Result<PayItemSetting, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RUN_READ).await?;
    known_group(&mut tx, pay_group_id).await?;
    let item = pay_items::item(module, &mut tx, kind, code).await?;
    let names = names_of(&allowances(module, &mut tx).await?);
    let stated = read(&mut tx, kind, code, pay_group_id).await?;
    tx.commit().await?;
    Ok(answer(&item, pay_group_id, &stated, &names))
}

/// Needs `payroll.run.read`. What a formula of this item may be made of. 404 unknown item; 409 `code` NO_FORMULA for an item
/// that cannot have one, CONTRACT_ITEM for the basic salary and the other allowances of the contract.
pub async fn words(
    module: &Payroll,
    caller: &Caller<'_>,
    kind: PayItemKind,
    code: &str,
) -> Result<FormulaWords, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RUN_READ).await?;
    let item = pay_items::item(module, &mut tx, kind, code).await?;
    refuse_without_formula(&item)?;
    let allowances = allowances(module, &mut tx).await?;
    tx.commit().await?;
    Ok(words_of(&OF_AN_ALLOWANCE, allowances, code, Limits::WHOLE))
}

/// The allowances that a formula which belongs to no pay item may name (the formulas of a settlement, module `eos`).
#[derive(Debug, Clone, Default)]
pub struct FormulaAllowances(Vec<PayItem>);

impl FormulaAllowances {
    /// No permission check: the caller checks its own.
    pub async fn read(module: &Payroll, tx: &mut TenantTx) -> Result<Self, AppError> {
        Ok(Self(allowances(module, tx).await?))
    }

    /// `variables` and the allowances in use in words.
    pub fn words(&self, variables: &[Variable]) -> FormulaWords {
        words_of(variables, self.0.clone(), "", Limits::WHOLE)
    }

    /// What a new formula may name: an allowance that is off is refused (ITEM_OFF).
    pub fn vocabulary(&self, variables: Vec<Variable>) -> Vocabulary {
        Vocabulary {
            variables,
            items: items_in_use(&self.0),
            own: String::new(),
        }
    }
}

/// The names of everything a formula can name as an allowance, also of one that is off or taken off the list: a stored formula may
/// still name it.
pub async fn formula_names(tx: &mut TenantTx) -> Result<BTreeMap<String, ItemName>, AppError> {
    let name = |ar: &str, en: &str| ItemName {
        ar: ar.to_owned(),
        en: en.to_owned(),
    };
    let of_contract = [HOUSING, "OTHER"]
        .into_iter()
        .filter_map(|code| crate::entry_names::label(code).map(|(ar, en)| (code, ar, en)));
    let ready = crate::components::READY_ALLOWANCES
        .iter()
        .map(|ready| (ready.code, ready.name_ar, ready.name_en));
    let mut names: BTreeMap<String, ItemName> = of_contract
        .chain(ready)
        .map(|(code, ar, en)| (code.to_owned(), name(ar, en)))
        .collect();
    let own = crate::components::current_names(tx).await?;
    names.extend(
        own.into_values()
            .map(|own| (own.code, name(&own.name_ar, &own.name_en))),
    );
    Ok(names)
}

/// `variables` and the allowances in use in words, without `own`.
pub(crate) fn words_of(
    variables: &[Variable],
    allowances: Vec<PayItem>,
    own: &str,
    limits: Limits,
) -> FormulaWords {
    let text = |(ar, en): (&str, &str)| (ar.to_owned(), en.to_owned());
    let variables = variables
        .iter()
        .copied()
        .map(|variable| {
            let (name_ar, name_en) = text(variable.names());
            let texts = if variable == Variable::DaysType {
                TextValue::ALL.as_slice()
            } else {
                &[]
            };
            let (description_ar, description_en) = variable.description().map(text).unzip();
            FormulaVariable {
                key: variable,
                name_ar,
                name_en,
                description_ar,
                description_en,
                texts: texts
                    .iter()
                    .map(|value| {
                        let (name_ar, name_en) = text(value.names());
                        FormulaText {
                            value: *value,
                            name_ar,
                            name_en,
                        }
                    })
                    .collect(),
            }
        })
        .collect();
    let in_use = items_in_use(&allowances);
    let items = allowances
        .into_iter()
        .filter(|item| item.code != own && in_use.get(&item.code) == Some(&true))
        .map(|item| FormulaItem {
            name_en: item.name_en.unwrap_or_else(|| item.name_ar.clone()),
            name_ar: item.name_ar,
            code: item.code,
        })
        .collect();
    FormulaWords {
        variables,
        items,
        max_parts: limits.parts,
        max_depth: limits.depth,
    }
}

fn refuse_without_formula(item: &PayItem) -> Result<(), AppError> {
    if has_formula(item) {
        Ok(())
    } else if item.source == PayItemSource::Contract {
        Err(contract_item())
    } else {
        Err(conflict(
            "The amount of this item is entered each time; it has no formula.",
            "code",
            "NO_FORMULA",
        ))
    }
}

fn contract_item() -> AppError {
    conflict(
        "This allowance belongs to the contract and is changed there.",
        "code",
        "CONTRACT_ITEM",
    )
}

/// Needs `payroll.component.manage`. Every problem of a formula and the rule in words; nothing is saved. Errors as [`words`],
/// and 404 for an unknown pay group.
pub async fn check(
    module: &Payroll,
    caller: &Caller<'_>,
    kind: PayItemKind,
    code: &str,
    input: &FormulaCheckInput,
) -> Result<FormulaCheck, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, COMPONENT_MANAGE).await?;
    known_group(&mut tx, input.pay_group_id).await?;
    let item = pay_items::item(module, &mut tx, kind, code).await?;
    refuse_without_formula(&item)?;
    let allowances = allowances(module, &mut tx).await?;
    let mut stated = item_rules::stated(&mut tx).await?;
    tx.commit().await?;
    let mut problems: Vec<FormulaProblem> = Vec::new();
    match Formula::read(
        &input.parts,
        Limits::WHOLE,
        Some(&vocabulary(&allowances, code)),
    ) {
        Err(found) => problems.extend(found.iter().map(|p| in_words(p, Vec::new()))),
        Ok(_) => {
            stated.insert(
                (input.pay_group_id, code.to_owned()),
                Some(input.parts.clone()),
            );
            if let Some((_, circle)) = circle_in(&stated, input.pay_group_id) {
                problems.push(in_words(&Problem::whole(ProblemCode::Circle), circle));
            }
        }
    }
    // A list that is too long is not read out.
    let said = &input.parts[..input.parts.len().min(Limits::WHOLE.parts)];
    Ok(FormulaCheck {
        valid: problems.is_empty(),
        problems,
        sentence: sentence(said, code, &names_of(&allowances)),
    })
}

impl FormulaCheck {
    pub fn of(problems: &[Problem], sentence: Sentence) -> Self {
        FormulaCheck {
            valid: problems.is_empty(),
            problems: problems.iter().map(|p| in_words(p, Vec::new())).collect(),
            sentence,
        }
    }
}

fn in_words(problem: &Problem, items: Vec<String>) -> FormulaProblem {
    let (text_ar, text_en) = problem.code.texts();
    FormulaProblem {
        code: problem.code,
        at: problem.at,
        text_ar: text_ar.to_owned(),
        text_en: text_en.to_owned(),
        items,
    }
}

/// The first circle a change at `changed` can make: in the group itself, or after a change of the company in the company and
/// in every group that states something. With the scope it is in.
fn circle_in(
    stated: &StatedFormulas,
    changed: Option<Uuid>,
) -> Option<(Option<Uuid>, Vec<String>)> {
    let scopes: BTreeSet<Option<Uuid>> = match changed {
        Some(group) => BTreeSet::from([Some(group)]),
        None => stated
            .keys()
            .map(|(group, _)| *group)
            .chain([None])
            .collect(),
    };
    scopes.into_iter().find_map(|scope| {
        let formulas = in_force(stated, scope);
        let named = formulas
            .iter()
            .map(|(code, parts)| (code.as_str(), parts.as_slice()));
        order_of(&uses(named)).err().map(|circle| (scope, circle))
    })
}

// --- changing ------------------------------------------------------------------------------------

/// Needs `payroll.component.manage`. What the company (`pay_group_id` None) or one pay group states about the item from now on.
/// 404 unknown item or pay group.
/// 400: `enabled` REQUIRED (company; pay group where it has a switch and does not say true, false or null) or NOT_OFFERED (pay group); `payment_way`, `calculation` NOT_OFFERED;
/// `default_payment_way` NOT_ALLOWED; `formula` REQUIRED or NOT_ALLOWED; `formula` or `formula.<place of the part>` with a [`ProblemCode`], and for CIRCLE one `circle:<code>` for each
/// item, and `pay_group:<id>` when the circle is in a group the company's setting reaches.
/// 409: `code` CONTRACT_ITEM (not for housing) or NAME_JOINED; `expected_version` STALE_VERSION; `stopped` IN_OPEN_RUN, [`pay_items::IN_CONTRACTS`] (housing),
/// [`trip_switch::IN_OPEN_TRIPS`] (business trips), [`trip_switch::IN_OPEN_TICKETS`] (flight tickets), [`pay_items::SWITCH_LOCKED`] or [`IN_FORMULA`].
/// Audited.
pub async fn set(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    (kind, code): (PayItemKind, &str),
    pay_group_id: Option<Uuid>,
    input: &PayItemSettingInput,
) -> Result<PayItemSetting, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, COMPONENT_MANAGE).await?;
    known_group(&mut tx, pay_group_id).await?;
    hold_allowance_codes(&mut tx).await?;
    lock_open_runs(&mut tx).await?;
    pay_items::hold_housing(&mut tx, kind, code).await?;
    let item = pay_items::item(module, &mut tx, kind, code).await?;
    if item.source == PayItemSource::Contract && !has_formula(&item) {
        return Err(contract_item());
    }
    if item.joined_into.is_some() {
        return Err(crate::name_join::is_joined("code"));
    }
    let before = read(&mut tx, kind, code, pay_group_id).await?;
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
    let ways = offered(&item, pay_group_id, input)?;
    let allowances = allowances(module, &mut tx).await?;
    if let Some(parts) = &input.formula {
        let known = vocabulary(&allowances, code);
        Formula::read(parts, Limits::WHOLE, Some(&known)).map_err(|problems| {
            let detail = |problem: &Problem| as_detail("formula", problem);
            AppError::validation(problems.iter().map(detail).collect())
        })?;
    }
    let names = names_of(&allowances);
    let was = answer(&item, pay_group_id, &before, &names);

    // The company's switch is the item's own: its rules, its audit entry. It raises the version of the row below (trigger).
    let mut item = item;
    if let Some(Some(enabled)) = input.enabled
        && pay_group_id.is_none()
        && enabled == item.stopped_at.is_some()
    {
        let patch = PayItemPatch {
            expected_version: item.version,
            stopped: Some(!enabled),
            ..PayItemPatch::default()
        };
        item = pay_items::update_in(module, &mut tx, caller, meta, (kind, code), &patch).await?;
    }
    // The switch of a pay group stands in its own row; of the company only that housing is off, which was written above.
    let switch = match pay_group_id {
        Some(_) => input.enabled.flatten(),
        None if item.source == PayItemSource::Contract => item.stopped_at.map(|_| false),
        None => None,
    };
    let switched = pay_group_id.is_some() && own.enabled != switch;
    if switched && was.enabled && !switch.unwrap_or(item.stopped_at.is_none()) {
        pay_items::refuse_locked(was.switch_lock, "stopped")?;
        pay_items::refuse_in_open_run(&mut tx, &item, pay_group_id).await?;
        let reach = pay_group_id.map_or(Reach::Company, Reach::Group);
        trip_switch::refuse_in_open_trips(
            &mut tx,
            module.leavers.as_deref(),
            &item,
            reach,
            module.today(),
        )
        .await?;
    }
    let moved = own.calculation != input.calculation || own.formula != input.formula;
    if moved || switched || own.ways != ways {
        if moved {
            refuse_circle(&mut tx, code, pay_group_id, input).await?;
        }
        write(&mut tx, (kind, code), pay_group_id, input, ways, switch).await?;
        if moved {
            mark_runs(&mut tx, (kind, code), pay_group_id, false).await?;
        }
    }
    let after = read(&mut tx, kind, code, pay_group_id).await?;
    let now = answer(&item, pay_group_id, &after, &names);
    if now.version != was.version {
        record(&mut tx, caller, meta, &was, &now).await?;
    }
    tx.commit().await?;
    Ok(now)
}

/// `field`, or `field.<place of the part>`.
pub fn as_detail(field: &str, problem: &Problem) -> FieldError {
    let field = problem
        .at
        .map_or_else(|| field.to_owned(), |at| format!("{field}.{at}"));
    field_error(field, problem.code.code())
}

/// Checks what was sent; the payment ways it states.
fn offered(
    item: &PayItem,
    pay_group_id: Option<Uuid>,
    input: &PayItemSettingInput,
) -> Result<Option<ItemWays>, AppError> {
    match (pay_group_id, input.enabled) {
        (None, None | Some(None)) => return Err(invalid("enabled", "REQUIRED")),
        (Some(_), None) if has_switch(item, pay_group_id) => {
            return Err(invalid("enabled", "REQUIRED"));
        }
        (Some(_), Some(Some(_))) if !has_switch(item, pay_group_id) => {
            return Err(invalid("enabled", NOT_OFFERED));
        }
        _ => {}
    }
    if input
        .payment_way
        .is_some_and(|way| !offered_payment_ways(item.kind).contains(&way))
    {
        return Err(invalid("payment_way", NOT_OFFERED));
    }
    let ways = match (input.payment_way, input.default_payment_way) {
        (Some(way), default) => Some(ItemWays::of(way, default)?),
        (None, Some(_)) => return Err(invalid("default_payment_way", "NOT_ALLOWED")),
        (None, None) => None,
    };
    if input
        .calculation
        .is_some_and(|way| !offered_calculations(item).contains(&way))
    {
        return Err(invalid("calculation", NOT_OFFERED));
    }
    match (input.calculation, &input.formula) {
        (Some(PayItemCalculation::Formula), None) => Err(invalid("formula", "REQUIRED")),
        (Some(PayItemCalculation::Formula), Some(_)) | (_, None) => Ok(ways),
        (_, Some(_)) => Err(invalid("formula", "NOT_ALLOWED")),
    }
}

/// 400 CIRCLE. Also when a formula is taken away: the company's formula comes back then, and it may close one.
async fn refuse_circle(
    tx: &mut TenantTx,
    code: &str,
    pay_group_id: Option<Uuid>,
    input: &PayItemSettingInput,
) -> Result<(), AppError> {
    let mut stated = item_rules::stated(tx).await?;
    let place = (pay_group_id, code.to_owned());
    if input.calculation.is_some() {
        stated.insert(place, input.formula.clone());
    } else {
        stated.remove(&place);
    }
    let Some((scope, circle)) = circle_in(&stated, pay_group_id) else {
        return Ok(());
    };
    let mut details = vec![field_error("formula", ProblemCode::Circle.code())];
    details.extend(
        circle
            .iter()
            .map(|code| field_error(format!("circle:{code}"), ProblemCode::Circle.code())),
    );
    if let Some(group) = scope.filter(|scope| Some(*scope) != pay_group_id) {
        details.push(field_error(
            format!("pay_group:{group}"),
            ProblemCode::Circle.code(),
        ));
    }
    Err(AppError::validation(details))
}

async fn write(
    tx: &mut TenantTx,
    (kind, code): (PayItemKind, &str),
    pay_group_id: Option<Uuid>,
    input: &PayItemSettingInput,
    ways: Option<ItemWays>,
    switch: Option<bool>,
) -> Result<(), AppError> {
    let formula = input
        .formula
        .as_ref()
        .map(serde_json::to_value)
        .transpose()
        .map_err(|_| AppError::internal())?;
    sqlx::query(
        "INSERT INTO payroll_item_settings (tenant_id, pay_group_id, item_kind, item_code, payment_way, calculation, formula, \
         default_way, enabled) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) \
         ON CONFLICT ON CONSTRAINT payroll_item_settings_scope DO UPDATE SET \
             payment_way = EXCLUDED.payment_way, calculation = EXCLUDED.calculation, formula = EXCLUDED.formula, \
             default_way = EXCLUDED.default_way, enabled = EXCLUDED.enabled",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(pay_group_id)
    .bind(kind.as_db())
    .bind(code)
    .bind(ways.map(|ways| ways.way.as_db()))
    .bind(input.calculation.map(PayItemCalculation::as_db))
    .bind(formula)
    .bind(
        ways.filter(|ways| ways.way == PaymentWay::Both)
            .map(|ways| ways.default.as_db()),
    )
    .bind(switch)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("write the setting of a pay item"))?;
    Ok(())
}

/// Marks the calculated runs the change reaches: not a run that was ever locked, which keeps its formulas, and for a change
/// of the company not the runs of a group with a way of its own, unless the change is about more than that (`every_group`).
pub(crate) async fn mark_runs(
    tx: &mut TenantTx,
    (kind, code): (PayItemKind, &str),
    pay_group_id: Option<Uuid>,
    every_group: bool,
) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE payroll_runs r SET needs_recalculation = true \
         WHERE r.tenant_id = $1 AND r.status = 'CALCULATED' AND NOT r.needs_recalculation AND r.reopen_count = 0 \
           AND ($2::uuid IS NULL OR r.pay_group_id = $2) \
           AND ($2::uuid IS NOT NULL OR $5 OR NOT EXISTS ( \
               SELECT 1 FROM payroll_item_settings s WHERE s.tenant_id = r.tenant_id AND s.pay_group_id = r.pay_group_id \
                 AND s.item_kind = $4 AND s.item_code = $3 AND s.calculation IS NOT NULL))",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(pay_group_id)
    .bind(code)
    .bind(kind.as_db())
    .bind(every_group)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("mark runs for recalculation"))?;
    Ok(())
}

/// 409 [`IN_FORMULA`] while a formula of another item, or what a day or an hour taken off is priced from, names this allowance. `field`: what the caller tried.
pub(crate) async fn refuse_in_formula(
    tx: &mut TenantTx,
    item: &PayItem,
    field: &str,
) -> Result<(), AppError> {
    if item.kind != PayItemKind::Allowance {
        return Ok(());
    }
    let of_allowances = item_rules::stated(tx).await?;
    let users: Vec<FieldError> = of_allowances
        .into_iter()
        .chain(item_rules::stated_bases(tx).await?)
        .filter(|((_, code), formula)| {
            let names_it = |part: &Part| matches!(part, Part::Item { code } if *code == item.code);
            *code != item.code && formula.iter().flatten().any(names_it)
        })
        .map(|((group, code), _)| {
            let scope = group.map_or_else(|| "COMPANY".to_owned(), |id| id.to_string());
            field_error(format!("formula_of:{code}"), &scope)
        })
        .collect();
    if users.is_empty() {
        return Ok(());
    }
    let mut error = conflict(
        "The formula of another item uses this one. Take it out of that formula first.",
        field,
        IN_FORMULA,
    );
    error.details.extend(users);
    Err(error)
}

/// The id of the row of one scope.
pub(crate) async fn row_id(
    tx: &mut TenantTx,
    kind: PayItemKind,
    code: &str,
    pay_group_id: Option<Uuid>,
) -> Result<Uuid, AppError> {
    sqlx::query_scalar(
        "SELECT id FROM payroll_item_settings \
         WHERE tenant_id = $1 AND item_kind = $2 AND item_code = $3 AND pay_group_id IS NOT DISTINCT FROM $4",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(kind.as_db())
    .bind(code)
    .bind(pay_group_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("find the setting of a pay item"))
}

async fn record(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    before: &PayItemSetting,
    after: &PayItemSetting,
) -> Result<(), AppError> {
    let id = row_id(tx, after.kind, &after.code, after.pay_group_id).await?;
    // The rule as people read it, beside the parts: the names of the items may change later.
    let shown = |setting: &PayItemSetting| {
        json!({
            "enabled": setting.enabled, "payment_way": setting.payment_way,
            "default_payment_way": setting.default_payment_way, "calculation": setting.calculation,
            "calculation_inherited": setting.calculation_inherited, "formula": setting.formula,
        })
    };
    // The audit keeps what differs: on one side only, the item and the scope are always there.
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
