//! The formulas a pay group states for its settlements (T-0290 S-B, migration 0166): read, save a version, and look at one without
//! saving it. What a formula may be made of and what the law asks for is in [`crate::formula_rules`].
//!
//! - **Versions.** One starts on a day and never changes. In force on a day is the version with the latest day on or before it; of
//!   several that start on one day the newest. A version without a formula gives the group back to the rules of the company.
//! - **No version:** the rules of the company pay, as before.
//! - **Refused when saved:** a formula that cannot be read, that cannot be worked out, or that gives less than the Labour Law in one
//!   of the fixed cases. One that gives less than the company's own rules is saved and marked: nobody is paid less than they say.
//! - **A settlement** reads the versions of his pay group on his last working day ([`stated_on`]), at every calculation, and keeps what
//!   it used ([`formula_rules::SettlementFormulaUse`]): one that was sent never changes by a later version.
//!
//! Read with `eos.settlement.read`, save with `eos.rule.manage`. Nothing here reads an employee.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, EmployeeRef, ErrorCode, Money, Timestamp};
use payroll::formula::{
    Formula, ItemName, Limits, LineProblem, Part, Problem, Sentence, Variable, sentence,
};
use payroll::item_settings::{
    FormulaAllowances, FormulaCheck, FormulaItem, FormulaProblem, FormulaWords, ItemFormula,
    as_detail, formula_names,
};
use payroll::pay_groups::PayGroup;
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};
use sqlx::Row;
use uuid::Uuid;

use crate::formula_rules::{
    self, Case, SettlementFormulaKind, SettlementFormulaSample, StatedFormula, TooLow, amount,
    by_rules, compare, rules_as_formula,
};
use crate::rule_versions::{InForce, rules_on};
use crate::rules::EosRules;
use crate::{
    Eos, RULE_MANAGE, SETTLEMENT_READ, conflict, ensure_setup, field_error, invalid, query_failed,
};

pub const FORMULA_CREATED: Action = Action::new("eos.settlement_formula.create");

/// The most halalas a typed example may have as a wage: that of an allowance.
const MAX_WAGE: i64 = payroll::components::MAX_AMOUNT;
/// 60 years of service, or left of a contract.
const MAX_DAYS: i32 = 21_960;
const MAX_LEAVE_X100: i32 = 200_000;

/// What one formula may be made of, and what pays when a group states none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SettlementFormulaBase {
    pub formula: SettlementFormulaKind,
    /// The article of the Labour Law that sets its least amount: 84, 85, 111 or 77.
    pub article: String,
    /// `items`: the allowances in use (ML-1206). One counts with its amount of a month on the last working day, as it stands in the wage of the
    /// settlement (`wage_parts`): of one with a formula what that gives for a full month; 0 for somebody who does not have it. The
    /// monthly wage already holds every allowance of the company's list. HOUSING and OTHER of the contract are in it too, except in AWARD_WAGE and
    /// LEAVE_WAGE under rules of the company that leave them out (`in_award` and `in_leave` of `wage_parts` say it): named here they still count.
    /// A formula that names an allowance which is switched off later stays as it is, and the allowance counts for whoever
    /// still has it; a new version cannot name it (ITEM_OFF). The first variable is the monthly wage of this formula, and it is the only
    /// one it has: AWARD_WAGE, LEAVE_WAGE, or FULL_PACKAGE for ART_77. Show its description, which says what it counts.
    pub words: FormulaWords,
    /// The company's rules in force today written as a formula: what an editor starts from. Saved as it is, it pays what
    /// the rules pay.
    pub rules_formula: ItemFormula,
    /// The numbers of an example to start with.
    pub sample: SettlementFormulaSample,
}

/// One version of a formula of a pay group.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SettlementFormulaVersion {
    pub id: Uuid,
    pub formula: SettlementFormulaKind,
    pub effective_from: CivilDate,
    /// Null: from that day on the rules of the company pay again.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub stated: Option<ItemFormula>,
    /// The one of its group and formula in force today.
    pub in_force: bool,
    /// A newer version starts on the same day, so this one never counts.
    pub replaced: bool,
    /// The one of its group and formula that was saved last. Its `id` is sent as `expected_last_id` with the next one.
    pub last: bool,
    pub created_at: Timestamp,
    /// Null: saved by a user without an employee record.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub created_by: Option<EmployeeRef>,
}

