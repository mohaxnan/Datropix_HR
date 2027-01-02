//! The deductions that attendance and leave work out, as the company and each pay group set them (T-0280 S3d, migration 0135,
//! ADR-0018 amendment 1, rows 4, 7 and 10): what a day or an hour of each is priced from, and whether it is taken at all
//! ([`crate::item_switches`]).
//!
//! The company writes the BASE only; the frame around it belongs to the program, is stored with it and shown
//! ([`crate::item_base`]). The pay group wins over the company; where neither states anything the base is the full wage (of a
//! penalty the basic salary).
//!
//! **The whole formula of overtime** can be written where the company's setting
//! [`tenancy::settings::OVERTIME_WHOLE_FORMULA`] is on: the frame too, with every function the engine has. The setting opens the
//! writing and nothing else. Switched off, a formula that stands goes on being paid and is shown; it can be replaced by a base or
//! taken back, not by another whole one.
//!
//! A base is made of the full wage, the basic salary and allowances in use: at most 60 parts and 10 brackets inside each other. What only says how many days or hours are taken off is not offered in it.
//!
//! **The law holds over it**: no line takes more than the same days at the full wage ([`crate::item_base::at_its_base`]).
//!
//! **A penalty** is fixed when it is recorded and told to the employee: its base (built in: the basic salary) is read then, and a
//! change reaches no penalty that is recorded. **Overtime** has a floor in place of the limit ([`crate::calc`]).
//!
//! **The payment way** ([`crate::entry_ways`]): overtime is paid in the run or by hand outside it (T-0280 S3o). The others are always
//! in the run.
//!
//! Stored in `payroll_item_settings` as a DEDUCTION (overtime: an ADDITION) with the code of its payslip line. A
//! change marks the calculated runs it reaches; a run that was sent, or was ever locked, keeps what it was calculated with.
//!
//! **The description** is the company's word for everybody; a pay group states none. It marks no run.
//!
//! Rights as the pay items: read `payroll.run.read`, change and check `payroll.component.manage`. Changes are audited with the
//! rule in words.

use access::Caller;
use audit::{Actor, AuditEvent, RequestMeta};
use db::TenantTx;
use kernel::{AppError, Money};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tenancy::settings::{SheetAttendanceSource, SheetPolicy, sheet_policy};
use uuid::Uuid;

use crate::calc::{EARLY_LEAVE, SHORT_HOURS};
use crate::company_names::lock_open_runs;
use crate::components::{MAX_AMOUNT, hold_allowance_codes};
use crate::entry_names::label;
use crate::entry_ways::{EntryPaymentWay, ItemWays};
use crate::formula::{Exact, Formula, Limits, Part, Problem, Sentence, Variable, Vocabulary};
use crate::item_base::{
    self, ABSENCE, BASE_ITEMS, FixedPrice, FixedUnit, MISSING_PUNCH, OF_A_BASE, OVERTIME, PENALTY,
    RunFormula, fixed_units, kind_of,
};
use crate::item_example::{AttendanceItemExample, AttendanceItemSample};
use crate::item_settings::{
    self, FormulaCheck, FormulaProblem, FormulaWords, ITEM_SETTING_UPDATED, ItemFormula,
    NOT_OFFERED, Names, PaymentWay, Stated, allowances, known_group, mark_runs, names_of,
    offered_payment_ways, present,
};
use crate::item_switches::{rule_in, setting_key, taking};
use crate::pay_items::{MAX_DESCRIPTION, PayItem, PayItemCalculation, PayItemKind, text_of};
use crate::{COMPONENT_MANAGE, Payroll, RUN_READ, conflict, invalid, query_failed};

/// What the whole formula of overtime may name beside the allowances: what its frame names.
const OF_OVERTIME: [Variable; 6] = [
    Variable::FullPackage,
    Variable::BasicSalary,
    Variable::DaysInMonth,
    Variable::HoursInDay,
    Variable::Rate,
    Variable::Hours,
];

/// An amount for each day or each time, whatever the wage is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct FixedDeduction {
    pub amount: Money,
    pub per: FixedUnit,
    /// To stand behind the amount, e.g. "per day".
    pub per_ar: String,
    pub per_en: String,
}

