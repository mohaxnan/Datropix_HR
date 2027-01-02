//! The pay items of the company in one list (T-0280 S2, migration 0129): its allowances, additions and deductions with two
//! names, a description, on or off and the way they are worked out; add, change, delete.
//!
//! One list, one store per kind:
//! - ALLOWANCE: `payroll_allowances`. The amounts are on the employees' rows (`payroll_pay_components`, [`crate::components`]),
//!   which point to their item. The contract's basic, housing and other allowances come first and are changed in the contract.
//! - ADDITION / DEDUCTION: the company's names (`payroll_entry_names`, [`crate::company_names`]), and the ready types of
//!   [`crate::entry_names`] with what the company changed about them (`payroll_ready_entry_types`).
//!
//! **Off.** An item that is off is offered nowhere and refused for a new entry, or for one more employee (`NAME_STOPPED`). It
//! cannot be switched off while an open run has an amount of it (409 [`IN_OPEN_RUN`]), so this never changes an entry or an
//! amount. A run that was sent or locked keeps its entries, also when it is returned. An employee who has the allowance keeps it,
//! and is paid it, until it is ended in his salary.
//!
//! **Names.** A calculation writes the allowance names of the day on the payslip (`PayslipFacts::component_names`), as it does
//! with typed names. A rename marks the calculated open runs that use the item; what was sent or locked never changes.
//!
//! **Housing.** Its amounts are in the contracts, so its switch is refused while anybody has one there (409 [`IN_CONTRACTS`] with
//! the number), and while it is off no contract gets one (`people::housing_item`). It stands on the company's setting (0162).
//!
//! **Ready items off the list** (0162). A ready item nobody used can be taken off the list. It is then off as well, so everything
//! that refuses an item that is off refuses it, and it waits in [`PayItemList::removed_items`] to be put back. Its names stay, for
//! what was printed.
//!
//! **Business trips and flight tickets** are no entries: an approved one comes into the run by itself. What keeps these items on, and
//! what they stop while they are off, is in [`crate::trip_switch`].
//!
//! **Locked.** Nothing in the program fills [`NOT_FILLED`] yet: one that is on stays as it is ([`SwitchLock`]).
//!
//! Rights: read `payroll.run.read`, change `payroll.component.manage`. Changes are audited with the old and the new values; of
//! HR's note on a legal basis only that it changed. Nothing of it is logged.
//!
//! Lock order: allowance codes, open runs, the switch of housing, the item. The switch never before the runs: a contract is
//! written with its person held, and a calculation waits for that person with its run held (q0162h-1).

use std::collections::BTreeMap;

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::calc::HOUSING;
use crate::company_names::{
    self, CompanyEntryNamePatch, DeductionBasis, MAX_BASIS_NOTE, lock_names, lock_open_runs,
};
use crate::components::{
    self, ABOUT_HOUSING, Known, READY_ALLOWANCES, fresh_code, hold_allowance_codes,
    is_same_allowance, name_problem,
};
use crate::entry_names::{
    self, EntryItem, clean, item_of, label, listed, match_key, spellings, taken_by_system,
};
use crate::item_rules;
use crate::item_settings::{known_group, refuse_in_formula};
use crate::name_join::is_joined;
use crate::open_differences::month_text;
use crate::runs::{EntryKind, RunStatus, load};
use crate::salary::may_change_allowances;
use crate::trip_pay::{BUSINESS_TRIP, FLIGHT_TICKET};
use crate::trip_switch::{self, Reach};
use crate::{COMPONENT_MANAGE, Payroll, RUN_READ, conflict, field_error, invalid, query_failed};

pub const PAY_ITEM_CREATED: Action = Action::new("payroll.pay_item.create");
pub const PAY_ITEM_UPDATED: Action = Action::new("payroll.pay_item.update");
pub const PAY_ITEM_DELETED: Action = Action::new("payroll.pay_item.delete");
pub const PAY_ITEM_RESTORED: Action = Action::new("payroll.pay_item.restore");

/// 409 detail code (field `stopped`): an open run has an amount of the item. One more detail for each such run: field
/// `open_run:<run id>`, code = its month (`YYYY-MM`).
pub const IN_OPEN_RUN: &str = "IN_OPEN_RUN";

/// 409 detail code (field `stopped`): housing stands in the contract of somebody. One more detail: field `employee_count`, code = how
/// many people have it today or from a later day on.
pub const IN_CONTRACTS: &str = "IN_CONTRACTS";
/// 409 detail code (field `stopped` or `code`): see [`SwitchLock`].
pub const SWITCH_LOCKED: &str = "SWITCH_LOCKED";
/// 409 detail code (field `code`): the item was used. More details: `employee_count` and `run_count` (not sent when it is 0) with
/// the number as code, and `instead` with [`SWITCH_OFF`] while it can be switched off.
pub const ITEM_USED: &str = "ITEM_USED";
pub const SWITCH_OFF: &str = "SWITCH_OFF";

/// The ready additions another part of the program is to fill, and none does yet: expense claims.
const NOT_FILLED: [&str; 1] = ["ADD_READY_EXPENSE_CLAIM"];

/// Longest description, in characters (migration 0129 CHECK).
pub(crate) const MAX_DESCRIPTION: usize = 500;
/// The contract's own allowances, as the calculation codes them.
const CONTRACT_ITEMS: [&str; 3] = ["BASIC", "HOUSING", "OTHER"];
/// Those of them the company can describe.
const DESCRIBED: [&str; 2] = [HOUSING, "OTHER"];
/// What the other allowances of the contract are (Arabic, English), until the company writes its own.
const ABOUT_OTHER: (&str, &str) = (
    "مجموع البدلات الأخرى المكتوبة في عقد الموظف بلا بند خاص بكل منها، ومبلغه من العقد",
    "All other allowances written in the employee's contract without an item of their own; the amount comes from the contract",
);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PayItemKind {
    /// Paid every month, written in the employee's salary.
    Allowance,
    /// Of one month, entered in its run.
    Addition,
    /// As ADDITION.
    Deduction,
}

impl PayItemKind {
    const ALL: [PayItemKind; 3] = [
        PayItemKind::Allowance,
        PayItemKind::Addition,
        PayItemKind::Deduction,
    ];

    /// As stored (migration 0131) and sent.
    pub(crate) const fn as_db(self) -> &'static str {
        match self {
            PayItemKind::Allowance => "ALLOWANCE",
            PayItemKind::Addition => "ADDITION",
            PayItemKind::Deduction => "DEDUCTION",
        }
    }

    const fn entry(self) -> Option<EntryKind> {
        match self {
            PayItemKind::Allowance => None,
            PayItemKind::Addition => Some(EntryKind::Addition),
            PayItemKind::Deduction => Some(EntryKind::Deduction),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PayItemSource {
    /// Part of every contract: read only here.
    Contract,
    /// Every company has it: its names stay, and one nobody used can be taken off the list and put back.
    Ready,
    /// Added by the company.
    Company,
}

/// Where the item stands on the page. It says nothing about insurance or the end of service.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PayItemSection {
    /// BASIC, HOUSING, TRANSPORT and COMMISSION_ALLOWANCE.
    Fixed,
    /// The other allowances: OTHER of the contract, the other ready ones and the company's own.
    Remaining,
    /// Additions and deductions of one month.
    Variable,
}

/// How the amount comes about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PayItemCalculation {
    /// An amount entered per employee.
    FixedAmount,
    /// A formula works it out for everybody who has the item (T-0280, `/v1/payroll/pay-items/{kind}/{code}/setting`).
    Formula,
}

impl PayItemCalculation {
    pub(crate) const fn as_db(self) -> &'static str {
        match self {
            PayItemCalculation::FixedAmount => "FIXED_AMOUNT",
            PayItemCalculation::Formula => "FORMULA",
        }
    }

    pub(crate) fn from_db(value: &str) -> Option<Self> {
        match value {
            "FIXED_AMOUNT" => Some(PayItemCalculation::FixedAmount),
            "FORMULA" => Some(PayItemCalculation::Formula),
            _ => None,
        }
    }
}

/// Why an item that is on cannot be switched off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema), schema(as = PayItemSwitchLock))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SwitchLock {
    /// The page that is to fill the item is not there yet, so its switch would do nothing.
    NotFilled,
}

impl SwitchLock {
    /// Of an item that is on, or off, for the company or a pay group.
    pub(crate) fn of(kind: PayItemKind, code: &str, on: bool) -> Option<Self> {
        (on && kind == PayItemKind::Addition && NOT_FILLED.contains(&code))
            .then_some(SwitchLock::NotFilled)
    }
}