/// The formulas of one pay group.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct GroupSettlementFormulas {
    pub pay_group_id: Uuid,
    pub legal_entity_id: Uuid,
    pub name_ar: String,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub name_en: Option<String>,
    pub is_default: bool,
    /// The pay group is on.
    pub active: bool,
    /// By formula and day, oldest first; of one day in the order they were saved. Empty: the rules of the company pay.
    pub versions: Vec<SettlementFormulaVersion>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SettlementFormulas {
    /// The four formulas: AWARD, RESIGNATION_AWARD, LEAVE_BALANCE, ART_77.
    pub formulas: Vec<SettlementFormulaBase>,
    /// Every pay group, by legal entity, the default one first; also those turned off.
    pub groups: Vec<GroupSettlementFormulas>,
    /// The names of the allowances that a version in `groups` names and that are switched off, so not in `words.items`: to show a saved
    /// formula, not to offer them. Not sent when there are none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub items_off: Vec<FormulaItem>,
    /// Settlements are calculated with them. Always true since they are.
    pub in_effect: bool,
    /// The caller may save a version.
    pub may_change: bool,
}

/// A new version of one formula of a pay group.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct SettlementFormulaInput {
    pub formula: SettlementFormulaKind,
    /// It counts for a last working day from this one on. Another version may start on the same day: the newest counts.
    pub effective_from: CivilDate,
    /// The whole formula, or null for the rules of the company again. `parts.<n>` with the code of the problem, as for a pay
    /// item. `parts` BELOW_LEGAL_MINIMUM: less than the Labour Law in one of the fixed cases; `parts` CANNOT_BE_WORKED_OUT
    /// in one of them. The message says the article and the case, and previewSettlementFormula has it in numbers. `parts`
    /// NOTHING_TO_END: null, and the group states no formula on that day.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    #[serde(deserialize_with = "stated")]
    pub parts: Option<Vec<Part>>,
    /// The `id` of the version of this group and formula with `last`, null when there is none: 409 STALE_VERSION when somebody
    /// saved meanwhile.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    #[serde(deserialize_with = "stated")]
    pub expected_last_id: Option<Uuid>,
}

/// A value that may be null but not left out.
fn stated<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::deserialize(deserializer)
}

/// A formula to look at, with the numbers of an example.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct SettlementFormulaPreviewInput {
    pub formula: SettlementFormulaKind,
    pub parts: Vec<Part>,
    /// The day whose company rules it is compared with. Null or left out: today.
    #[serde(default)]
    pub effective_from: Option<CivilDate>,
    /// Null or left out: the numbers of `sample` in SettlementFormulaBase. Field `sample.<name>` OUT_OF_RANGE: a wage from 0.01 to
    /// 1,000,000,000 SAR, service of 1 to 21,960 days, leave of 0 to 2,000 days, 0 to 21,960 days left, at most 400 `allowances`, each
    /// `sample.allowances.<n>.amount` from 0 to 1,000,000,000 SAR; `sample.basic_salary` ABOVE_WAGE; `sample.allowances.<n>.code` DUPLICATE.
    #[serde(default)]
    pub sample: Option<SettlementFormulaSample>,
}

/// A case in which the formula gives too little.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SettlementFormulaCase {
    pub sample: SettlementFormulaSample,
    /// What the formula gives. Null: it cannot be worked out, `problem` says why.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub amount: Option<Money>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub problem: Option<LineProblem>,
    /// What is due in this case.
    pub least: Money,
}

impl From<&TooLow> for SettlementFormulaCase {
    fn from(low: &TooLow) -> Self {
        SettlementFormulaCase {
            sample: low.sample.clone(),
            amount: low.formula.ok().map(Money::from_halalas),
            problem: low.formula.err(),
            least: Money::from_halalas(low.least),
        }
    }
}