/// What a fixed amount of an item can be for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct FixedUnitChoice {
    pub per: FixedUnit,
    pub name_ar: String,
    pub name_en: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct FixedDeductionInput {
    /// 1 to 100 000 000 000 halalas (else OUT_OF_RANGE).
    pub amount: Money,
    /// One of `offered_fixed_units`, else NOT_OFFERED.
    pub per: FixedUnit,
}

impl FixedDeductionInput {
    /// 400 `fixed.per` NOT_OFFERED, also for an item that has no fixed amount; `fixed.amount` OUT_OF_RANGE.
    fn price(self, code: &str) -> Result<FixedPrice, AppError> {
        if !fixed_units(code).contains(&self.per) {
            return Err(invalid("fixed.per", NOT_OFFERED));
        }
        if !(1..=MAX_AMOUNT).contains(&self.amount.halalas()) {
            return Err(invalid("fixed.amount", "OUT_OF_RANGE"));
        }
        Ok(FixedPrice {
            amount: Exact::from_halalas(self.amount.halalas()),
            per: self.per,
        })
    }
}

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
    /// What the company says about it; of a pay group the company's too. Null: nothing. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub description: Option<String>,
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
    /// `enabled: true` can be sent here as well: wherever `may_switch` is true.
    pub may_switch_on: bool,
    /// False: nothing is taken whatever `enabled` says, because of where attendance is taken from here (the pay group's choice,
    /// else the company's). From live attendance only absence and lateness are ever deducted; with no attendance neither. Of the
    /// company it says so for the company's own choice: a pay group can have another.
    pub has_effect: bool,
    /// Only for LATE, EARLY_LEAVE, SHORT_HOURS and MISSING_PUNCH: the key of the company setting that is the company's switch, changed like every
    /// setting. A month whose attendance sheet is confirmed keeps the value of that time, and so it keeps what the pay group stated
    /// then: a change of either reaches that month only when its sheet is opened and confirmed again.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub setting_key: Option<String>,
    /// What a day or an hour is priced from, as the company writes it. In force here, maybe the company's or the built-in one:
    /// the full wage, of a penalty the basic salary. Empty with `whole_formula` and with `fixed`.
    pub base: Vec<Part>,
    /// Not stated here: a pay group follows the company, the company the built-in base.
    pub base_inherited: bool,
    /// The whole formula, the base in its frame. Nobody is charged more than the same days or minutes at the full wage, and no
    /// hour of overtime pays less than the hour of the full wage and half the hour of the basic salary.
    pub formula: ItemFormula,
    /// The company wrote all of `formula` itself and not only a base. Only for OVERTIME. It is in force also while
    /// `may_write_formula` is false: switching the setting off changes nobody's pay. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub whole_formula: bool,
    /// An amount per day or per occurrence in place of a base, in force here, maybe the company's. Something happens once a day at the
    /// most. It is held to the same limit as a base: never more than the same days or minutes at the full wage. Null: there is a base
    /// or a whole formula. Always sent, as the next one.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub fixed: Option<FixedDeduction>,
    /// What a fixed amount can be for; the first one is where to start. Empty: this item has no fixed amount.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub offered_fixed_units: Vec<FixedUnitChoice>,
    /// Another `formula` can be sent: OVERTIME, while the setting `payroll.overtime_whole_formula` is on. False with
    /// `whole_formula` true: show the formula; a `base` with `formula` null can replace it, and null for both takes it
    /// back. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub may_write_formula: bool,
    /// How overtime reaches the employee; of the others always IN_RUN. What is paid by hand is in no net pay and no bank file.
    /// Always sent, as the next three.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub payment_way: PaymentWay,
    /// Of `default_payment_way` too. Not stated here: a pay group follows the company, the company IN_RUN.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub payment_way_inherited: bool,
    /// The way of the overtime of the attendance sheets, and of an entry when none is chosen.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub default_payment_way: EntryPaymentWay,
    /// The ways that can be sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub offered_payment_ways: Vec<PaymentWay>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AttendanceItemList {
    /// Always all of them, in the order to show them.
    pub items: Vec<AttendanceItem>,
    /// What a base may be made of: the same for every item.
    pub base_words: FormulaWords,
    /// What the whole formula of overtime may be made of, beside numbers, operators and functions. Null while the setting
    /// `payroll.overtime_whole_formula` is off. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub formula_words: Option<FormulaWords>,
}