/// An open run with an amount of the item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayItemOpenRun {
    pub run_id: Uuid,
    /// `YYYY-MM`.
    #[cfg_attr(feature = "openapi", schema(pattern = r"^\d{4}-\d{2}$"))]
    pub month: String,
    pub status: RunStatus,
    /// How many people have it there.
    pub employee_count: i64,
    /// The pay group of the run. Always sent, as its names.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub pay_group_id: Uuid,
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub pay_group_name_ar: String,
    /// Null: no English name, the Arabic one is shown.
    pub pay_group_name_en: Option<String>,
}

/// How the item stands for the pay group that was asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayItemGroupSetting {
    /// The item is in use there.
    pub enabled: bool,
    /// The pay group states no switch of its own and follows the company.
    pub enabled_inherited: bool,
    /// Of its setting (`/v1/payroll/pay-items/{kind}/{code}/setting`), sent back there as `expected_version`. 0: the group states
    /// nothing yet.
    pub version: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayItem {
    pub kind: PayItemKind,
    /// Its line code, unique within its kind; never changes, also when the name does.
    pub code: String,
    pub source: PayItemSource,
    pub section: PayItemSection,
    pub name_ar: String,
    /// Null: no English name, the Arabic one is shown.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub name_en: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub description: Option<String>,
    /// What a ready allowance, housing, the other allowances, a ready addition or one of the newer ready deductions is for, in our words: shown while `description` is null. Not sent for other items.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ready_description_ar: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ready_description_en: Option<String>,
    /// For the company. A pay group may have its own: see its setting.
    pub calculation: PayItemCalculation,
    /// Since when it is off. Null: in use.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub stopped_at: Option<Timestamp>,
    /// Why it cannot be switched off (409 SWITCH_LOCKED) nor taken off the list. Null: it can, by the other rules. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub switch_lock: Option<SwitchLock>,
    /// The company took this ready item off its list: only [`every_item_of`] gives it.
    #[serde(skip)]
    pub(crate) removed: bool,
    /// Sent back as `expected_version`. 0: nothing was changed about a ready item yet (and for BASIC, always). HOUSING and OTHER have the
    /// version of their setting.
    pub version: i32,
    /// ADDITION, DEDUCTION: the entries in all runs. ALLOWANCE: how often it was written for an employee, ended ones too.
    /// CONTRACT: 0, not counted.
    pub use_count: i64,
    /// ALLOWANCE: the employees who have it today or from a later day on. Null for the other kinds and CONTRACT.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub employee_count: Option<i64>,
    /// ADDITION, DEDUCTION: the newest payroll month with an entry (`YYYY-MM`). Null: none, or an ALLOWANCE.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub last_month: Option<String>,
    /// The runs that are not sent yet and have an amount of it, by month: while there is one, it cannot be switched off.
    pub open_runs: Vec<PayItemOpenRun>,
    /// The code of the name that took this one over (`/v1/payroll/company-entry-names/{code}/join`): it is off for good.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub joined_into: Option<String>,
    /// DEDUCTION of the company: what allows it, as HR recorded it. Null: not recorded, and for every other item.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub legal_basis: Option<DeductionBasis>,
    /// HR's own words to it; null also for a caller who may not change items.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub legal_basis_note: Option<String>,
    /// A DEDUCTION that the system may also take by itself: the code of that line, ABSENCE, GOSI_EMPLOYEE or DISCIPLINARY_DEDUCTION.
    /// A warning: when it does, an entry of this item is taken as well, each on its own line. Not sent for other items.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub also_taken_by_system: Option<String>,
    /// Only with `pay_group_id` in the request for the list.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pay_group_setting: Option<PayItemGroupSetting>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayItemList {
    /// Allowances, additions, deductions; in each BASIC, TRANSPORT, HOUSING and COMMISSION_ALLOWANCE, the
    /// other ready ones, then the company's by Arabic name.
    pub items: Vec<PayItem>,
    /// The ready items the company took off the list: `restorePayItem` puts one back. In the order of the ready list. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub removed_items: Vec<RemovedPayItem>,
    /// The caller may add, change and delete.
    pub may_change: bool,
}

/// A ready item the company took off its list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RemovedPayItem {
    pub kind: PayItemKind,
    pub code: String,
    pub name_ar: String,
    /// Null: no English name, the Arabic one is shown.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub name_en: Option<String>,
    /// What it is for, in our words. Null: the name says it.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub description_ar: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub description_en: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PayItemInput {
    pub kind: PayItemKind,
    /// ALLOWANCE 1–100 characters, the others 1–60; not the name of a line the calculation writes (RESERVED_NAME). A DEDUCTION may be called absence or
    /// social insurance: see `also_taken_by_system`.
    pub name_ar: String,
    /// Optional, same limits.
    #[serde(default)]
    pub name_en: Option<String>,
    /// Up to 500 characters.
    #[serde(default)]
    pub description: Option<String>,
    /// What allows the deduction (Labor Law Art. 92): needed for a DEDUCTION (REQUIRED), NOT_ALLOWED for the others.
    #[serde(default)]
    pub legal_basis: Option<DeductionBasis>,
    /// Up to 500 characters, only with a legal basis. For HR only.
    #[serde(default)]
    pub legal_basis_note: Option<String>,
}

/// What changes; a field that is not sent stays as it is.
#[derive(Debug, Clone, Default, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PayItemPatch {
    /// The `version` that was read.
    pub expected_version: i32,
    /// As for a new item. NOT_ALLOWED for a READY item, as `name_en`; an allowance takes the names it has.
    #[serde(default)]
    pub name_ar: Option<String>,
    /// An empty text removes it.
    #[serde(default)]
    pub name_en: Option<String>,
    /// An empty text removes it.
    #[serde(default)]
    pub description: Option<String>,
    /// true: switch it off; false: use it again.
    #[serde(default)]
    pub stopped: Option<bool>,
    /// A deduction of the company only. It can be changed, not taken away.
    #[serde(default)]
    pub legal_basis: Option<DeductionBasis>,
    /// Only with a legal basis; an empty text removes it.
    #[serde(default)]
    pub legal_basis_note: Option<String>,
}

type OpenUse = BTreeMap<(PayItemKind, String), Vec<PayItemOpenRun>>;

/// Code, run, first day, status, people, and the pay group of the run (id, Arabic name, English name).
type EntryUse = (
    String,
    Uuid,
    NaiveDate,
    String,
    i64,
    Uuid,
    String,
    Option<String>,
);

/// Needs `payroll.run.read`. `kind`: only the items of this kind. `pay_group_id`: with their state there (404 unknown).
pub async fn list(
    module: &Payroll,
    caller: &Caller<'_>,
    kind: Option<PayItemKind>,
    pay_group_id: Option<Uuid>,
) -> Result<PayItemList, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RUN_READ).await?;
    known_group(&mut tx, pay_group_id).await?;
    let may_change = may_change_allowances(&mut tx, caller).await?;
    let mut items = Vec::new();
    for one in PayItemKind::ALL {
        if kind.is_none_or(|kind| kind == one) {
            items.extend(every_item_of(module, &mut tx, one).await?);
        }
    }
    let (removed, mut items): (Vec<_>, Vec<_>) = items.into_iter().partition(|item| item.removed);
    if let Some(group) = pay_group_id {
        let stated = stated_by_group(&mut tx, group).await?;
        for item in &mut items {
            let own = stated.get(&(item.kind.as_db().to_owned(), item.code.clone()));
            let (enabled, version) = own.copied().unwrap_or((None, 0));
            item.pay_group_setting = Some(PayItemGroupSetting {
                enabled: enabled.unwrap_or(item.stopped_at.is_none()),
                enabled_inherited: enabled.is_none(),
                version,
            });
        }
    }
    tx.commit().await?;
    if !may_change {
        for item in &mut items {
            item.legal_basis_note = None;
        }
    }
    let removed = removed.into_iter().map(|item| RemovedPayItem {
        kind: item.kind,
        code: item.code,
        name_ar: item.name_ar,
        name_en: item.name_en,
        description_ar: item.ready_description_ar,
        description_en: item.ready_description_en,
    });
    Ok(PayItemList {
        items,
        removed_items: removed.collect(),
        may_change,
    })
}