/// The formula with the numbers of the example.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SettlementFormulaExample {
    pub sample: SettlementFormulaSample,
    /// What the formula gives. Null: it cannot be worked out with these numbers, and the rules pay.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub amount: Option<Money>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub problem: Option<LineProblem>,
    /// `problem` in words.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub problem_ar: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub problem_en: Option<String>,
    /// What the company's rules give.
    pub by_rules: Money,
    /// What is paid: the larger of the two.
    pub paid: Money,
    /// The formula gives less than the rules, so the amount is raised to theirs.
    pub raised: bool,
}

/// What a formula says and gives.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SettlementFormulaPreview {
    /// It can be saved: `problems` is empty and `below_law` is null. Keep the save button off while it is false.
    pub valid: bool,
    /// What is wrong with the formula itself, in the order of the parts. Not empty: `below_law`, `below_rules` and `example` are null.
    pub problems: Vec<FormulaProblem>,
    /// What stands there, in words; also for a formula that is not valid.
    pub sentence: Sentence,
    /// The first of the fixed cases in which it gives less than the Labour Law (`article` in SettlementFormulaBase), or cannot be
    /// worked out. Not every possible case is tried: a settlement is compared again with the numbers of the employee.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub below_law: Option<SettlementFormulaCase>,
    /// The first of them in which it gives less than the company's own rules. It can be saved; such an employee is paid by the
    /// rules.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub below_rules: Option<SettlementFormulaCase>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub example: Option<SettlementFormulaExample>,
}

// --- reading -------------------------------------------------------------------------------------

/// A stored version.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Stored {
    id: Uuid,
    group: Uuid,
    kind: SettlementFormulaKind,
    from: NaiveDate,
    seq: i32,
    parts: Option<Vec<Part>>,
    created_by: Uuid,
    created_at: DateTime<Utc>,
}

/// Every version, by formula, day and number; of one group, or of all.
async fn stored(tx: &mut TenantTx, group: Option<Uuid>) -> Result<Vec<Stored>, AppError> {
    let failed = || query_failed("read the formulas of settlements");
    let rows = sqlx::query(
        "SELECT id, pay_group_id, formula, effective_from, seq, parts, created_by_membership_id, created_at \
         FROM eos_settlement_formulas WHERE tenant_id = $1 AND ($2::uuid IS NULL OR pay_group_id = $2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(group)
    .fetch_all(&mut **tx)
    .await
    .map_err(failed())?;
    let mut versions = rows
        .iter()
        .map(|row| {
            let kind: String = row.try_get("formula").map_err(failed())?;
            let parts: Option<Json> = row.try_get("parts").map_err(failed())?;
            Ok(Stored {
                id: row.try_get("id").map_err(failed())?,
                group: row.try_get("pay_group_id").map_err(failed())?,
                kind: SettlementFormulaKind::from_db(&kind).ok_or_else(AppError::internal)?,
                from: row.try_get("effective_from").map_err(failed())?,
                seq: row.try_get("seq").map_err(failed())?,
                parts: parts
                    .map(serde_json::from_value)
                    .transpose()
                    .map_err(|_| AppError::internal())?,
                created_by: row.try_get("created_by_membership_id").map_err(failed())?,
                created_at: row.try_get("created_at").map_err(failed())?,
            })
        })
        .collect::<Result<Vec<_>, AppError>>()?;
    versions.sort_by_key(|one| (one.kind, one.from, one.seq));
    Ok(versions)
}

/// The version of `group` and `kind` in force on `on`: the latest day on or before it, the newest of that day.
fn in_force(
    versions: &[Stored],
    group: Uuid,
    kind: SettlementFormulaKind,
    on: NaiveDate,
) -> Option<&Stored> {
    versions
        .iter()
        .filter(|one| one.group == group && one.kind == kind && one.from <= on)
        .max_by_key(|one| (one.from, one.seq))
}

/// What each of `groups` states on `on`, for a settlement with that last working day. A group and a formula that are not in the
/// answer are paid by the rules of the company.
pub(crate) async fn stated_on(
    tx: &mut TenantTx,
    groups: &[Uuid],
    on: NaiveDate,
) -> Result<HashMap<(Uuid, SettlementFormulaKind), StatedFormula>, AppError> {
    let only = match groups {
        [] => return Ok(HashMap::new()),
        [one] => Some(*one),
        _ => None,
    };
    let versions = stored(tx, only).await?;
    let named = versions.iter().filter_map(|one| one.parts.as_ref());
    let names = if named
        .flatten()
        .any(|part| matches!(part, Part::Item { .. }))
    {
        formula_names(tx).await?
    } else {
        BTreeMap::new()
    };
    Ok(groups
        .iter()
        .flat_map(|group| SettlementFormulaKind::ALL.map(|kind| (*group, kind)))
        .filter_map(|(group, kind)| {
            let version = in_force(&versions, group, kind, on)?;
            let stated = StatedFormula {
                version_id: version.id,
                from: version.from,
                parts: version.parts.clone()?,
                names: names.clone(),
            };
            Some(((group, kind), stated))
        })
        .collect())
}

/// Does any pay group of the company state a formula?
pub(crate) async fn any_stated(tx: &mut TenantTx) -> Result<bool, AppError> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM eos_settlement_formulas WHERE tenant_id = $1)")
        .bind(tx.tenant().tenant_id.as_uuid())
        .fetch_one(&mut **tx)
        .await
        .map_err(query_failed("look for formulas of settlements"))
}