/// What the company or the pay group states about the item from now on. It replaces what was stated; only `payment_way` and `description` stay as they
/// are when they are left out.
#[derive(Debug, Clone, Default, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct AttendanceItemInput {
    /// The `version` that was read.
    pub expected_version: i32,
    /// Null or left out: not stated here. NOT_OFFERED where `may_switch` is false.
    #[serde(default)]
    pub enabled: Option<bool>,
    /// At most 60 parts. Null or left out: not stated here, so the base of the company, or the built-in one, is in force.
    #[serde(default)]
    pub base: Option<Vec<Part>>,
    /// The whole formula in place of a base: at most 400 parts. NOT_OFFERED where `may_write_formula` is false, but the one that
    /// stands here can be sent again. NOT_ALLOWED together with `base`. A formula that is the frame around a base is saved as that
    /// base.
    /// While a whole formula stands here this field is always said (left out: REQUIRED), so none is removed unsaid. Null takes it
    /// back.
    #[cfg_attr(feature = "openapi", schema(value_type = Option<Vec<Part>>))]
    #[serde(default, deserialize_with = "present")]
    pub formula: Option<Option<Vec<Part>>>,
    /// A fixed amount in place of a base. NOT_ALLOWED together with `base` or `formula`. While one stands here this field is always said
    /// (left out: REQUIRED), so none is removed unsaid. Null takes it back.
    #[cfg_attr(feature = "openapi", schema(value_type = Option<FixedDeductionInput>))]
    #[serde(default, deserialize_with = "present")]
    pub fixed: Option<Option<FixedDeductionInput>>,
    /// Left out: as it is now. Null: not stated here any more. Another one than `offered_payment_ways` says is NOT_OFFERED. A change
    /// reaches a calculated run with its next calculation, never a run that was sent or locked, and no entry that exists.
    #[cfg_attr(feature = "openapi", schema(value_type = Option<PaymentWay>))]
    #[serde(default, deserialize_with = "present")]
    pub payment_way: Option<Option<PaymentWay>>,
    /// Goes with `payment_way` and is one of its ways (else NOT_ALLOWED). Left out with BOTH: in the run.
    #[serde(default)]
    pub default_payment_way: Option<EntryPaymentWay>,
    /// The company's words about the item, up to 500 characters; an empty text removes them. Null or left out: they stay as they
    /// are. NOT_OFFERED for a pay group.
    #[serde(default)]
    pub description: Option<String>,
}

/// A base, a whole formula or a fixed amount, to look at without saving it: one of the three.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct AttendanceItemCheckInput {
    /// REQUIRED without `formula` and `fixed`.
    #[serde(default)]
    pub base: Option<Vec<Part>>,
    /// NOT_OFFERED where `may_write_formula` is false, NOT_ALLOWED together with `base`.
    #[serde(default)]
    pub formula: Option<Vec<Part>>,
    /// As in the change of the setting. In the example all the hours of `sample` are on one day, so one occurrence.
    #[serde(default)]
    pub fixed: Option<FixedDeductionInput>,
    /// An employee to work the line out for. Left out: no example.
    #[serde(default)]
    pub sample: Option<AttendanceItemSample>,
}

/// What [`check`] says.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AttendanceItemCheck {
    /// It can be saved: `problems` is empty.
    pub valid: bool,
    /// In the order of the parts.
    pub problems: Vec<FormulaProblem>,
    /// What stands there, in words; also for a formula that is not valid.
    pub sentence: Sentence,
    /// The line for the sample, worked out as a run does. Null: no sample was sent, the base is not valid, or it cannot be worked out for
    /// these amounts. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub example: Option<AttendanceItemExample>,
}