/// (kind, code) → (the switch the group states, the version of its setting).
async fn stated_by_group(
    tx: &mut TenantTx,
    group: Uuid,
) -> Result<BTreeMap<(String, String), (Option<bool>, i32)>, AppError> {
    let rows: Vec<(String, String, Option<bool>, i32)> = sqlx::query_as(
        "SELECT item_kind, item_code, enabled, version FROM payroll_item_settings \
         WHERE tenant_id = $1 AND pay_group_id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(group)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read what a pay group states about the items"))?;
    Ok(rows
        .into_iter()
        .map(|(kind, code, enabled, version)| ((kind, code), (enabled, version)))
        .collect())
}

/// Needs `payroll.component.manage`. Refusals: 400 `name_ar` / `name_en` REQUIRED, INVALID_VALUE, TOO_LONG, RESERVED_NAME;
/// `description`, `legal_basis_note` TOO_LONG; `legal_basis` REQUIRED or NOT_ALLOWED. 409 `name_ar` NAME_TAKEN (the company has
/// the name in this kind, in any spelling, maybe switched off) or LISTED_NAME (a ready type has it; when the company took it off its
/// list one more detail, field `removed_item`, code = its code: put it back instead). Audited.
pub async fn create(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &PayItemInput,
) -> Result<PayItem, AppError> {
    let mut tx = begin_change(module, caller).await?;
    let description = text_of(input.description.as_deref(), "description", MAX_DESCRIPTION)?;
    let note = text_of(
        input.legal_basis_note.as_deref(),
        "legal_basis_note",
        MAX_BASIS_NOTE,
    )?;
    match (input.kind, input.legal_basis) {
        (PayItemKind::Deduction, None) => return Err(invalid("legal_basis", "REQUIRED")),
        (PayItemKind::Deduction, Some(_)) => {}
        (_, None) if note.is_none() => {}
        _ => return Err(invalid("legal_basis", "NOT_ALLOWED")),
    }
    hold_allowance_codes(&mut tx).await?;
    let code = match input.kind.entry() {
        None => {
            let (name_ar, name_en) = allowance_names(&input.name_ar, input.name_en.as_deref())?;
            let items = every_item_of(module, &mut tx, PayItemKind::Allowance).await?;
            refuse_taken(&items, None, &name_ar)?;
            let known: Vec<Known> = components::known_allowances(&mut tx).await?;
            let code = fresh_code(&name_ar, &known)?;
            sqlx::query(
                "INSERT INTO payroll_allowances (tenant_id, code, name_ar, name_en, description, \
                 created_by_membership_id) VALUES ($1, $2, $3, $4, $5, $6)",
            )
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(&code)
            .bind(&name_ar)
            .bind(&name_en)
            .bind(&description)
            .bind(caller.principal.membership_id)
            .execute(&mut *tx)
            .await
            .map_err(query_failed("insert allowance"))?;
            code
        }
        Some(kind) => {
            let (ar, en) = (Some(input.name_ar.as_str()), input.name_en.as_deref());
            let own = entry_names::has_own(&mut tx, kind, ar).await?;
            let name = item_of(kind, None, ar, en, own).map_err(AppError::validation)?;
            let (name_ar, name_en) = match name {
                EntryItem::Name { name_ar, name_en } => (name_ar, name_en),
                EntryItem::Code(code) => {
                    let items = every_item_of(module, &mut tx, input.kind).await?;
                    let gone = items.iter().find(|item| item.code == code && item.removed);
                    return Err(listed_name(gone));
                }
            };
            let taken: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM payroll_entry_names \
                 WHERE tenant_id = $1 AND kind = $2 AND match_key = ANY($3))",
            )
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(kind.db_value())
            .bind(spellings(&name_ar))
            .fetch_one(&mut *tx)
            .await
            .map_err(query_failed("look for the name of a pay item"))?;
            if taken {
                return Err(name_taken());
            }
            let by = caller.principal.membership_id;
            let (code, _, _) = entry_names::remember(
                &mut tx,
                kind,
                &name_ar,
                name_en.as_deref(),
                by,
                &Default::default(),
            )
            .await?;
            sqlx::query(
                "UPDATE payroll_entry_names SET description = $3, legal_basis = $4, legal_basis_note = $5 \
                 WHERE tenant_id = $1 AND code = $2",
            )
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(&code)
            .bind(&description)
            .bind(input.legal_basis.map(DeductionBasis::db_value))
            .bind(&note)
            .execute(&mut *tx)
            .await
            .map_err(query_failed("complete a new pay item"))?;
            code
        }
    };
    let created = item(module, &mut tx, input.kind, &code).await?;
    let event = (PAY_ITEM_CREATED, None, Some(shown(&created)));
    record(&mut tx, caller, meta, &created, event).await?;
    tx.commit().await?;
    Ok(created)
}

/// Needs `payroll.component.manage`. 404 unknown item; 400 as [`create`]; 409 `code` CONTRACT_ITEM or NAME_JOINED,
/// `expected_version` STALE_VERSION, `name_ar` NAME_TAKEN or LISTED_NAME, `stopped` [`IN_OPEN_RUN`], [`SWITCH_LOCKED`],
/// [`IN_CONTRACTS`] (housing) or [`crate::item_settings::IN_FORMULA`]. Audited.
pub async fn update(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    kind: PayItemKind,
    code: &str,
    patch: &PayItemPatch,
) -> Result<PayItem, AppError> {
    let mut tx = begin_change(module, caller).await?;
    let after = update_in(module, &mut tx, caller, meta, (kind, code), patch).await?;
    tx.commit().await?;
    Ok(after)
}

/// [`update`] in the caller's transaction; the caller checked the permission.
pub(crate) async fn update_in(
    module: &Payroll,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    (kind, code): (PayItemKind, &str),
    patch: &PayItemPatch,
) -> Result<PayItem, AppError> {
    let before = hold(module, tx, kind, code, patch.expected_version).await?;
    let describes = takes_description(&before) && only_describes(&before, patch);
    if before.source == PayItemSource::Contract && !describes {
        return Err(contract_item());
    }
    let wanted = Wanted::of(&before, patch)?;
    if wanted.stopped && before.stopped_at.is_none() {
        refuse_locked(before.switch_lock, "stopped")?;
        if before.source == PayItemSource::Contract {
            refuse_in_contracts(tx).await?;
        }
        refuse_in_open_run(tx, &before, None).await?;
        trip_switch::refuse_in_open_trips(
            tx,
            module.leavers.as_deref(),
            &before,
            Reach::Company,
            module.today(),
        )
        .await?;
        refuse_in_formula(tx, &before, "stopped").await?;
    }
    let ready_type = before.source == PayItemSource::Ready && kind != PayItemKind::Allowance;
    let changed = match kind.entry() {
        None if describes => change_contract_item(tx, &before, &wanted).await?,
        None => change_allowance(module, tx, caller, &before, &wanted, patch).await?,
        Some(_) if ready_type => {
            if patch.name_ar.is_some() || patch.name_en.is_some() {
                return Err(invalid("name_ar", "NOT_ALLOWED"));
            }
            if patch.legal_basis.is_some() || patch.legal_basis_note.is_some() {
                return Err(invalid("legal_basis", "NOT_ALLOWED"));
            }
            change_ready_type(tx, caller, &before, &wanted).await?
        }
        Some(_) => change_name(tx, &before, &wanted, patch).await?,
    };
    if !changed {
        return Ok(before);
    }
    let after = item(module, tx, kind, code).await?;
    let (old, mut new) = (shown(&before), shown(&after));
    if before.legal_basis_note != after.legal_basis_note {
        new["legal_basis_note_changed"] = json!(true);
    }
    let event = (PAY_ITEM_UPDATED, Some(old), Some(new));
    record(tx, caller, meta, &after, event).await?;
    Ok(after)
}