/// Code of an allowance → its name.
type Names = BTreeMap<String, ItemName>;

fn in_words(parts: Vec<Part>, names: &Names) -> ItemFormula {
    ItemFormula {
        sentence: say(&parts, names),
        parts,
    }
}

fn say(parts: &[Part], names: &Names) -> Sentence {
    sentence(parts, "", names)
}

fn base(
    kind: SettlementFormulaKind,
    rules: &EosRules,
    allowances: &FormulaAllowances,
) -> SettlementFormulaBase {
    let mut words = allowances.words(&kind.variables());
    for word in &mut words.variables {
        if word.key == Variable::FullPackage {
            word.description_ar = Some(
                "أجره الشهري الكامل في آخر يوم عمل: الأساسي والسكن وكل بدلاته الثابتة. يُحسب عليه هذا التعويض ومبلغ الإشعار."
                    .to_owned(),
            );
            word.description_en = Some(
                "His full monthly wage on the last working day: basic salary, housing and all his recurring allowances. This \
                 compensation and the notice money are counted on it."
                    .to_owned(),
            );
        }
    }
    SettlementFormulaBase {
        formula: kind,
        article: kind.article().to_owned(),
        words,
        rules_formula: in_words(rules_as_formula(kind, rules), &Names::new()),
        sample: formula_rules::example(kind),
    }
}

fn of_group(
    group: PayGroup,
    versions: &[Stored],
    (people, names): (&HashMap<Uuid, EmployeeRef>, &Names),
    today: NaiveDate,
) -> GroupSettlementFormulas {
    let current: HashSet<Uuid> = SettlementFormulaKind::ALL
        .into_iter()
        .filter_map(|kind| in_force(versions, group.id, kind, today))
        .map(|one| one.id)
        .collect();
    let own: Vec<&Stored> = versions
        .iter()
        .filter(|one| one.group == group.id)
        .collect();
    let versions = own
        .iter()
        .enumerate()
        .map(|(at, one)| SettlementFormulaVersion {
            id: one.id,
            formula: one.kind,
            effective_from: CivilDate::from_naive(one.from),
            stated: one.parts.clone().map(|parts| in_words(parts, names)),
            in_force: current.contains(&one.id),
            replaced: own
                .get(at + 1)
                .is_some_and(|next| (next.kind, next.from) == (one.kind, one.from)),
            last: !own
                .iter()
                .any(|other| other.kind == one.kind && other.seq > one.seq),
            created_at: Timestamp::from_datetime(one.created_at),
            created_by: people.get(&one.created_by).cloned(),
        })
        .collect();
    GroupSettlementFormulas {
        pay_group_id: group.id,
        legal_entity_id: group.legal_entity_id,
        name_ar: group.name_ar,
        name_en: group.name_en,
        is_default: group.is_default,
        active: group.active,
        versions,
    }
}

/// The groups as they are now, or one of them.
async fn groups(
    module: &Eos,
    tx: &mut TenantTx,
    only: Option<Uuid>,
) -> Result<Vec<GroupSettlementFormulas>, AppError> {
    let versions = stored(tx, only).await?;
    let mut members: Vec<Uuid> = versions.iter().map(|one| one.created_by).collect();
    members.sort_unstable();
    members.dedup();
    let people = people::insights::refs_by_employee_or_membership(tx, &members).await?;
    let names = formula_names(tx).await?;
    Ok(payroll::pay_groups::all(tx, None)
        .await?
        .into_iter()
        .filter(|group| only.is_none_or(|only| only == group.id))
        .map(|group| of_group(group, &versions, (&people, &names), module.today()))
        .collect())
}