/// What somebody writes, with the name of its field.
#[derive(Clone, Copy)]
enum Written<'a> {
    Base(&'a [Part]),
    Formula(&'a [Part]),
    Fixed(FixedPrice),
}

impl<'a> Written<'a> {
    /// None: none of them. `base` and `formula`: `formula` NOT_ALLOWED; `fixed` with another: `fixed` NOT_ALLOWED.
    fn of(
        base: Option<&'a Vec<Part>>,
        formula: Option<&'a Vec<Part>>,
        fixed: Option<FixedPrice>,
    ) -> Result<Option<Self>, AppError> {
        if let Some(fixed) = fixed {
            return match (base, formula) {
                (None, None) => Ok(Some(Written::Fixed(fixed))),
                _ => Err(invalid("fixed", "NOT_ALLOWED")),
            };
        }
        match (base, formula) {
            (Some(_), Some(_)) => Err(invalid("formula", "NOT_ALLOWED")),
            (Some(base), None) => Ok(Some(Written::Base(base))),
            (None, Some(formula)) => Ok(Some(Written::Formula(formula))),
            (None, None) => Ok(None),
        }
    }

    const fn field(self) -> &'static str {
        match self {
            Written::Base(_) => "base",
            Written::Formula(_) => "formula",
            Written::Fixed(_) => "fixed",
        }
    }

    const fn limits(self) -> Limits {
        match self {
            Written::Base(_) => Limits::BASE,
            Written::Formula(_) | Written::Fixed(_) => Limits::WHOLE,
        }
    }

    fn problems(self, allowances: &[PayItem]) -> Vec<Problem> {
        let (parts, variables) = match self {
            Written::Base(base) => (base, OF_A_BASE.to_vec()),
            Written::Formula(formula) => (formula, OF_OVERTIME.to_vec()),
            // An amount and a unit that are offered: nothing is left to be wrong.
            Written::Fixed(_) => return Vec::new(),
        };
        Formula::read(
            parts,
            self.limits(),
            Some(&vocabulary(allowances, variables)),
        )
        .err()
        .unwrap_or_default()
    }

    /// As it is stored. None for an item without a base.
    fn whole(self, code: &str) -> Option<Vec<Part>> {
        match self {
            Written::Base(base) => item_base::whole(code, base),
            Written::Formula(formula) => Some(formula.to_vec()),
            Written::Fixed(fixed) => Some(fixed.parts()),
        }
    }

    /// Its start, as long as it may be: a list that is too long is not read out.
    fn shortened(self) -> Self {
        let cut = |parts: &'a [Part]| &parts[..parts.len().min(self.limits().parts)];
        match self {
            Written::Base(base) => Written::Base(cut(base)),
            Written::Formula(formula) => Written::Formula(cut(formula)),
            Written::Fixed(fixed) => Written::Fixed(fixed),
        }
    }
}

fn vocabulary(allowances: &[PayItem], variables: Vec<Variable>) -> Vocabulary {
    Vocabulary {
        variables,
        items: item_settings::items_in_use(allowances),
        own: String::new(),
    }
}

/// Another whole formula of `code` can be written now.
async fn may_write_formula(tx: &mut TenantTx, code: &str) -> Result<bool, AppError> {
    Ok(code == OVERTIME && tenancy::settings::overtime_whole_formula(tx).await?)
}