/// Needs `payroll.component.manage`. Deletes an item nobody ever used; a ready one is taken off the list ([`restore`] puts it
/// back). 404 unknown item; 409 `code` CONTRACT_ITEM, READY_ITEM (one of the two fixed ready allowances), NAME_JOINED,
/// [`SWITCH_LOCKED`], [`ITEM_USED`] with the numbers, [`trip_switch::IN_OPEN_TRIPS`] / [`trip_switch::IN_OPEN_TICKETS`], or [`crate::item_settings::IN_FORMULA`]; `expected_version` STALE_VERSION. Audited.
pub async fn delete(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    kind: PayItemKind,
    code: &str,
    expected_version: i32,
) -> Result<(), AppError> {
    let mut tx = begin_change(module, caller).await?;
    let before = hold(module, &mut tx, kind, code, expected_version).await?;
    if before.source == PayItemSource::Contract {
        return Err(contract_item());
    }
    if kind == PayItemKind::Allowance && components::ready_allowance(code).is_some_and(|r| r.fixed)
    {
        return Err(conflict(
            "Every company has this item. Switch it off instead.",
            "code",
            "READY_ITEM",
        ));
    }
    refuse_locked(before.switch_lock, "code")?;
    let uses = Uses::of(&mut tx, &before).await?;
    if before.use_count > 0 || uses != Uses::default() {
        return Err(used(&before, uses));
    }
    trip_switch::refuse_in_open_trips(
        &mut tx,
        module.leavers.as_deref(),
        &before,
        Reach::Everybody,
        module.today(),
    )
    .await?;
    refuse_in_formula(&mut tx, &before, "code").await?;
    let id = if before.source == PayItemSource::Ready {
        take_off_the_list(&mut tx, caller, &before).await?
    } else {
        delete_own(&mut tx, &before).await?
    };
    write_audit(
        &mut tx,
        caller,
        meta,
        id,
        (PAY_ITEM_DELETED, Some(shown(&before)), None),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Needs `payroll.component.manage`. Puts a ready item back on the list, switched on, with the description the company gave it. 404
/// when it is not one the company took off. Audited.
pub async fn restore(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    kind: PayItemKind,
    code: &str,
) -> Result<PayItem, AppError> {
    let mut tx = begin_change(module, caller).await?;
    hold_allowance_codes(&mut tx).await?;
    let items = every_item_of(module, &mut tx, kind).await?;
    if !items.iter().any(|item| item.code == code && item.removed) {
        return Err(AppError::not_found());
    }
    let query = match kind.entry() {
        None => sqlx::query(
            "UPDATE payroll_allowances SET removed_at = NULL, stopped_at = NULL \
             WHERE tenant_id = $1 AND code = $2 AND $3::text IS NULL",
        ),
        Some(_) => sqlx::query(
            "UPDATE payroll_ready_entry_types SET removed_at = NULL, stopped_at = NULL \
             WHERE tenant_id = $1 AND code = $2 AND kind = $3",
        ),
    };
    query
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(code)
        .bind(kind.entry().map(EntryKind::db_value))
        .execute(&mut *tx)
        .await
        .map_err(query_failed("put a ready item back"))?;
    let after = item(module, &mut tx, kind, code).await?;
    let event = (PAY_ITEM_RESTORED, None, Some(shown(&after)));
    record(&mut tx, caller, meta, &after, event).await?;
    tx.commit().await?;
    Ok(after)
}

/// A ready item that stays in the code: off, and not in the list. What was set about it goes, as with a deleted item; its
/// description stays for [`restore`]. The id of its row.
async fn take_off_the_list(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    item: &PayItem,
) -> Result<Uuid, AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let query = match item.kind.entry() {
        None => sqlx::query_scalar(
            "INSERT INTO payroll_allowances AS a (tenant_id, code, name_ar, name_en, stopped_at, removed_at, \
             created_by_membership_id) VALUES ($1, $2, $3, $4, now(), now(), $5) \
             ON CONFLICT (tenant_id, code) DO UPDATE SET stopped_at = COALESCE(a.stopped_at, now()), removed_at = now() \
             RETURNING id",
        )
        .bind(tenant)
        .bind(&item.code)
        .bind(&item.name_ar)
        .bind(&item.name_en),
        Some(kind) => sqlx::query_scalar(
            "INSERT INTO payroll_ready_entry_types AS t (tenant_id, code, kind, stopped_at, removed_at, \
             created_by_membership_id) VALUES ($1, $2, $3, now(), now(), $4) \
             ON CONFLICT (tenant_id, kind, code) DO UPDATE SET stopped_at = COALESCE(t.stopped_at, now()), removed_at = now() \
             RETURNING id",
        )
        .bind(tenant)
        .bind(&item.code)
        .bind(kind.db_value()),
    };
    let id = query
        .bind(caller.principal.membership_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(query_failed("take a ready item off the list"))?;
    // A pay group that had switched it on would go on offering it.
    sqlx::query(
        "DELETE FROM payroll_item_settings WHERE tenant_id = $1 AND item_kind = $2 AND item_code = $3",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(item.kind.as_db())
    .bind(&item.code)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("forget the settings of a ready item"))?;
    Ok(id)
}

/// Deletes an item of the company; the id it had.
async fn delete_own(tx: &mut TenantTx, item: &PayItem) -> Result<Uuid, AppError> {
    let id = id_of(tx, item).await?;
    let query = match item.kind {
        PayItemKind::Allowance => {
            sqlx::query("DELETE FROM payroll_allowances WHERE tenant_id = $1 AND code = $2")
        }
        _ => sqlx::query("DELETE FROM payroll_entry_names WHERE tenant_id = $1 AND code = $2"),
    };
    query
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(&item.code)
        .execute(&mut **tx)
        .await
        .map_err(|error| {
            // The database's own word on it: used meanwhile, or another name was joined into this one.
            let held = error
                .as_database_error()
                .is_some_and(|e| e.code().as_deref() == Some("23503"));
            if held {
                used(item, Uses::default())
            } else {
                query_failed("delete pay item")(error)
            }
        })?;
    Ok(id)
}

// --- changes -------------------------------------------------------------------------------------

async fn begin_change(module: &Payroll, caller: &Caller<'_>) -> Result<TenantTx, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, COMPONENT_MANAGE).await?;
    Ok(tx)
}

/// The item as it stands, held with every open run until this transaction ends: no entry is added and nothing is
/// calculated or written into a salary meanwhile.
async fn hold(
    module: &Payroll,
    tx: &mut TenantTx,
    kind: PayItemKind,
    code: &str,
    expected_version: i32,
) -> Result<PayItem, AppError> {
    hold_allowance_codes(tx).await?;
    lock_open_runs(tx).await?;
    hold_housing(tx, kind, code).await?;
    if kind != PayItemKind::Allowance {
        lock_names(tx, &[code]).await?;
    }
    let item = item(module, tx, kind, code).await?;
    // BASIC takes no change at all, so that is said before the version.
    if item.source == PayItemSource::Contract && !takes_description(&item) {
        return Err(contract_item());
    }
    if item.joined_into.is_some() {
        return Err(is_joined("code"));
    }
    if item.version != expected_version {
        return Err(conflict(
            "Somebody else changed this item. Read it again.",
            "expected_version",
            "STALE_VERSION",
        ));
    }
    Ok(item)
}

/// The switch of housing, always after the open runs. Who writes a contract holds its person and waits for this lock, and a
/// calculation that holds a run waits for the person: the other way round the three would wait for each other.
pub(crate) async fn hold_housing(
    tx: &mut TenantTx,
    kind: PayItemKind,
    code: &str,
) -> Result<(), AppError> {
    if kind == PayItemKind::Allowance && code == HOUSING {
        people::housing_item::hold(tx).await?;
    }
    Ok(())
}

fn contract_item() -> AppError {
    conflict(
        "This allowance belongs to the contract and is changed there.",
        "code",
        "CONTRACT_ITEM",
    )
}

/// Housing and the other allowances of the contract: nothing but their description is changed here, and the switch of housing.
fn takes_description(item: &PayItem) -> bool {
    item.source == PayItemSource::Contract && DESCRIBED.contains(&item.code.as_str())
}

/// Nothing but the description differs, and for housing its switch. What a page sends that saves every field may be sent along.
fn only_describes(item: &PayItem, patch: &PayItemPatch) -> bool {
    let same = |sent: &Option<String>, has: Option<&str>| {
        sent.as_deref()
            .is_none_or(|sent| clean(sent) == clean(has.unwrap_or_default()))
    };
    same(&patch.name_ar, Some(&item.name_ar))
        && same(&patch.name_en, item.name_en.as_deref())
        && (patch.stopped != Some(true) || item.code == HOUSING)
        && patch.legal_basis.is_none()
        && patch.legal_basis_note.is_none()
}

/// The company's description of housing or the other allowances (0134) and the switch of housing (0162), on its setting: they have
/// no row of their own. On is not stored.
async fn change_contract_item(
    tx: &mut TenantTx,
    before: &PayItem,
    wanted: &Wanted,
) -> Result<bool, AppError> {
    if !wanted.differs {
        return Ok(false);
    }
    sqlx::query(
        "INSERT INTO payroll_item_settings AS s (tenant_id, item_kind, item_code, description, enabled, switched_at) \
         VALUES ($1, $2, $3, $4, CASE WHEN $5 THEN false END, CASE WHEN $5 THEN now() END) \
         ON CONFLICT ON CONSTRAINT payroll_item_settings_scope DO UPDATE SET description = EXCLUDED.description, \
             enabled = EXCLUDED.enabled, \
             switched_at = CASE WHEN s.enabled IS DISTINCT FROM EXCLUDED.enabled THEN now() ELSE s.switched_at END",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(before.kind.as_db())
    .bind(&before.code)
    .bind(&wanted.description)
    .bind(wanted.stopped)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("change an item of the contract"))?;
    Ok(true)
}

/// The state and the description after a change.
struct Wanted {
    description: Option<String>,
    stopped: bool,
    /// One of the two differs.
    differs: bool,
}

impl Wanted {
    fn of(before: &PayItem, patch: &PayItemPatch) -> Result<Self, AppError> {
        let description = match patch.description.as_deref() {
            Some(text) => text_of(Some(text), "description", MAX_DESCRIPTION)?,
            None => before.description.clone(),
        };
        let was = before.stopped_at.is_some();
        let stopped = patch.stopped.unwrap_or(was);
        Ok(Wanted {
            differs: description != before.description || stopped != was,
            description,
            stopped,
        })
    }
}

/// 409 [`IN_OPEN_RUN`] while an open run that the switch of the company, or of one pay group, reaches has an amount of the item.
pub(crate) async fn refuse_in_open_run(
    tx: &mut TenantTx,
    item: &PayItem,
    pay_group_id: Option<Uuid>,
) -> Result<(), AppError> {
    let reached = crate::entry_switches::reached(tx, item, pay_group_id).await?;
    if reached.is_empty() {
        return Ok(());
    }
    let mut error = conflict(
        "A run that was not sent yet has an amount of this item. Take it out there, or wait until the run is sent.",
        "stopped",
        IN_OPEN_RUN,
    );
    error.details.extend(
        item.open_runs
            .iter()
            .filter(|run| reached.contains(&run.run_id))
            .map(|run| field_error(format!("open_run:{}", run.run_id), &run.month)),
    );
    Err(error)
}

/// 409 [`SWITCH_LOCKED`] for an item that is on and cannot be taken out of use. `field`: what the caller tried.
pub(crate) fn refuse_locked(lock: Option<SwitchLock>, field: &str) -> Result<(), AppError> {
    match lock {
        None => Ok(()),
        Some(SwitchLock::NotFilled) => Err(conflict(
            "The page that fills this item is not there yet, so it cannot be switched off.",
            field,
            SWITCH_LOCKED,
        )),
    }
}

/// 409 [`IN_CONTRACTS`] while anybody has housing in his contract, today or from a later day on.
async fn refuse_in_contracts(tx: &mut TenantTx) -> Result<(), AppError> {
    let people = people::housing_item::people_with_housing(tx).await?;
    if people == 0 {
        return Ok(());
    }
    let mut error = conflict(
        "There are employees with a housing allowance in their contract. Take it out there first.",
        "stopped",
        IN_CONTRACTS,
    );
    let count = field_error("employee_count", &people.to_string());
    error.details.push(count);
    Err(error)
}

/// Writes an allowance; false when nothing differs.
async fn change_allowance(
    module: &Payroll,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    before: &PayItem,
    wanted: &Wanted,
    patch: &PayItemPatch,
) -> Result<bool, AppError> {
    if patch.legal_basis.is_some() || patch.legal_basis_note.is_some() {
        return Err(invalid("legal_basis", "NOT_ALLOWED"));
    }
    let (mut name_ar, mut name_en) = (before.name_ar.clone(), before.name_en.clone());
    if before.source == PayItemSource::Ready {
        // The names it has may come along, also those a company gave it before they were locked.
        let has = |sent: &Option<String>, name: Option<&str>| {
            sent.as_deref()
                .is_none_or(|sent| clean(sent) == clean(name.unwrap_or_default()))
        };
        if !has(&patch.name_ar, Some(&before.name_ar))
            || !has(&patch.name_en, before.name_en.as_deref())
        {
            return Err(invalid("name_ar", "NOT_ALLOWED"));
        }
    } else if patch.name_ar.is_some() || patch.name_en.is_some() {
        let ar = patch.name_ar.as_deref().unwrap_or(&before.name_ar);
        let en = patch.name_en.as_deref().or(before.name_en.as_deref());
        (name_ar, name_en) = allowance_names(ar, en)?;
    }
    let renamed = name_ar != before.name_ar || name_en != before.name_en;
    if !renamed && !wanted.differs {
        return Ok(false);
    }
    if name_ar != before.name_ar {
        let items = every_item_of(module, tx, PayItemKind::Allowance).await?;
        refuse_taken(&items, Some(&before.code), &name_ar)?;
    }
    sqlx::query(
        "INSERT INTO payroll_allowances AS a (tenant_id, code, name_ar, name_en, description, stopped_at, \
         created_by_membership_id) VALUES ($1, $2, $3, $4, $5, CASE WHEN $6 THEN now() END, $7) \
         ON CONFLICT (tenant_id, code) DO UPDATE SET \
             name_ar = EXCLUDED.name_ar, name_en = EXCLUDED.name_en, description = EXCLUDED.description, \
             stopped_at = CASE WHEN $6 THEN COALESCE(a.stopped_at, now()) END, \
             removed_at = CASE WHEN $6 AND a.stopped_at IS NOT NULL THEN a.removed_at END",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&before.code)
    .bind(&name_ar)
    .bind(&name_en)
    .bind(&wanted.description)
    .bind(wanted.stopped)
    .bind(caller.principal.membership_id)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("write allowance"))?;
    if renamed {
        let runs: Vec<Uuid> = before.open_runs.iter().map(|run| run.run_id).collect();
        sqlx::query(
            "UPDATE payroll_runs SET needs_recalculation = true \
             WHERE tenant_id = $1 AND id = ANY($2) AND status = 'CALCULATED' AND NOT needs_recalculation",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(&runs)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("mark runs for recalculation"))?;
    }
    Ok(true)
}

/// Writes the state and the description of a ready type; false when neither differs.
async fn change_ready_type(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    before: &PayItem,
    wanted: &Wanted,
) -> Result<bool, AppError> {
    if !wanted.differs {
        return Ok(false);
    }
    sqlx::query(
        "INSERT INTO payroll_ready_entry_types AS t (tenant_id, kind, code, description, stopped_at, \
         created_by_membership_id) VALUES ($1, $2, $3, $4, CASE WHEN $5 THEN now() END, $6) \
         ON CONFLICT (tenant_id, kind, code) DO UPDATE SET description = EXCLUDED.description, \
             stopped_at = CASE WHEN $5 THEN COALESCE(t.stopped_at, now()) END, \
             removed_at = CASE WHEN $5 AND t.stopped_at IS NOT NULL THEN t.removed_at END",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(before.kind.entry().map(EntryKind::db_value))
    .bind(&before.code)
    .bind(&wanted.description)
    .bind(wanted.stopped)
    .bind(caller.principal.membership_id)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("write ready type"))?;
    Ok(true)
}

/// Writes a name of the company by the rules of [`crate::company_names`]; false when nothing differs.
async fn change_name(
    tx: &mut TenantTx,
    before: &PayItem,
    wanted: &Wanted,
    patch: &PayItemPatch,
) -> Result<bool, AppError> {
    let name = company_names::one(tx, &before.code)
        .await?
        .ok_or_else(AppError::internal)?;
    let of_name = CompanyEntryNamePatch {
        name_ar: patch.name_ar.clone(),
        name_en: patch.name_en.clone(),
        stopped: patch.stopped,
        legal_basis: patch.legal_basis.map(Some),
        legal_basis_note: patch.legal_basis_note.clone(),
    };
    let written = company_names::change_in(tx, &name, &of_name).await?;
    if wanted.description != before.description {
        sqlx::query(
            "UPDATE payroll_entry_names SET description = $3 WHERE tenant_id = $1 AND code = $2",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(&before.code)
        .bind(&wanted.description)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("describe a pay item"))?;
        return Ok(true);
    }
    Ok(written.is_some())
}

// --- checks --------------------------------------------------------------------------------------

/// Trimmed, `None` when nothing is left.
pub(crate) fn text_of(
    text: Option<&str>,
    field: &str,
    most: usize,
) -> Result<Option<String>, AppError> {
    let text = text.map(str::trim).unwrap_or_default();
    if text.chars().count() > most {
        return Err(invalid(field, "TOO_LONG"));
    }
    // PostgreSQL stores no NUL character.
    if text.contains('\0') {
        return Err(invalid(field, "INVALID_VALUE"));
    }
    Ok((!text.is_empty()).then(|| text.to_owned()))
}

/// The names of an allowance as they are stored.
fn allowance_names(
    name_ar: &str,
    name_en: Option<&str>,
) -> Result<(String, Option<String>), AppError> {
    let name_ar = clean(name_ar);
    let name_en = name_en.map(clean).filter(|name| !name.is_empty());
    let mut problems = Vec::new();
    if name_ar.is_empty() {
        problems.push(field_error("name_ar", "REQUIRED"));
    }
    for (field, name) in [("name_ar", Some(&name_ar)), ("name_en", name_en.as_ref())] {
        let Some(name) = name.filter(|name| !name.is_empty()) else {
            continue;
        };
        let problem = if name.chars().count() > 100 {
            Some("TOO_LONG")
        } else if !match_key(name).chars().any(char::is_alphanumeric) {
            Some("INVALID_VALUE")
        } else {
            name_problem(name)
        };
        problems.extend(problem.map(|code| field_error(field, code)));
    }
    if problems.is_empty() {
        Ok((name_ar, name_en))
    } else {
        Err(AppError::validation(problems))
    }
}

fn name_taken() -> AppError {
    conflict(
        "The company already has this name; it may be switched off.",
        "name_ar",
        "NAME_TAKEN",
    )
}

/// 409 LISTED_NAME, and which item to put back when the company took the one with this name off its list.
fn listed_name(removed: Option<&PayItem>) -> AppError {
    let mut error = conflict(
        "This is the name of a type every company has.",
        "name_ar",
        "LISTED_NAME",
    );
    let removed = removed.map(|item| field_error("removed_item", &item.code));
    error.details.extend(removed);
    error
}

/// Who and what used an item, ever.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, sqlx::FromRow)]
struct Uses {
    employees: i64,
    runs: i64,
}

impl Uses {
    /// Entries of every run, the allowances written for employees (ended and later ones too), the salary changes that took one
    /// away, and the lines of payslips: what is gone from the first three can still stand on a payslip.
    async fn of(tx: &mut TenantTx, item: &PayItem) -> Result<Self, AppError> {
        sqlx::query_as(
            "WITH used AS ( \
               SELECT employee_id, run_id FROM payroll_run_entries WHERE tenant_id = $1 AND code = $2 AND kind = $3 \
               UNION SELECT employee_id, NULL::uuid FROM payroll_pay_components \
                 WHERE tenant_id = $1 AND code = $2 AND $3::text IS NULL \
               UNION SELECT c.employee_id, NULL::uuid FROM contract_pay_changes p \
                 JOIN contracts c ON c.tenant_id = p.tenant_id AND c.id = p.contract_id \
                 WHERE p.tenant_id = $1 AND p.ended_allowances ? $2 AND $3::text IS NULL \
               UNION SELECT employee_id, run_id FROM payroll_payslips \
                 WHERE tenant_id = $1 AND lines @> jsonb_build_array(jsonb_build_object('code', $2::text))) \
             SELECT count(DISTINCT employee_id) AS employees, count(DISTINCT run_id) AS runs FROM used",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(&item.code)
        .bind(item.kind.entry().map(EntryKind::db_value))
        .fetch_one(&mut **tx)
        .await
        .map_err(query_failed("count the uses of a pay item"))
    }
}

/// See [`ITEM_USED`].
fn used(item: &PayItem, uses: Uses) -> AppError {
    let mut error = conflict(
        "This item was used. Switch it off instead of deleting it.",
        "code",
        ITEM_USED,
    );
    for (field, count) in [("employee_count", uses.employees), ("run_count", uses.runs)] {
        if count > 0 {
            error.details.push(field_error(field, &count.to_string()));
        }
    }
    if item.stopped_at.is_none() {
        error.details.push(field_error("instead", SWITCH_OFF));
    }
    error
}

/// 409 when another allowance than `own` has this name, with or without the Arabic article.
fn refuse_taken(items: &[PayItem], own: Option<&str>, name_ar: &str) -> Result<(), AppError> {
    let taken = items.iter().find(|item| {
        Some(item.code.as_str()) != own && is_same_allowance(&item.code, &item.name_ar, name_ar)
    });
    match taken {
        None => Ok(()),
        Some(item) if item.removed => Err(listed_name(Some(item))),
        Some(_) => Err(name_taken()),
    }
}

// --- audit ---------------------------------------------------------------------------------------

/// What the audit keeps of an item. HR's note is left out: free text about what allows a deduction.
fn shown(item: &PayItem) -> Value {
    json!({
        "kind": item.kind, "code": item.code, "name_ar": item.name_ar, "name_en": item.name_en,
        "description": item.description, "stopped": item.stopped_at.is_some(), "legal_basis": item.legal_basis,
    })
}

type Event = (Action, Option<Value>, Option<Value>);

async fn record(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    item: &PayItem,
    event: Event,
) -> Result<(), AppError> {
    let id = id_of(tx, item).await?;
    write_audit(tx, caller, meta, id, event).await
}

async fn write_audit(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    (action, before, after): Event,
) -> Result<(), AppError> {
    audit::record(
        tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action,
            entity_type: "payroll_pay_item",
            entity_id: Some(id),
            before,
            after,
        },
    )
    .await?;
    Ok(())
}

/// The id of the item's row.
async fn id_of(tx: &mut TenantTx, item: &PayItem) -> Result<Uuid, AppError> {
    let query = match (item.kind, item.source) {
        (PayItemKind::Allowance, PayItemSource::Contract) => sqlx::query_scalar(
            "SELECT id FROM payroll_item_settings WHERE tenant_id = $1 AND item_kind = 'ALLOWANCE' AND item_code = $2 \
             AND pay_group_id IS NULL AND $3::text IS NULL",
        ),
        (PayItemKind::Allowance, _) => sqlx::query_scalar(
            "SELECT id FROM payroll_allowances WHERE tenant_id = $1 AND code = $2 AND $3::text IS NULL",
        ),
        (_, PayItemSource::Ready) => sqlx::query_scalar(
            "SELECT id FROM payroll_ready_entry_types WHERE tenant_id = $1 AND code = $2 AND kind = $3",
        ),
        _ => sqlx::query_scalar(
            "SELECT id FROM payroll_entry_names WHERE tenant_id = $1 AND code = $2 AND kind = $3",
        ),
    };
    query
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(&item.code)
        .bind(item.kind.entry().map(EntryKind::db_value))
        .fetch_one(&mut **tx)
        .await
        .map_err(query_failed("find the id of a pay item"))
}

// --- reading -------------------------------------------------------------------------------------

pub(crate) async fn item(
    module: &Payroll,
    tx: &mut TenantTx,
    kind: PayItemKind,
    code: &str,
) -> Result<PayItem, AppError> {
    items_of(module, tx, kind)
        .await?
        .into_iter()
        .find(|item| item.code == code)
        .ok_or_else(AppError::not_found)
}

/// The items a new entry or a new allowance can have today: neither switched off nor joined into another one. No permission
/// check: the caller checks its own.
pub(crate) async fn in_use(module: &Payroll, tx: &mut TenantTx) -> Result<Vec<PayItem>, AppError> {
    let mut items = Vec::new();
    for kind in PayItemKind::ALL {
        items.extend(items_of(module, tx, kind).await?);
    }
    items.retain(|item| item.stopped_at.is_none() && item.joined_into.is_none());
    Ok(items)
}

/// The items in the company's list, switched off or not.
pub(crate) async fn items_of(
    module: &Payroll,
    tx: &mut TenantTx,
    kind: PayItemKind,
) -> Result<Vec<PayItem>, AppError> {
    let mut items = every_item_of(module, tx, kind).await?;
    items.retain(|item| !item.removed);
    Ok(items)
}

/// [`items_of`] and the ready items the company took off its list.
async fn every_item_of(
    module: &Payroll,
    tx: &mut TenantTx,
    kind: PayItemKind,
) -> Result<Vec<PayItem>, AppError> {
    let mut open = open_use(tx, kind).await?;
    let mut items = match kind.entry() {
        None => allowances(tx, module.today()).await?,
        Some(entry) => {
            let mut items = ready_types(tx, kind, entry).await?;
            items.extend(company_items(tx, kind, entry).await?);
            items
        }
    };
    for item in &mut items {
        if let Some(runs) = open.remove(&(kind, item.code.clone())) {
            item.open_runs = runs;
        }
        item.switch_lock = SwitchLock::of(kind, &item.code, item.stopped_at.is_none());
    }
    Ok(items)
}

/// An item of the ready list, named like its code.
#[cfg(test)]
pub(crate) fn ready_for_tests(kind: PayItemKind, code: &str) -> PayItem {
    blank(kind, PayItemSource::Ready, code, code)
}

fn blank(kind: PayItemKind, source: PayItemSource, code: &str, name_ar: &str) -> PayItem {
    let section = match (kind, source) {
        (PayItemKind::Addition | PayItemKind::Deduction, _) => PayItemSection::Variable,
        (_, PayItemSource::Company) => PayItemSection::Remaining,
        _ if code == "OTHER" => PayItemSection::Remaining,
        _ if components::ready_allowance(code).is_some_and(|ready| !ready.fixed) => {
            PayItemSection::Remaining
        }
        _ => PayItemSection::Fixed,
    };
    let about = match components::ready_allowance(code) {
        Some(ready) if kind == PayItemKind::Allowance => Some((ready.about_ar, ready.about_en)),
        None if kind == PayItemKind::Allowance && code == HOUSING => Some(ABOUT_HOUSING),
        None if kind == PayItemKind::Allowance && code == "OTHER" => Some(ABOUT_OTHER),
        None if kind != PayItemKind::Allowance && source == PayItemSource::Ready => {
            entry_names::about_type(code)
        }
        _ => None,
    };
    PayItem {
        kind,
        code: code.to_owned(),
        source,
        section,
        name_ar: name_ar.to_owned(),
        name_en: None,
        description: None,
        ready_description_ar: about.map(|(ar, _)| ar.to_owned()),
        ready_description_en: about.map(|(_, en)| en.to_owned()),
        calculation: PayItemCalculation::FixedAmount,
        stopped_at: None,
        switch_lock: None,
        removed: false,
        version: 0,
        use_count: 0,
        employee_count: None,
        last_month: None,
        open_runs: Vec::new(),
        joined_into: None,
        legal_basis: None,
        legal_basis_note: None,
        also_taken_by_system: kind
            .entry()
            .and_then(|kind| taken_by_system(kind, code, None, None)),
        pay_group_setting: None,
    }
}

#[derive(sqlx::FromRow)]
struct AllowanceRow {
    code: String,
    name_ar: String,
    name_en: Option<String>,
    description: Option<String>,
    stopped_at: Option<DateTime<Utc>>,
    removed_at: Option<DateTime<Utc>>,
    version: i32,
    use_count: i64,
    employee_count: i64,
}

/// The order of the fixed allowances.
const FIRST_ITEMS: [&str; 4] = ["BASIC", "TRANSPORT", HOUSING, "COMMISSION_ALLOWANCE"];

/// Since when an item that starts off is off: since the company has payroll. Now, before its first pay group.
async fn since_the_start(tx: &mut TenantTx) -> Result<Timestamp, AppError> {
    sqlx::query_scalar(
        "SELECT COALESCE(min(created_at), now()) FROM payroll_pay_groups WHERE tenant_id = $1",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_one(&mut **tx)
    .await
    .map(Timestamp::from_datetime)
    .map_err(query_failed("read since when payroll is there"))
}

/// (code, description, version, since when it is off) of the company's setting of each of [`DESCRIBED`].
async fn contract_settings(
    tx: &mut TenantTx,
) -> Result<Vec<(String, Option<String>, i32, Option<DateTime<Utc>>)>, AppError> {
    sqlx::query_as(
        "SELECT item_code, description, version, \
                CASE WHEN NOT enabled THEN COALESCE(switched_at, updated_at) END FROM payroll_item_settings \
         WHERE tenant_id = $1 AND item_kind = 'ALLOWANCE' AND item_code = ANY($2) AND pay_group_id IS NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&DESCRIBED[..])
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the descriptions of contract items"))
}

/// An allowance as a module above chooses it, those of the contract (HOUSING, OTHER) among them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnownAllowance {
    pub code: String,
    pub name_ar: String,
    pub name_en: Option<String>,
    /// Not switched off.
    pub in_use: bool,
    /// Somebody has it today or from a later day on; also one that is off. Those of the contract are not counted: true.
    pub held: bool,
}

/// Every allowance of the company, without the basic salary. No permission check: for a module above that made its own.
pub async fn known_allowances(
    tx: &mut TenantTx,
    today: NaiveDate,
) -> Result<Vec<KnownAllowance>, AppError> {
    Ok(allowances(tx, today)
        .await?
        .into_iter()
        .filter(|item| item.code != "BASIC")
        .map(|item| KnownAllowance {
            in_use: item.stopped_at.is_none(),
            held: item.employee_count.is_none_or(|count| count > 0),
            code: item.code,
            name_ar: item.name_ar,
            name_en: item.name_en,
        })
        .collect())
}

async fn allowances(tx: &mut TenantTx, today: NaiveDate) -> Result<Vec<PayItem>, AppError> {
    let rows: Vec<AllowanceRow> = sqlx::query_as(
        "SELECT a.code, a.name_ar, a.name_en, a.description, a.stopped_at, a.removed_at, a.version, \
                count(c.id) AS use_count, \
                count(DISTINCT c.employee_id) FILTER (WHERE c.effective_to IS NULL OR c.effective_to >= $2) \
                    AS employee_count \
         FROM payroll_allowances a \
         LEFT JOIN payroll_pay_components c ON c.tenant_id = a.tenant_id AND c.code = a.code \
         WHERE a.tenant_id = $1 GROUP BY a.id ORDER BY a.name_ar, a.code",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(today)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list allowances"))?;
    let kind = PayItemKind::Allowance;
    let mut items: Vec<PayItem> = CONTRACT_ITEMS
        .iter()
        .filter_map(|code| label(code).map(|names| (code, names)))
        .map(|(code, (ar, en))| PayItem {
            name_en: Some(en.to_owned()),
            ..blank(kind, PayItemSource::Contract, code, ar)
        })
        .collect();
    let is_ready = |code: &str| components::ready_allowance(code).is_some();
    let (stored_ready, own): (Vec<_>, Vec<_>) =
        rows.into_iter().partition(|row| is_ready(&row.code));
    let to_item = |row: AllowanceRow, source| PayItem {
        name_en: row.name_en,
        description: row.description,
        // An amount written for somebody puts it back among those that are off: it is in use.
        removed: row.removed_at.is_some()
            && row.stopped_at.is_some()
            && source == PayItemSource::Ready
            && row.use_count == 0,
        stopped_at: row.stopped_at.map(Timestamp::from_datetime),
        version: row.version,
        use_count: row.use_count,
        employee_count: Some(row.employee_count),
        ..blank(kind, source, &row.code, &row.name_ar)
    };
    let mut stored: BTreeMap<String, AllowanceRow> = stored_ready
        .into_iter()
        .map(|row| (row.code.clone(), row))
        .collect();
    for ready in &READY_ALLOWANCES {
        if let Some(row) = stored.remove(ready.code) {
            items.push(to_item(row, PayItemSource::Ready));
        } else if !own
            .iter()
            .any(|row| ready.is_own_item(&row.code, &row.name_ar))
        {
            // Not touched yet. A company that has the same allowance under a code of its own has that one instead.
            items.push(PayItem {
                name_en: Some(ready.name_en.to_owned()),
                employee_count: Some(0),
                stopped_at: if ready.starts_off {
                    Some(since_the_start(tx).await?)
                } else {
                    None
                },
                ..blank(kind, PayItemSource::Ready, ready.code, ready.name_ar)
            });
        }
    }
    items.extend(
        own.into_iter()
            .map(|row| to_item(row, PayItemSource::Company)),
    );
    for (code, description, version, off) in contract_settings(tx).await? {
        if let Some(item) = items.iter_mut().find(|item| item.code == code) {
            item.stopped_at = off.map(Timestamp::from_datetime);
            item.description = description;
            item.version = version;
        }
    }
    // As the first card of the page shows them.
    items.sort_by_key(|item| {
        FIRST_ITEMS
            .iter()
            .position(|code| *code == item.code)
            .unwrap_or(FIRST_ITEMS.len())
    });
    // A ready allowance nobody touched has no row, and may have a formula.
    let stated = item_rules::stated(tx).await?;
    for item in &mut items {
        let by_formula = match stated.get(&(None, item.code.clone())) {
            Some(formula) => formula.is_some(),
            None => item_rules::built_in(&item.code).is_some(),
        };
        if by_formula {
            item.calculation = PayItemCalculation::Formula;
        }
    }
    Ok(items)
}

/// Code, description, since when it is off and off the list, version, entries, newest month.
type ReadyRow = (
    String,
    Option<String>,
    Option<DateTime<Utc>>,
    Option<DateTime<Utc>>,
    Option<i32>,
    i64,
    Option<NaiveDate>,
);

async fn ready_types(
    tx: &mut TenantTx,
    kind: PayItemKind,
    entry: EntryKind,
) -> Result<Vec<PayItem>, AppError> {
    let codes: Vec<&str> = listed(entry).to_vec();
    let rows: Vec<ReadyRow> = sqlx::query_as(
        "SELECT l.code, t.description, t.stopped_at, t.removed_at, t.version, count(e.id), max(r.period_start) \
         FROM UNNEST($3::text[]) AS l (code) \
         LEFT JOIN payroll_ready_entry_types t ON t.tenant_id = $1 AND t.kind = $2 AND t.code = l.code \
         LEFT JOIN payroll_run_entries e ON e.tenant_id = $1 AND e.kind = $2 AND e.code = l.code \
         LEFT JOIN payroll_runs r ON r.tenant_id = e.tenant_id AND r.id = e.run_id \
         GROUP BY l.code, t.id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(entry.db_value())
    .bind(&codes)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list ready types"))?;
    let mut rows: BTreeMap<String, ReadyRow> =
        rows.into_iter().map(|row| (row.0.clone(), row)).collect();
    let own_instead = entry_names::own_instead(tx).await?;
    Ok(codes
        .into_iter()
        .filter_map(|code| {
            let (ar, en) = label(code)?;
            let (_, description, stopped_at, removed_at, version, use_count, last) =
                rows.remove(code)?;
            // Not touched yet, and the company has the same addition under a name of its own.
            if version.is_none() && use_count == 0 && own_instead.contains(code) {
                return None;
            }
            Some(PayItem {
                name_en: Some(en.to_owned()),
                description,
                removed: removed_at.is_some() && stopped_at.is_some() && use_count == 0,
                stopped_at: stopped_at.map(Timestamp::from_datetime),
                version: version.unwrap_or(0),
                use_count,
                last_month: last.map(month_text),
                ..blank(kind, PayItemSource::Ready, code, ar)
            })
        })
        .collect())
}

#[derive(sqlx::FromRow)]
struct NameRow {
    code: String,
    name_ar: String,
    name_en: Option<String>,
    description: Option<String>,
    stopped_at: Option<DateTime<Utc>>,
    version: i32,
    joined_into: Option<String>,
    legal_basis: Option<String>,
    legal_basis_note: Option<String>,
    use_count: i64,
    last_month: Option<NaiveDate>,
}

async fn company_items(
    tx: &mut TenantTx,
    kind: PayItemKind,
    entry: EntryKind,
) -> Result<Vec<PayItem>, AppError> {
    let rows: Vec<NameRow> = sqlx::query_as(
        "SELECT n.code, n.name_ar, n.name_en, n.description, n.stopped_at, n.version, n.joined_into, n.legal_basis, \
                n.legal_basis_note, count(e.id) AS use_count, max(r.period_start) AS last_month \
         FROM payroll_entry_names n \
         LEFT JOIN payroll_run_entries e ON e.tenant_id = n.tenant_id AND e.code = n.code \
         LEFT JOIN payroll_runs r ON r.tenant_id = e.tenant_id AND r.id = e.run_id \
         WHERE n.tenant_id = $1 AND n.kind = $2 GROUP BY n.id ORDER BY n.name_ar, n.id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(entry.db_value())
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list the company's additions and deductions"))?;
    rows.into_iter()
        .map(|row| {
            let legal_basis = row
                .legal_basis
                .map(|basis| DeductionBasis::from_db(&basis).ok_or_else(AppError::internal))
                .transpose()?;
            let warning =
                taken_by_system(entry, &row.code, Some(&row.name_ar), row.name_en.as_deref());
            Ok(PayItem {
                also_taken_by_system: warning,
                name_en: row.name_en,
                description: row.description,
                stopped_at: row.stopped_at.map(Timestamp::from_datetime),
                version: row.version,
                use_count: row.use_count,
                last_month: row.last_month.map(month_text),
                joined_into: row.joined_into,
                legal_basis,
                legal_basis_note: row.legal_basis_note,
                ..blank(kind, PayItemSource::Company, &row.code, &row.name_ar)
            })
        })
        .collect()
}

/// The runs that are not sent yet and have an amount of an item of this kind, by month: an entry in them, or an allowance
/// the run pays when it is calculated now. Trial runs pay nobody and are left out. One query says the runs and their pay groups:
/// another person may open or delete a run meanwhile.
async fn open_use(tx: &mut TenantTx, kind: PayItemKind) -> Result<OpenUse, AppError> {
    let mut found = OpenUse::new();
    if let Some(entry) = kind.entry() {
        let rows: Vec<EntryUse> = sqlx::query_as(
            "SELECT e.code, r.id, r.period_start, r.status, count(DISTINCT e.employee_id), g.id, g.name_ar, g.name_en \
             FROM payroll_runs r JOIN ( \
                 SELECT run_id, employee_id, kind, code FROM payroll_run_entries WHERE tenant_id = $1 \
                 UNION ALL SELECT pay_run_id, employee_id, 'ADDITION', $3::text FROM payroll_trips \
                   WHERE tenant_id = $1 AND pay_run_id IS NOT NULL \
                 UNION ALL SELECT pay_run_id, employee_id, 'ADDITION', $4::text FROM payroll_ticket_requests \
                   WHERE tenant_id = $1 AND pay_run_id IS NOT NULL) e ON e.run_id = r.id \
             JOIN payroll_pay_groups g ON g.tenant_id = r.tenant_id AND g.id = r.pay_group_id \
             WHERE r.tenant_id = $1 AND r.status IN ('DRAFT', 'CALCULATED') AND e.kind = $2 \
             GROUP BY e.code, r.id, g.id ORDER BY r.period_start, r.id",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(entry.db_value())
        .bind(BUSINESS_TRIP)
        .bind(FLIGHT_TICKET)
        .fetch_all(&mut **tx)
        .await
        .map_err(query_failed("read pay items of open runs"))?;
        for (
            code,
            run_id,
            start,
            status,
            employee_count,
            pay_group_id,
            pay_group_name_ar,
            pay_group_name_en,
        ) in rows
        {
            found.entry((kind, code)).or_default().push(PayItemOpenRun {
                pay_group_id,
                pay_group_name_ar,
                pay_group_name_en,
                run_id,
                month: month_text(start),
                status: RunStatus::from_db(&status).ok_or_else(AppError::internal)?,
                employee_count,
            });
        }
        return Ok(found);
    }
    let runs: Vec<(Uuid, Uuid, String, Option<String>)> = sqlx::query_as(
        "SELECT r.id, g.id, g.name_ar, g.name_en FROM payroll_runs r \
         JOIN payroll_pay_groups g ON g.tenant_id = r.tenant_id AND g.id = r.pay_group_id \
         WHERE r.tenant_id = $1 AND r.status IN ('DRAFT', 'CALCULATED') AND NOT r.is_trial \
         ORDER BY r.period_start, r.id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list open runs"))?;
    for (id, pay_group_id, pay_group_name_ar, pay_group_name_en) in runs {
        // Deleted since the list was read: it pays nothing.
        let Some(run) = load(tx, id).await? else {
            continue;
        };
        let crew = crate::pay_groups::crew(tx, &run, None).await?;
        let days = components::last_paid_days(&crew, run.period_end.as_naive());
        let mut people: BTreeMap<String, i64> = BTreeMap::new();
        for paid in components::recurring_on(tx, &days).await?.into_values() {
            let codes: std::collections::BTreeSet<String> =
                paid.into_iter().map(|(code, _)| code).collect();
            for code in codes {
                *people.entry(code).or_default() += 1;
            }
        }
        for (code, employee_count) in people {
            found.entry((kind, code)).or_default().push(PayItemOpenRun {
                pay_group_id,
                pay_group_name_ar: pay_group_name_ar.clone(),
                pay_group_name_en: pay_group_name_en.clone(),
                run_id: run.id,
                month: run.month.clone(),
                status: run.status,
                employee_count,
            });
        }
    }
    Ok(found)
}