/// What a version of `groups` names and `allowances` no longer offers.
fn items_off(
    groups: &[GroupSettlementFormulas],
    allowances: &FormulaAllowances,
    mut names: Names,
) -> Vec<FormulaItem> {
    let in_use = allowances.words(&[]).items;
    let versions = groups.iter().flat_map(|group| &group.versions);
    let stated = versions.filter_map(|version| version.stated.as_ref());
    let named: BTreeSet<&str> = stated
        .flat_map(|stated| &stated.parts)
        .filter_map(|part| match part {
            Part::Item { code } => Some(code.as_str()),
            _ => None,
        })
        .filter(|code| in_use.iter().all(|item| item.code != *code))
        .collect();
    named
        .into_iter()
        .filter_map(|code| {
            let name = names.remove(code)?;
            Some(FormulaItem {
                code: code.to_owned(),
                name_ar: name.ar,
                name_en: name.en,
            })
        })
        .collect()
}

/// Needs `eos.settlement.read`.
pub async fn get(module: &Eos, caller: &Caller<'_>) -> Result<SettlementFormulas, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, SETTLEMENT_READ).await?;
    ensure_setup(&mut tx).await?;
    let InForce { rules, .. } = rules_on(&mut tx, module.today()).await?;
    let may_change = match caller.require(&mut tx, RULE_MANAGE).await {
        Ok(()) => true,
        Err(error) if error.code == ErrorCode::Forbidden => false,
        Err(error) => return Err(error),
    };
    let groups = groups(module, &mut tx, None).await?;
    let allowances = FormulaAllowances::read(&module.payroll, &mut tx).await?;
    let names = formula_names(&mut tx).await?;
    tx.commit().await?;
    let items_off = items_off(&groups, &allowances, names);
    Ok(SettlementFormulas {
        formulas: SettlementFormulaKind::ALL
            .into_iter()
            .map(|kind| base(kind, &rules, &allowances))
            .collect(),
        groups,
        items_off,
        in_effect: true,
        may_change,
    })
}

// --- checking and saving -------------------------------------------------------------------------

fn read(
    kind: SettlementFormulaKind,
    parts: &[Part],
    allowances: &FormulaAllowances,
) -> Result<Formula, Vec<Problem>> {
    let known = allowances.vocabulary(kind.variables());
    Formula::read(parts, Limits::WHOLE, Some(&known))
}