/// What is stated here: a base, a whole formula or a fixed amount.
fn stands(code: &str, own: &Stated) -> Option<RunFormula> {
    item_base::written(code, own.formula.as_deref()?)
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

/// Something of `code` can be taken from this source.
fn has_effect(code: &str, source: SheetAttendanceSource) -> bool {
    match source {
        SheetAttendanceSource::ConfirmedSheet => true,
        SheetAttendanceSource::Live => !matches!(code, EARLY_LEAVE | SHORT_HOURS | MISSING_PUNCH),
        SheetAttendanceSource::None => code != ABSENCE && setting_key(code).is_none(),
    }
}

/// Where attendance is taken from here now: the pay group's choice, else the company's.
async fn source_here(
    tx: &mut TenantTx,
    pay_group_id: Option<Uuid>,
    policy: &SheetPolicy,
) -> Result<SheetAttendanceSource, AppError> {
    let Some(group) = pay_group_id else {
        return Ok(policy.attendance_source);
    };
    let chosen: Option<String> = sqlx::query_scalar(
        "SELECT attendance_source FROM payroll_pay_groups WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(group)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("read the attendance source of a pay group"))?;
    let chosen = crate::pay_group_settings::source_from(chosen.as_deref())
        .map_err(query_failed("decode the attendance source of a pay group"))?;
    Ok(chosen.unwrap_or(policy.attendance_source))
}

/// What an answer needs beside the rows: the names of the items, the policy, where attendance is taken from, and whether another
/// whole formula can be written.
type Around<'a> = (&'a Names, SheetPolicy, SheetAttendanceSource, bool);

fn choice(per: FixedUnit) -> FixedUnitChoice {
    let (ar, en) = per.names();
    FixedUnitChoice {
        per,
        name_ar: ar.to_owned(),
        name_en: en.to_owned(),
    }
}

fn shown_price(price: &FixedPrice) -> Result<FixedDeduction, AppError> {
    let (ar, en) = price.per.names();
    let amount = price.amount.to_halalas().ok_or_else(AppError::internal)?;
    Ok(FixedDeduction {
        amount: Money::from_halalas(amount),
        per: price.per,
        per_ar: ar.to_owned(),
        per_en: en.to_owned(),
    })
}

fn answer(
    code: &str,
    pay_group_id: Option<Uuid>,
    (company, group): &(Stated, Stated),
    (names, mut policy, source, may_write_formula): Around<'_>,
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
    let written = item_base::written(code, &parts).ok_or_else(|| {
        tracing::error!(item = %code, "the stored base of an attendance item does not read");
        AppError::internal()
    })?;
    let (base, whole_formula, fixed) = match &written {
        RunFormula::Base(base) => (base.parts().to_vec(), false, None),
        RunFormula::Whole(_) => (Vec::new(), true, None),
        RunFormula::Fixed(fixed) => (Vec::new(), false, Some(shown_price(fixed)?)),
    };
    let of_company = match rule_in(&mut policy, code) {
        Some(rule) => *rule == taking(code),
        None => company.enabled.unwrap_or(true),
    };
    let paid = own.ways.or(company.ways).unwrap_or(ItemWays::BUILT_IN);
    let (name_ar, name_en) = label(code).ok_or_else(AppError::internal)?;
    Ok(AttendanceItem {
        code: code.to_owned(),
        kind: kind_of(code),
        name_ar: name_ar.to_owned(),
        name_en: name_en.to_owned(),
        description: company.description.clone(),
        pay_group_id,
        version: own.version,
        enabled: own.enabled.unwrap_or(of_company),
        enabled_inherited: own.enabled.is_none(),
        may_switch: may_switch(code, pay_group_id),
        may_switch_on: may_switch(code, pay_group_id),
        has_effect: has_effect(code, source),
        setting_key: setting_key(code).map(str::to_owned),
        base,
        base_inherited: own.formula.is_none(),
        formula: ItemFormula {
            sentence: crate::formula::sentence(&parts, code, names),
            parts,
        },
        whole_formula,
        fixed,
        offered_fixed_units: fixed_units(code).iter().map(|per| choice(*per)).collect(),
        may_write_formula,
        payment_way: paid.way,
        payment_way_inherited: own.ways.is_none(),
        default_payment_way: paid.default,
        offered_payment_ways: offered_payment_ways(kind_of(code)).to_vec(),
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
    let source = source_here(&mut tx, pay_group_id, &policy).await?;
    let mut items = Vec::with_capacity(BASE_ITEMS.len());
    for code in BASE_ITEMS {
        let writes = may_write_formula(&mut tx, code).await?;
        let stated = item_settings::read(&mut tx, kind_of(code), code, pay_group_id).await?;
        items.push(answer(
            code,
            pay_group_id,
            &stated,
            (&names, policy, source, writes),
        )?);
    }
    let formula_words = may_write_formula(&mut tx, OVERTIME)
        .await?
        .then(|| item_settings::words_of(&OF_OVERTIME, allowances.clone(), "", Limits::WHOLE));
    tx.commit().await?;
    Ok(AttendanceItemList {
        items,
        formula_words,
        base_words: item_settings::words_of(&OF_A_BASE, allowances, "", Limits::BASE),
    })
}

/// Needs `payroll.component.manage`. Every problem of a base or of a whole formula, the whole formula in words, and an example for
/// the amounts of `sample` ([`crate::item_example`]); nothing is saved and nobody's pay is read. 404 unknown item. 400 `base`
/// REQUIRED; `formula` NOT_ALLOWED or NOT_OFFERED; `fixed` as in [`set`]; `sample.…` OUT_OF_RANGE, TOO_MANY, REPEATED or INVALID_VALUE (an allowance that
/// is not in use, HOUSING too while it is switched off).
pub async fn check(
    module: &Payroll,
    caller: &Caller<'_>,
    code: &str,
    input: &AttendanceItemCheckInput,
) -> Result<AttendanceItemCheck, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, COMPONENT_MANAGE).await?;
    let code = known(code)?;
    let fixed = input.fixed.map(|fixed| fixed.price(code)).transpose()?;
    let written = Written::of(input.base.as_ref(), input.formula.as_ref(), fixed)?
        .ok_or_else(|| invalid("base", "REQUIRED"))?;
    if matches!(written, Written::Formula(_)) && !may_write_formula(&mut tx, code).await? {
        return Err(invalid("formula", NOT_OFFERED));
    }
    let allowances = allowances(module, &mut tx).await?;
    if let Some(sample) = &input.sample {
        let wrong = sample.problems(code, &item_settings::items_in_use(&allowances));
        if !wrong.is_empty() {
            return Err(AppError::validation(wrong));
        }
    }
    let rules = crate::calculation_settings::day_rules(&mut tx, None).await?;
    tx.commit().await?;
    let problems = written.problems(&allowances);
    let parts = written
        .shortened()
        .whole(code)
        .ok_or_else(AppError::internal)?;
    let names = names_of(&allowances);
    let FormulaCheck {
        valid,
        problems,
        sentence,
    } = FormulaCheck::of(&problems, crate::formula::sentence(&parts, code, &names));
    let example = match &input.sample {
        Some(sample) if valid => sample.example(code, parts, rules, names)?,
        _ => None,
    };
    Ok(AttendanceItemCheck {
        valid,
        problems,
        sentence,
        example,
    })
}

/// Needs `payroll.component.manage`. What the company (`pay_group_id` None) or one pay group states about the item from now on.
/// 404 unknown item or pay group. 400 `enabled`, `payment_way` NOT_OFFERED; `default_payment_way` NOT_ALLOWED; `description` TOO_LONG,
/// INVALID_VALUE or NOT_OFFERED; `formula` NOT_OFFERED, NOT_ALLOWED or REQUIRED; `fixed` NOT_ALLOWED or REQUIRED, `fixed.per` NOT_OFFERED,
/// `fixed.amount` OUT_OF_RANGE;
/// `base`, `formula` or either with `.<place of the part>` and a [`crate::formula::ProblemCode`]. 409 `expected_version`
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
    if input.enabled.is_some() && !may_switch(code, pay_group_id) {
        return Err(invalid("enabled", NOT_OFFERED));
    }
    let ways = match (input.payment_way, input.default_payment_way) {
        (Some(Some(way)), _) if !offered_payment_ways(kind_of(code)).contains(&way) => {
            return Err(invalid("payment_way", NOT_OFFERED));
        }
        (Some(Some(way)), default) => Some(ItemWays::of(way, default)?),
        (_, Some(_)) => return Err(invalid("default_payment_way", "NOT_ALLOWED")),
        (Some(None), None) => None,
        // A client that does not know of it changes nothing of it.
        (None, None) => own.ways,
    };
    let writes = may_write_formula(&mut tx, code).await?;
    let formula = input.formula.as_ref().and_then(Option::as_ref);
    let fixed = input.fixed.flatten().map(|fixed| fixed.price(code));
    let written = Written::of(input.base.as_ref(), formula, fixed.transpose()?)?;
    // A client that does not know of whole formulas or fixed amounts would remove the one that stands without a word.
    match stands(code, own) {
        Some(RunFormula::Whole(_)) if input.formula.is_none() => {
            return Err(invalid("formula", "REQUIRED"));
        }
        Some(RunFormula::Fixed(_)) if input.fixed.is_none() => {
            return Err(invalid("fixed", "REQUIRED"));
        }
        _ => {}
    }
    // The one that stands may be sent again with a change of something else.
    if let Some(Written::Formula(formula)) = written
        && !writes
        && own.formula.as_deref() != Some(formula)
    {
        return Err(invalid("formula", NOT_OFFERED));
    }
    let description = match input.description.as_deref() {
        Some(_) if pay_group_id.is_some() => return Err(invalid("description", NOT_OFFERED)),
        Some(text) => text_of(Some(text), "description", MAX_DESCRIPTION)?,
        None => own.description.clone(),
    };
    let allowances = allowances(module, &mut tx).await?;
    if let Some(written) = written {
        let problems = written.problems(&allowances);
        if !problems.is_empty() {
            let detail = |problem: &Problem| item_settings::as_detail(written.field(), problem);
            return Err(AppError::validation(problems.iter().map(detail).collect()));
        }
    }
    let formula = written.and_then(|written| written.whole(code));
    let names = names_of(&allowances);
    let policy = sheet_policy(&mut tx).await?;
    let source = source_here(&mut tx, pay_group_id, &policy).await?;
    let shown = (&names, policy, source, writes);
    let was = answer(code, pay_group_id, &before, shown)?;
    let switched = own.enabled != input.enabled;
    let paid_otherwise = own.ways != ways;
    let repriced = own.formula != formula;
    if !repriced && !switched && !paid_otherwise && own.description == description {
        tx.commit().await?;
        return Ok(was);
    }
    write(
        &mut tx,
        code,
        pay_group_id,
        (input.enabled, formula.as_deref(), ways),
        description.as_deref(),
    )
    .await?;
    let item = (kind_of(code), code);
    if code != PENALTY && (repriced || switched || paid_otherwise) {
        // A group with a formula of its own may still take the way of the company.
        let every_group = switched || paid_otherwise;
        mark_runs(&mut tx, item, pay_group_id, every_group).await?;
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
    (enabled, formula, ways): (Option<bool>, Option<&[Part]>, Option<ItemWays>),
    description: Option<&str>,
) -> Result<(), AppError> {
    let parts = formula
        .map(serde_json::to_value)
        .transpose()
        .map_err(|_| AppError::internal())?;
    sqlx::query(
        "INSERT INTO payroll_item_settings (tenant_id, pay_group_id, item_kind, item_code, calculation, formula, enabled, \
         payment_way, default_way, description) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) \
         ON CONFLICT ON CONSTRAINT payroll_item_settings_scope DO UPDATE SET \
             calculation = EXCLUDED.calculation, formula = EXCLUDED.formula, enabled = EXCLUDED.enabled, \
             payment_way = EXCLUDED.payment_way, default_way = EXCLUDED.default_way, \
             description = EXCLUDED.description",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(pay_group_id)
    .bind(kind_of(code).as_db())
    .bind(code)
    .bind(formula.map(|_| PayItemCalculation::Formula.as_db()))
    .bind(parts)
    .bind(enabled)
    .bind(ways.map(|ways| ways.way.as_db()))
    .bind(
        ways.filter(|ways| ways.way == PaymentWay::Both)
            .map(|ways| ways.default.as_db()),
    )
    .bind(description)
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
            "base_inherited": item.base_inherited, "whole_formula": item.whole_formula, "fixed": item.fixed, "payment_way": item.payment_way,
            "payment_way_inherited": item.payment_way_inherited, "default_payment_way": item.default_payment_way,
            "description": item.description,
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