/// 1234567 is 12,345.67.
fn riyals(halalas: i64) -> String {
    let whole = (halalas / 100).to_string();
    let mut text = String::new();
    for (at, digit) in whole.chars().enumerate() {
        if at > 0 && (whole.len() - at).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    format!("{text}.{:02}", halalas % 100)
}

/// The numbers of a case that its formula reads, in words. `names_allowances`: the formula names one.
fn case_text(
    kind: SettlementFormulaKind,
    sample: &SettlementFormulaSample,
    names_allowances: bool,
) -> String {
    let mut text = format!(
        "a monthly wage of {} (basic salary {}) after {} days of service",
        riyals(sample.monthly_wage.halalas()),
        riyals(sample.basic_salary.halalas()),
        sample.service_days,
    );
    match kind {
        SettlementFormulaKind::Award | SettlementFormulaKind::ResignationAward => {}
        SettlementFormulaKind::LeaveBalance => {
            text.push_str(&format!(
                " and {}.{:02} days of leave",
                sample.leave_days_x100 / 100,
                sample.leave_days_x100 % 100
            ));
        }
        SettlementFormulaKind::Art77 if sample.fixed_term => {
            text.push_str(&format!(
                " and {} days left of a fixed-term contract",
                sample.remaining_contract_days
            ));
        }
        SettlementFormulaKind::Art77 => text.push_str(" under a contract without an end"),
    }
    if names_allowances && sample.allowances.is_empty() {
        text.push_str(", without any allowance that the formula names");
    }
    for one in &sample.allowances {
        let amount = riyals(one.amount.halalas());
        text.push_str(&format!(", with the allowance {} of {amount}", one.code));
    }
    text
}

/// 400 for a formula below the law or one that cannot be worked out.
fn refused(kind: SettlementFormulaKind, formula: &Formula, low: &TooLow) -> AppError {
    let case = case_text(kind, &low.sample, !formula.items().is_empty());
    let (code, message) = match low.formula {
        Ok(given) => (
            "BELOW_LEGAL_MINIMUM",
            format!(
                "The formula gives less than the legal minimum (Saudi Labour Law, Art. {}): {} instead of {} for {case}.",
                kind.article(),
                riyals(given),
                riyals(low.least),
            ),
        ),
        Err(problem) => (
            "CANNOT_BE_WORKED_OUT",
            format!("{} The case: {case}.", problem.texts().1),
        ),
    };
    AppError {
        message,
        ..AppError::validation(vec![field_error("parts", code)])
    }
}

fn check_sample(sample: &SettlementFormulaSample) -> Result<(), AppError> {
    let wage = |money: Money| (1..=MAX_WAGE).contains(&money.halalas());
    let fields = [
        ("monthly_wage", wage(sample.monthly_wage)),
        ("basic_salary", wage(sample.basic_salary)),
        (
            "service_days",
            (1..=MAX_DAYS).contains(&sample.service_days),
        ),
        (
            "leave_days_x100",
            (0..=MAX_LEAVE_X100).contains(&sample.leave_days_x100),
        ),
        (
            "remaining_contract_days",
            (0..=MAX_DAYS).contains(&sample.remaining_contract_days),
        ),
        ("allowances", sample.allowances.len() <= Limits::WHOLE.parts),
    ];
    let mut problems: Vec<_> = fields
        .into_iter()
        .filter(|(_, fits)| !fits)
        .map(|(field, _)| field_error(format!("sample.{field}"), "OUT_OF_RANGE"))
        .collect();
    if problems.is_empty() {
        let mut seen = HashSet::new();
        for (at, one) in sample.allowances.iter().enumerate() {
            if !(0..=MAX_WAGE).contains(&one.amount.halalas()) {
                let field = format!("sample.allowances.{at}.amount");
                problems.push(field_error(field, "OUT_OF_RANGE"));
            }
            if !seen.insert(one.code.as_str()) {
                let field = format!("sample.allowances.{at}.code");
                problems.push(field_error(field, "DUPLICATE"));
            }
        }
    }
    if problems.is_empty() && sample.basic_salary > sample.monthly_wage {
        problems.push(field_error("sample.basic_salary", "ABOVE_WAGE"));
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(AppError::validation(problems))
    }
}

fn worked_example(
    kind: SettlementFormulaKind,
    formula: &Formula,
    rules: &EosRules,
    sample: SettlementFormulaSample,
) -> SettlementFormulaExample {
    let case = Case::from(&sample);
    let given = amount(formula, &case, &sample.items(), rules.days_per_year);
    let due = by_rules(kind, rules, &case);
    let texts = given.err().map(LineProblem::texts);
    SettlementFormulaExample {
        sample,
        amount: given.ok().map(Money::from_halalas),
        problem: given.err(),
        problem_ar: texts.map(|(ar, _)| ar.to_owned()),
        problem_en: texts.map(|(_, en)| en.to_owned()),
        by_rules: Money::from_halalas(due),
        paid: Money::from_halalas(given.map_or(due, |given| given.max(due))),
        raised: given.is_ok_and(|given| given + formula_rules::ROUNDING < due),
    }
}

/// Needs `eos.settlement.read`. What a formula says and gives, and where it is too low; nothing is saved and no employee is read.
/// 400 `sample` as [`SettlementFormulaPreviewInput`] says; a formula that is wrong is an answer, no error.
pub async fn preview(
    module: &Eos,
    caller: &Caller<'_>,
    input: &SettlementFormulaPreviewInput,
) -> Result<SettlementFormulaPreview, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, SETTLEMENT_READ).await?;
    let kind = input.formula;
    let typed = input.sample.clone();
    let sample = typed.unwrap_or_else(|| formula_rules::example(kind));
    check_sample(&sample)?;
    ensure_setup(&mut tx).await?;
    let on = input
        .effective_from
        .map_or_else(|| module.today(), |day| day.as_naive());
    let InForce { rules, .. } = rules_on(&mut tx, on).await?;
    let allowances = FormulaAllowances::read(&module.payroll, &mut tx).await?;
    let names = formula_names(&mut tx).await?;
    tx.commit().await?;
    // A list that is too long is not read out.
    let shown = input.parts.len().min(Limits::WHOLE.parts);
    let said = say(&input.parts[..shown], &names);
    Ok(match read(kind, &input.parts, &allowances) {
        Err(problems) => {
            let check = FormulaCheck::of(&problems, said);
            SettlementFormulaPreview {
                valid: false,
                problems: check.problems,
                sentence: check.sentence,
                below_law: None,
                below_rules: None,
                example: None,
            }
        }
        Ok(formula) => {
            let found = compare(kind, &formula, &rules);
            SettlementFormulaPreview {
                valid: found.law.is_none(),
                problems: Vec::new(),
                sentence: said,
                below_law: found.law.as_ref().map(SettlementFormulaCase::from),
                below_rules: found.rules.as_ref().map(SettlementFormulaCase::from),
                example: Some(worked_example(kind, &formula, &rules, sample)),
            }
        }
    })
}

fn stale() -> AppError {
    conflict(
        "Somebody else saved this formula. Read it again.",
        "expected_last_id",
        "STALE_VERSION",
    )
}

/// Needs `eos.rule.manage`. 404 unknown pay group; 400 as [`SettlementFormulaInput`] says; 409 `expected_last_id` STALE_VERSION.
/// Audited with the formula that was in force on that day and the new one. Answers the group as it is now.
pub async fn create(
    module: &Eos,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    pay_group_id: Uuid,
    input: &SettlementFormulaInput,
) -> Result<GroupSettlementFormulas, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RULE_MANAGE).await?;
    let known = payroll::pay_groups::all(&mut tx, None).await?;
    if !known.iter().any(|group| group.id == pay_group_id) {
        return Err(AppError::not_found());
    }
    let (kind, from) = (input.formula, input.effective_from.as_naive());
    let versions = stored(&mut tx, Some(pay_group_id)).await?;
    let last = versions
        .iter()
        .filter(|one| one.kind == kind)
        .max_by_key(|one| one.seq);
    if last.map(|one| one.id) != input.expected_last_id {
        return Err(stale());
    }
    let before = in_force(&versions, pay_group_id, kind, from).and_then(|one| one.parts.as_ref());
    match &input.parts {
        Some(parts) => {
            let allowances = FormulaAllowances::read(&module.payroll, &mut tx).await?;
            let formula = read(kind, parts, &allowances).map_err(|problems| {
                AppError::validation(problems.iter().map(|p| as_detail("parts", p)).collect())
            })?;
            ensure_setup(&mut tx).await?;
            let InForce { rules, .. } = rules_on(&mut tx, from).await?;
            if let Some(low) = compare(kind, &formula, &rules).law {
                return Err(refused(kind, &formula, &low));
            }
        }
        None if before.is_none() => return Err(invalid("parts", "NOTHING_TO_END")),
        None => {}
    }
    let parts = input
        .parts
        .as_ref()
        .map(serde_json::to_value)
        .transpose()
        .map_err(|_| AppError::internal())?;
    // Two at once take the same number: the second finds it taken.
    let id: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO eos_settlement_formulas (tenant_id, pay_group_id, formula, effective_from, seq, parts, \
           created_by_membership_id) VALUES ($1, $2, $3, $4, $5, $6, $7) \
         ON CONFLICT (tenant_id, pay_group_id, formula, seq) DO NOTHING RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(pay_group_id)
    .bind(kind.db_value())
    .bind(from)
    .bind(last.map_or(1, |one| one.seq + 1))
    .bind(&parts)
    .bind(caller.principal.membership_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("save a formula of settlements"))?;
    let id = id.ok_or_else(stale)?;
    let told = |parts: Json| {
        json!({
            "pay_group_id": pay_group_id, "formula": kind, "effective_from": input.effective_from, "parts": parts,
        })
    };
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: FORMULA_CREATED,
            entity_type: "eos_settlement_formula",
            entity_id: Some(id),
            before: Some(told(json!(before))),
            after: Some(told(json!(parts))),
        },
    )
    .await?;
    let answer = groups(module, &mut tx, Some(pay_group_id))
        .await?
        .pop()
        .ok_or_else(AppError::internal)?;
    tx.commit().await?;
    Ok(answer)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(from: (i32, u32, u32), seq: i32, parts: Option<Vec<Part>>) -> Stored {
        Stored {
            id: Uuid::from_u128(u128::try_from(seq).unwrap()),
            group: Uuid::nil(),
            kind: SettlementFormulaKind::Award,
            from: NaiveDate::from_ymd_opt(from.0, from.1, from.2).unwrap(),
            seq,
            parts,
            created_by: Uuid::nil(),
            created_at: DateTime::UNIX_EPOCH,
        }
    }

    #[test]
    fn the_newest_version_of_the_latest_day_is_in_force() {
        let all = [
            version((2026, 1, 1), 1, None),
            version((2026, 1, 1), 3, None),
            version((2026, 6, 1), 2, None),
        ];
        let on = |y, m, d| {
            let day = NaiveDate::from_ymd_opt(y, m, d).unwrap();
            let found = in_force(&all, Uuid::nil(), SettlementFormulaKind::Award, day);
            found.map(|one| one.seq)
        };
        assert_eq!(on(2025, 12, 31), None);
        // Of one day the one that was saved last, whenever the later day was saved.
        assert_eq!(on(2026, 1, 1), Some(3));
        assert_eq!(on(2026, 5, 31), Some(3));
        assert_eq!(on(2026, 6, 1), Some(2));
        let day = NaiveDate::from_ymd_opt(2026, 6, 1).unwrap();
        assert!(in_force(&all, Uuid::nil(), SettlementFormulaKind::Art77, day).is_none());
    }

    #[test]
    fn amounts_in_a_message_are_written_as_people_write_them() {
        for (halalas, text) in [
            (0, "0.00"),
            (99, "0.99"),
            (123_456, "1,234.56"),
            (123_456_789, "1,234,567.89"),
        ] {
            assert_eq!(riyals(halalas), text);
        }
    }

    #[test]
    fn an_example_with_impossible_numbers_is_refused_by_field() {
        let good = formula_rules::example(SettlementFormulaKind::Art77);
        assert!(check_sample(&good).is_ok());
        let told = |sample| -> Vec<(String, String)> {
            let error = check_sample(&sample).unwrap_err();
            error
                .details
                .into_iter()
                .map(|d| (d.field, d.code))
                .collect()
        };
        let one = |field: &str, code: &str| vec![(format!("sample.{field}"), code.to_owned())];
        let less = SettlementFormulaSample {
            monthly_wage: Money::from_halalas(1),
            ..good.clone()
        };
        assert_eq!(told(less), one("basic_salary", "ABOVE_WAGE"));
        let none = SettlementFormulaSample {
            service_days: 0,
            ..good.clone()
        };
        assert_eq!(told(none), one("service_days", "OUT_OF_RANGE"));
        let allowance = |code: &str, amount| formula_rules::SettlementFormulaAllowance {
            code: code.to_owned(),
            amount: Money::from_halalas(amount),
        };
        let twice = SettlementFormulaSample {
            allowances: vec![allowance("FOOD", 0), allowance("FOOD", 1)],
            ..good.clone()
        };
        assert_eq!(told(twice), one("allowances.1.code", "DUPLICATE"));
        let below = SettlementFormulaSample {
            allowances: vec![allowance("FOOD", -1)],
            ..good
        };
        assert_eq!(told(below), one("allowances.0.amount", "OUT_OF_RANGE"));
    }

    #[test]
    fn the_wage_of_every_formula_says_what_it_counts() {
        for kind in SettlementFormulaKind::ALL {
            let none = FormulaAllowances::default();
            let base = base(kind, &crate::rules::default_rules(), &none);
            let wage = &base.words.variables[0];
            assert_eq!(wage.key, kind.wage());
            assert!(wage.description_ar.is_some() && wage.description_en.is_some());
            assert!(base.words.items.is_empty());
        }
    }
}
