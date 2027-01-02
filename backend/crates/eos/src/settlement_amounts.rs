//! What a person puts into a draft settlement by hand (T-0290 S-G, migration 0158): additions and deductions, and another amount
//! for the award or the leave balance.
//!
//! - **Only a DRAFT** (409 NOT_DRAFT; triggers too). Every change recalculates the settlement in the same transaction, so its net is
//!   never older than its parts. Once sent nothing of it changes.
//! - **Additions and deductions** are items of the payroll list that the pay group of the person's last month uses. They are paid with
//!   the settlement and with nothing else: no run, no social insurance, no wage of the award. [`ENTRY_IN_OPEN_RUN`] warns when an
//!   open run has the same item for him.
//! - **The payout way** of an addition starts as the one of its item and HR may choose the other one (migration 0181): with the settlement, or
//!   by hand outside it. The second is recorded, told to the approver ([`Settlement::additions_outside_total`]), and in no total.
//! - **An approved trip or ticket request** is an addition too, with the amount of the request: [`crate::settlement_requests`].
//! - **An edited amount** is paid instead of the calculated one, which stays beside it. It may be below it, never in silence: the
//!   caller says that he saw that ([`SettlementAmountInput::accept_below_calculated`]), the settlement shows by how much, and so
//!   does the request of the approver. The calculated amount is what the law and the rules of the company give.
//! - **It was made for one calculated amount.** When that moves, the edit stays in the sum, is [`EDIT_OUTDATED`], and the settlement is
//!   not sent until somebody saves an amount again or goes back to the calculated one.
//! - The history ([`history`]) is never changed. The Art. 77 compensation of the contract, typed on the exit lines, is in it too.
//! - Nobody does any of this to his own settlement, the account owner excepted ([`refuse_own`]).

use std::collections::BTreeSet;

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, EmployeeRef, Money, Timestamp};
use payroll::entry_names::EntryNameList;
use payroll::entry_ways::EntryPaymentWay;
use payroll::for_settlement;
use payroll::runs::EntryKind;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use sqlx::postgres::PgRow;
use uuid::Uuid;

use crate::earlier_months;
use crate::formula_rules::SettlementFormulaKind;
use crate::rules::{EosLine, EosLineKind};
use crate::settlement_differences;
use crate::settlement_makers;
use crate::settlement_remarks::{self, PartFiles};
use crate::settlement_requests::{self, SettlementEntryRequest};
use crate::settlements::{self, Settlement, lock_draft, recalculate_in};
use crate::{
    Eos, SETTLEMENT_MANAGE, SETTLEMENT_READ, conflict, field_error, invalid, query_failed,
};

pub const ENTRY_ADDED: Action = Action::new("eos.settlement.entry_add");
pub const ENTRY_CHANGED: Action = Action::new("eos.settlement.entry_change");
pub const ENTRY_DELETED: Action = Action::new("eos.settlement.entry_delete");
pub const AMOUNT_EDITED: Action = Action::new("eos.settlement.amount_edit");

/// Warning: an addition or deduction of the settlement also stands for the employee in a payroll run that is not locked. Blocks nothing.
pub const ENTRY_IN_OPEN_RUN: &str = "ENTRY_IN_OPEN_RUN";
/// Warning, and 409 at the sending: an edited amount was made for another calculated amount than today's.
pub const EDIT_OUTDATED: &str = "EDIT_OUTDATED";
/// 409 `amount`: it is below the calculated amount and the caller did not say that he saw it.
pub const BELOW_CALCULATED: &str = "BELOW_CALCULATED";

/// Additions and deductions of one settlement.
pub const MAX_ENTRIES: usize = 50;
const MAX_AMOUNT: i64 = 100_000_000_000;
const MAX_NOTE: usize = 500;
/// Characters of the reason of an edit.
const REASON: std::ops::RangeInclusive<usize> = 10..=500;

// --- the parts of a settlement -------------------------------------------------------------------

/// An addition or a deduction somebody added by hand.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SettlementEntry {
    pub id: Uuid,
    /// ADDITION or DEDUCTION.
    pub kind: EntryKind,
    /// An item of the payroll list.
    pub code: String,
    /// Its name when it was added.
    pub name_ar: String,
    /// Null: no English name, show the Arabic one.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub name_en: Option<String>,
    /// Halalas, > 0: `kind` gives the direction.
    pub amount: Money,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub note: Option<String>,
    /// Send it as `expected_version` to change or delete it.
    pub version: i32,
    pub created_at: Timestamp,
    /// Who added it; null for a user without an employee record.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub created_by: Option<EmployeeRef>,
    /// Of an ADDITION. IN_RUN: paid with this settlement. OUTSIDE_RUN: by hand outside it: recorded, in `additions_outside_total` and not in
    /// `net_amount`. Null for a deduction. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub payment_way: Option<EntryPaymentWay>,
    /// The approved trip or ticket request it pays (`POST …/requests`): its amount cannot be changed here. Null for what somebody typed.
    /// Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub request: Option<SettlementEntryRequest>,
    /// Files that can be opened or are still being checked (`/v1/files`, owner type `eos_settlement_entry`).
    pub file_count: i64,
    /// Files that nobody can open: refused as harmful, or the check could not be done. Not in `file_count`.
    pub unusable_file_count: i64,
    #[serde(skip)]
    created_by_membership_id: Uuid,
}

impl SettlementEntry {
    /// Paid by hand outside the settlement.
    fn is_outside(&self) -> bool {
        self.payment_way == Some(EntryPaymentWay::OutsideRun)
    }
}

/// The amount somebody set instead of the calculated one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SettlementEdit {
    /// Sent back as `expected_edit_id` with the next one.
    pub id: Uuid,
    /// What is paid.
    pub amount: Money,
    /// What was calculated when it was saved.
    pub made_for: Money,
    /// The calculated amount is another one now (warning EDIT_OUTDATED, blocks sending): save an amount again.
    pub outdated: bool,
    /// By how much it is below today's calculated amount, in halalas; 0 when it is not below. Never call the lower amount the legal one.
    pub below_calculated: Money,
    pub reason: String,
    pub edited_at: Timestamp,
    /// Null for a user without an employee record.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub edited_by: Option<EmployeeRef>,
    #[serde(skip)]
    edited_by_membership_id: Uuid,
}

/// The amounts somebody can set by hand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SettlementAmountPart {
    /// `award_amount`.
    Award,
    /// `leave_encashment`.
    Leave,
    /// `compensation`: the amount the contract fixes (Art. 77). Only in the history: it is typed on the exit lines.
    Compensation,
}

impl SettlementAmountPart {
    const fn db_value(self) -> &'static str {
        match self {
            SettlementAmountPart::Award => "AWARD",
            SettlementAmountPart::Leave => "LEAVE",
            SettlementAmountPart::Compensation => "COMPENSATION",
        }
    }

    fn from_db(value: &str) -> Option<Self> {
        [Self::Award, Self::Leave, Self::Compensation]
            .into_iter()
            .find(|part| part.db_value() == value)
    }

    const fn field(self) -> &'static str {
        match self {
            SettlementAmountPart::Award => "award",
            SettlementAmountPart::Leave => "leave",
            SettlementAmountPart::Compensation => "compensation",
        }
    }
}

/// The edits in force and the entries, as a calculation reads them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct ByHand {
    award: Option<EditedAmount>,
    leave: Option<EditedAmount>,
    pub additions: i64,
    pub deductions: i64,
    in_open_run: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct EditedAmount {
    amount: i64,
    made_for: i64,
}

/// What the edits make of two calculated amounts.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Applied {
    pub award: i64,
    pub leave: i64,
    /// The differences to the calculated amounts, so that the lines still add up.
    pub lines: Vec<EosLine>,
    pub warnings: Vec<&'static str>,
}

impl ByHand {
    pub(crate) fn apply(&self, award: i64, leave: i64) -> Applied {
        let mut applied = Applied::default();
        let mut outdated = false;
        let mut paid = |edit: Option<EditedAmount>, calculated: i64, code: &str| {
            let Some(edit) = edit else {
                return calculated;
            };
            outdated |= edit.made_for != calculated;
            let more = edit.amount - calculated;
            if more != 0 {
                applied.lines.push(EosLine {
                    code: code.to_owned(),
                    kind: if more > 0 {
                        EosLineKind::Earning
                    } else {
                        EosLineKind::Deduction
                    },
                    amount: more.abs(),
                    quantity: None,
                    unit: None,
                    rate: None,
                    wage_base: None,
                });
            }
            edit.amount
        };
        let award = paid(self.award, award, "AWARD_EDITED");
        let leave = paid(self.leave, leave, "LEAVE_EDITED");
        if outdated {
            applied.warnings.push(EDIT_OUTDATED);
        }
        if self.in_open_run {
            applied.warnings.push(ENTRY_IN_OPEN_RUN);
        }
        Applied {
            award,
            leave,
            ..applied
        }
    }
}

/// What somebody put into settlement `id` by hand, for its next calculation.
pub(crate) async fn by_hand_of(
    tx: &mut TenantTx,
    id: Uuid,
    employee_id: Uuid,
    last_day: NaiveDate,
) -> Result<ByHand, AppError> {
    let mut by_hand = ByHand::default();
    for (_, row) in edits_in_force(tx, &[id]).await? {
        let edited = row.amount.map(|amount| EditedAmount {
            amount,
            made_for: row.calculated,
        });
        match row.part {
            SettlementAmountPart::Award => by_hand.award = edited,
            SettlementAmountPart::Leave => by_hand.leave = edited,
            SettlementAmountPart::Compensation => {}
        }
    }
    let entries = entries_of(tx, &[id]).await?;
    for (_, entry) in &entries {
        let amount = entry.amount.halalas();
        match entry.kind {
            EntryKind::Deduction => by_hand.deductions += amount,
            _ if entry.is_outside() => {}
            _ => by_hand.additions += amount,
        }
    }
    let items: Vec<(EntryKind, &str)> = entries
        .iter()
        .map(|(_, entry)| (entry.kind, entry.code.as_str()))
        .collect();
    by_hand.in_open_run = for_settlement::in_open_runs(tx, employee_id, last_day, &items).await?;
    Ok(by_hand)
}

// --- read ----------------------------------------------------------------------------------------

/// (settlement, entry), in the order they were added.
async fn entries_of(
    tx: &mut TenantTx,
    settlements: &[Uuid],
) -> Result<Vec<(Uuid, SettlementEntry)>, AppError> {
    let decode = |row: &PgRow| -> Result<(Uuid, SettlementEntry), sqlx::Error> {
        let kind: String = row.try_get("kind")?;
        let kind = EntryKind::from_db(&kind)
            .ok_or_else(|| sqlx::Error::Decode("unknown entry kind".into()))?;
        let way: Option<String> = row.try_get("payment_way")?;
        let way = way
            .map(|way| {
                EntryPaymentWay::from_db(&way)
                    .ok_or_else(|| sqlx::Error::Decode("unknown payment way".into()))
            })
            .transpose()?;
        let at: DateTime<Utc> = row.try_get("created_at")?;
        Ok((
            row.try_get("settlement_id")?,
            SettlementEntry {
                id: row.try_get("id")?,
                kind,
                code: row.try_get("code")?,
                name_ar: row.try_get("name_ar")?,
                name_en: row.try_get("name_en")?,
                amount: Money::from_halalas(row.try_get("amount")?),
                note: row.try_get("note")?,
                version: row.try_get("version")?,
                created_at: Timestamp::from_datetime(at),
                created_by: None,
                // One from before the ways (migration 0181) is paid with the settlement.
                payment_way: (kind != EntryKind::Deduction).then(|| way.unwrap_or_default()),
                request: None,
                file_count: 0,
                unusable_file_count: 0,
                created_by_membership_id: row.try_get("created_by_membership_id")?,
            },
        ))
    };
    sqlx::query(
        "SELECT settlement_id, id, kind, code, name_ar, name_en, amount, note, version, created_at, created_by_membership_id, payment_way \
         FROM eos_settlement_entries WHERE tenant_id = $1 AND settlement_id = ANY($2) ORDER BY created_at, id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(settlements)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read settlement entries"))?
    .iter()
    .map(decode)
    .collect::<Result<_, _>>()
    .map_err(query_failed("decode settlement entry"))
}

struct EditRow {
    id: Uuid,
    part: SettlementAmountPart,
    calculated: i64,
    amount: Option<i64>,
    reason: Option<String>,
    by: Uuid,
    at: DateTime<Utc>,
}

fn to_edit(row: &PgRow) -> Result<(Uuid, EditRow), sqlx::Error> {
    let part: String = row.try_get("part")?;
    Ok((
        row.try_get("settlement_id")?,
        EditRow {
            id: row.try_get("id")?,
            part: SettlementAmountPart::from_db(&part)
                .ok_or_else(|| sqlx::Error::Decode("unknown settlement part".into()))?,
            calculated: row.try_get("calculated")?,
            amount: row.try_get("amount")?,
            reason: row.try_get("reason")?,
            by: row.try_get("edited_by_membership_id")?,
            at: row.try_get("edited_at")?,
        },
    ))
}

/// The last edit of each part, also one that went back to the calculated amount.
async fn edits_in_force(
    tx: &mut TenantTx,
    settlements: &[Uuid],
) -> Result<Vec<(Uuid, EditRow)>, AppError> {
    sqlx::query(
        "SELECT DISTINCT ON (settlement_id, part) settlement_id, id, part, calculated, amount, reason, edited_by_membership_id, \
                edited_at \
         FROM eos_settlement_edits WHERE tenant_id = $1 AND settlement_id = ANY($2) \
         ORDER BY settlement_id, part, edited_at DESC, id DESC",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(settlements)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read edited settlement amounts"))?
    .iter()
    .map(to_edit)
    .collect::<Result<_, _>>()
    .map_err(query_failed("decode edited settlement amount"))
}

/// Puts on each of `settlements` its entries, the edits in force and the remarks, with the names of who made them.
pub(crate) async fn fill(
    tx: &mut TenantTx,
    settlements: &mut [Settlement],
) -> Result<(), AppError> {
    if settlements.is_empty() {
        return Ok(());
    }
    let ids: Vec<Uuid> = settlements.iter().map(|s| s.id).collect();
    let mut requests = settlement_requests::of_entries(tx, &ids).await?;
    for (of, mut entry) in entries_of(tx, &ids).await? {
        entry.request = requests.remove(&entry.id);
        if let Some(settlement) = settlements.iter_mut().find(|s| s.id == of) {
            if entry.is_outside() {
                let sum = settlement.additions_outside_total.halalas() + entry.amount.halalas();
                settlement.additions_outside_total = Money::from_halalas(sum);
            }
            settlement.entries.push(entry);
        }
    }
    for (of, row) in edits_in_force(tx, &ids).await? {
        let Some(settlement) = settlements.iter_mut().find(|s| s.id == of) else {
            continue;
        };
        let (paid, calculated, place) = match row.part {
            SettlementAmountPart::Award => (
                settlement.award_amount,
                settlement.award_calculated,
                &mut settlement.award_edit,
            ),
            SettlementAmountPart::Leave => (
                settlement.leave_encashment,
                settlement.leave_calculated,
                &mut settlement.leave_edit,
            ),
            SettlementAmountPart::Compensation => continue,
        };
        let (Some(_), Some(reason)) = (row.amount, row.reason) else {
            continue;
        };
        *place = Some(SettlementEdit {
            id: row.id,
            amount: paid,
            made_for: Money::from_halalas(row.calculated),
            outdated: row.calculated != calculated.halalas(),
            below_calculated: below(paid, calculated),
            reason,
            edited_at: Timestamp::from_datetime(row.at),
            edited_by: None,
            edited_by_membership_id: row.by,
        });
    }
    settlement_remarks::fill(tx, settlements).await?;
    name_people(tx, settlements).await
}

/// By how much `amount` is below `calculated`; 0 when it is not.
fn below(amount: Money, calculated: Money) -> Money {
    Money::from_halalas((calculated.halalas() - amount.halalas()).max(0))
}

async fn name_people(tx: &mut TenantTx, settlements: &mut [Settlement]) -> Result<(), AppError> {
    let wanted: BTreeSet<Uuid> = settlements
        .iter()
        .flat_map(|one| {
            let entries = one.entries.iter().map(|e| e.created_by_membership_id);
            let edits = one.award_edit.iter().chain(&one.leave_edit);
            let remarks = one.remarks.iter().map(|r| r.created_by_membership_id);
            entries
                .chain(edits.map(|edit| edit.edited_by_membership_id))
                .chain(remarks)
        })
        .collect();
    if wanted.is_empty() {
        return Ok(());
    }
    let wanted: Vec<Uuid> = wanted.into_iter().collect();
    let people = people::insights::refs_by_employee_or_membership(tx, &wanted).await?;
    for one in settlements {
        for entry in &mut one.entries {
            entry.created_by = people.get(&entry.created_by_membership_id).cloned();
        }
        for remark in &mut one.remarks {
            remark.created_by = people.get(&remark.created_by_membership_id).cloned();
        }
        for edit in one.award_edit.iter_mut().chain(&mut one.leave_edit) {
            edit.edited_by = people.get(&edit.edited_by_membership_id).cloned();
        }
    }
    Ok(())
}

/// One row of the history of an amount.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SettlementAmountChange {
    pub part: SettlementAmountPart,
    /// What was paid from then on.
    pub amount: Money,
    /// What was calculated at that moment.
    pub calculated: Money,
    /// The amount is the calculated one: the first row of each part, which the system made, and every row that went back to it.
    pub is_calculated: bool,
    /// Null for the first row, and for the compensation, which is typed without one.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub reason: Option<String>,
    pub at: Timestamp,
    /// Null for the first row and for a user without an employee record.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub by: Option<EmployeeRef>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SettlementAmountHistory {
    /// By part, in each the oldest first. A part nobody ever set by hand has no row.
    pub items: Vec<SettlementAmountChange>,
}

/// Needs `eos.settlement.read`. 404 unknown.
pub async fn history(
    module: &Eos,
    caller: &Caller<'_>,
    id: Uuid,
) -> Result<SettlementAmountHistory, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, SETTLEMENT_READ).await?;
    let settlement = settlements::load(&mut tx, id)
        .await?
        .ok_or_else(AppError::not_found)?;
    let rows: Vec<EditRow> = sqlx::query(
        "SELECT settlement_id, id, part, calculated, amount, reason, edited_by_membership_id, edited_at \
         FROM eos_settlement_edits WHERE tenant_id = $1 AND settlement_id = $2 ORDER BY part, edited_at, id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("read the history of a settlement"))?
    .iter()
    .map(|row| to_edit(row).map(|(_, edit)| edit))
    .collect::<Result<_, _>>()
    .map_err(query_failed("decode the history of a settlement"))?;
    let who: BTreeSet<Uuid> = rows.iter().map(|row| row.by).collect();
    let who: Vec<Uuid> = who.into_iter().collect();
    let people = people::insights::refs_by_employee_or_membership(&mut tx, &who).await?;
    tx.commit().await?;
    let mut items: Vec<SettlementAmountChange> = Vec::with_capacity(rows.len() + 1);
    for row in rows {
        let calculated = Money::from_halalas(row.calculated);
        if items.last().is_none_or(|last| last.part != row.part) {
            items.push(SettlementAmountChange {
                part: row.part,
                amount: calculated,
                calculated,
                is_calculated: true,
                reason: None,
                at: settlement.created_at,
                by: None,
            });
        }
        items.push(SettlementAmountChange {
            part: row.part,
            amount: row.amount.map_or(calculated, Money::from_halalas),
            calculated,
            is_calculated: row.amount.is_none(),
            reason: row.reason,
            at: Timestamp::from_datetime(row.at),
            by: people.get(&row.by).cloned(),
        });
    }
    Ok(SettlementAmountHistory { items })
}

/// Needs `eos.settlement.manage`. The additions or deductions the settlement can take: what a payroll run of the pay group that
/// pays him in the month of his last working day offers. 404 unknown settlement; 400 `kind` NOT_ALLOWED (overtime), `q` TOO_LONG.
pub async fn offered(
    module: &Eos,
    caller: &Caller<'_>,
    id: Uuid,
    kind: EntryKind,
    q: Option<&str>,
) -> Result<EntryNameList, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, SETTLEMENT_MANAGE).await?;
    let settlement = settlements::load(&mut tx, id)
        .await?
        .ok_or_else(AppError::not_found)?;
    let group = pay_group_of(&mut tx, &settlement).await?;
    let found = for_settlement::offered(&mut tx, kind, q, group).await?;
    tx.commit().await?;
    Ok(found)
}

/// By his legal entity of the last working day, as the list of exit cases.
pub(crate) async fn pay_group_of(
    tx: &mut TenantTx,
    settlement: &Settlement,
) -> Result<Uuid, AppError> {
    let facts = people::directory::employee_facts(tx, settlement.employee_id)
        .await?
        .ok_or_else(AppError::internal)?;
    let day = settlement.last_working_day.as_naive();
    let entity = people::entities::entity_on(tx, &facts, day).await?;
    for_settlement::pay_group_on(tx, settlement.employee_id, entity, day).await
}

// --- who may -------------------------------------------------------------------------------------

/// 400 `field` OWN_SETTLEMENT: nobody makes, changes, sends or cancels his own settlement, the account owner excepted: there may be
/// nobody else. Approving it stays impossible for him too (the approvals engine).
pub(crate) async fn refuse_own(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    employee_id: Uuid,
    field: &str,
) -> Result<(), AppError> {
    let member = caller.principal.membership_id;
    let own = people::directory::employee_of_membership(tx, member).await?;
    if own != Some(employee_id) {
        return Ok(());
    }
    if settlement_makers::is_account_owner(tx, member).await? {
        Ok(())
    } else {
        Err(invalid(field, "OWN_SETTLEMENT"))
    }
}

/// The draft `id`, row-locked, for somebody who may change it.
pub(crate) async fn draft_for(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    id: Uuid,
) -> Result<Settlement, AppError> {
    caller.require(tx, SETTLEMENT_MANAGE).await?;
    let draft = lock_draft(tx, id).await?;
    refuse_own(tx, caller, draft.employee_id, "settlement_id").await?;
    Ok(draft)
}

pub(crate) async fn recalculated(
    module: &Eos,
    tx: &mut TenantTx,
    draft: &Settlement,
) -> Result<Settlement, AppError> {
    let last_day = draft.last_working_day.as_naive();
    recalculate_in(module, tx, draft, draft.termination_type, last_day).await
}

// --- additions and deductions --------------------------------------------------------------------

/// A new addition or deduction.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct SettlementEntryInput {
    /// ADDITION or DEDUCTION (OVERTIME: NOT_ALLOWED).
    pub kind: EntryKind,
    /// `code` of an offered item. NOT_FOUND, NAME_STOPPED when it is off for his pay group.
    pub code: String,
    /// Halalas 1 – 100 000 000 000 (OUT_OF_RANGE).
    pub amount: Money,
    /// Up to 500 characters (TOO_LONG).
    pub note: Option<String>,
    /// Of an ADDITION (a deduction: NOT_ALLOWED): IN_RUN = with this settlement, OUTSIDE_RUN = by hand outside it, in no total. Both are free
    /// to choose. Null or absent = as the item says in his pay group.
    #[serde(default)]
    pub payment_way: Option<EntryPaymentWay>,
    /// A UUID made once per opened form and sent again with every retry: stored once. With other content: 409 KEY_REUSED.
    pub idempotency_key: Uuid,
}

/// Replaces the amount, the note and the payout way of an entry. Its item stays: delete it and add another one.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct SettlementEntryUpdate {
    /// Halalas 1 – 100 000 000 000 (OUT_OF_RANGE). With a `request` it stays as it is: another one is 409 FROM_REQUEST.
    pub amount: Money,
    /// Up to 500 characters (TOO_LONG); null or absent = no note.
    pub note: Option<String>,
    /// As in the input; null or absent = it stays.
    #[serde(default)]
    pub payment_way: Option<EntryPaymentWay>,
    /// `version` of the entry as it was read: 409 STALE_VERSION when somebody changed it since.
    pub expected_version: i32,
}

/// 400 `payment_way` NOT_ALLOWED: a deduction has none.
fn check_way(kind: EntryKind, way: Option<EntryPaymentWay>) -> Result<(), AppError> {
    if kind == EntryKind::Deduction && way.is_some() {
        return Err(invalid("payment_way", "NOT_ALLOWED"));
    }
    Ok(())
}

fn check_entry(amount: Money, note: Option<&str>) -> Result<Option<String>, AppError> {
    let note = note.map(str::trim).filter(|note| !note.is_empty());
    let mut problems = Vec::new();
    if !(1..=MAX_AMOUNT).contains(&amount.halalas()) {
        problems.push(field_error("amount", "OUT_OF_RANGE"));
    }
    if note.is_some_and(|note| note.chars().count() > MAX_NOTE) {
        problems.push(field_error("note", "TOO_LONG"));
    }
    if problems.is_empty() {
        Ok(note.map(str::to_owned))
    } else {
        Err(AppError::validation(problems))
    }
}

/// What the audit keeps of an entry: never its note.
pub(crate) fn entry_facts(entry: &SettlementEntry, settlement: &Settlement) -> serde_json::Value {
    json!({
        "entry_id": entry.id, "kind": entry.kind, "code": entry.code, "amount": entry.amount,
        "has_note": entry.note.is_some(), "net_amount": settlement.net_amount, "payment_way": entry.payment_way,
        "request_id": entry.request.as_ref().map(|request| request.request_id),
    })
}

pub(crate) async fn record(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    (action, id): (Action, Uuid),
    before: Option<serde_json::Value>,
    after: Option<serde_json::Value>,
) -> Result<(), AppError> {
    audit::record(
        tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action,
            entity_type: "eos_settlement",
            entity_id: Some(id),
            before,
            after,
        },
    )
    .await?;
    Ok(())
}

pub(crate) fn entry_in(settlement: &Settlement, entry_id: Uuid) -> Option<&SettlementEntry> {
    settlement.entries.iter().find(|entry| entry.id == entry_id)
}

/// An entry as it was stored: settlement, kind, code, amount, note, payment way.
type StoredEntry = (Uuid, String, String, i64, Option<String>, Option<String>);

/// Needs `eos.settlement.manage`. 404 unknown; 409 NOT_DRAFT, `idempotency_key` KEY_REUSED; 400 `settlement_id` OWN_SETTLEMENT,
/// `entries` TOO_MANY (more than [`MAX_ENTRIES`]) and those of [`SettlementEntryInput`]. Recalculates. Audited without the note.
pub async fn add_entry(
    module: &Eos,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &SettlementEntryInput,
) -> Result<Settlement, AppError> {
    let note = check_entry(input.amount, input.note.as_deref())?;
    check_way(input.kind, input.payment_way)?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let before = draft_for(&mut tx, caller, id).await?;
    let stored: Option<StoredEntry> = sqlx::query_as(
        "SELECT settlement_id, kind, code, amount, note, payment_way FROM eos_settlement_entries WHERE tenant_id = $1 AND idempotency_key = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(input.idempotency_key)
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("read settlement entry by key"))?;
    if let Some((of, kind, code, amount, said, way)) = stored {
        let sent = (
            id,
            input.kind.db_value().to_owned(),
            input.code.trim().to_owned(),
            input.amount.halalas(),
            note,
        );
        // A way that was not sent was taken from the item then, whatever it says now.
        let same_way = input
            .payment_way
            .is_none_or(|wanted| way.as_deref() == Some(wanted.as_db()));
        if (of, kind, code, amount, said) == sent && same_way {
            return Ok(before);
        }
        return Err(conflict(
            "This key was already used for something else.",
            "idempotency_key",
            "KEY_REUSED",
        ));
    }
    if before.entries.len() >= MAX_ENTRIES {
        return Err(invalid("entries", "TOO_MANY"));
    }
    let group = pay_group_of(&mut tx, &before).await?;
    let item = for_settlement::item(&mut tx, input.kind, &input.code, group).await?;
    let way = match input.payment_way {
        None if input.kind != EntryKind::Deduction => {
            Some(for_settlement::default_way(&mut tx, group, &item.code).await?)
        }
        wanted => wanted,
    };
    let entry_id: Uuid = sqlx::query_scalar(
        "INSERT INTO eos_settlement_entries (tenant_id, settlement_id, kind, code, name_ar, name_en, amount, note, \
         idempotency_key, created_by_membership_id, payment_way) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(input.kind.db_value())
    .bind(&item.code)
    .bind(&item.name_ar)
    .bind(&item.name_en)
    .bind(input.amount.halalas())
    .bind(&note)
    .bind(input.idempotency_key)
    .bind(caller.principal.membership_id)
    .bind(way.map(EntryPaymentWay::as_db))
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("insert settlement entry"))?;
    let after = recalculated(module, &mut tx, &before).await?;
    let entry = entry_in(&after, entry_id).ok_or_else(AppError::internal)?;
    let facts = entry_facts(entry, &after);
    record(&mut tx, caller, meta, (ENTRY_ADDED, id), None, Some(facts)).await?;
    tx.commit().await?;
    Ok(after)
}

/// The entry `entry_id` of `draft` as it was read: 404, 409 `expected_version` STALE_VERSION.
fn current(
    draft: &Settlement,
    entry_id: Uuid,
    expected_version: i32,
) -> Result<&SettlementEntry, AppError> {
    let entry = entry_in(draft, entry_id).ok_or_else(AppError::not_found)?;
    if entry.version == expected_version {
        Ok(entry)
    } else {
        Err(conflict(
            "Someone else changed this entry. Read it again.",
            "expected_version",
            "STALE_VERSION",
        ))
    }
}

/// Needs `eos.settlement.manage`. 404 unknown settlement or entry; 409 NOT_DRAFT, STALE_VERSION, `amount` FROM_REQUEST; 400 `settlement_id`
/// OWN_SETTLEMENT and those of [`SettlementEntryUpdate`]. Recalculates. Audited without the note.
pub async fn change_entry(
    module: &Eos,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    (id, entry_id): (Uuid, Uuid),
    input: &SettlementEntryUpdate,
) -> Result<Settlement, AppError> {
    let note = check_entry(input.amount, input.note.as_deref())?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let before = draft_for(&mut tx, caller, id).await?;
    let stored = current(&before, entry_id, input.expected_version)?;
    check_way(stored.kind, input.payment_way)?;
    if stored.request.is_some() && input.amount != stored.amount {
        return Err(conflict(
            "This addition pays an approved request, with the amount that was approved.",
            "amount",
            settlement_requests::FROM_REQUEST,
        ));
    }
    sqlx::query(
        "UPDATE eos_settlement_entries SET amount = $3, note = $4, payment_way = COALESCE($5, payment_way), version = version + 1 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(entry_id)
    .bind(input.amount.halalas())
    .bind(&note)
    .bind(input.payment_way.map(EntryPaymentWay::as_db))
    .execute(&mut *tx)
    .await
    .map_err(query_failed("change settlement entry"))?;
    let after = recalculated(module, &mut tx, &before).await?;
    let changed = entry_in(&after, entry_id).ok_or_else(AppError::internal)?;
    let facts = (entry_facts(stored, &before), entry_facts(changed, &after));
    record(
        &mut tx,
        caller,
        meta,
        (ENTRY_CHANGED, id),
        Some(facts.0),
        Some(facts.1),
    )
    .await?;
    tx.commit().await?;
    Ok(after)
}

/// Needs `eos.settlement.manage`. 404 unknown settlement or entry; 409 NOT_DRAFT, STALE_VERSION; 400 `settlement_id`
/// OWN_SETTLEMENT. Recalculates. Its files go with it, a month it paid is owed again, and a request it paid is free. Audited without the note.
pub async fn delete_entry(
    module: &Eos,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    (id, entry_id): (Uuid, Uuid),
    expected_version: i32,
) -> Result<Settlement, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let before = draft_for(&mut tx, caller, id).await?;
    let stored = current(&before, entry_id, expected_version)?;
    PartFiles::Entry
        .remove(&mut tx, caller, meta, entry_id)
        .await?;
    settlement_requests::let_go(&mut tx, entry_id).await?;
    sqlx::query("DELETE FROM eos_settlement_entries WHERE tenant_id = $1 AND id = $2")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(entry_id)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("delete settlement entry"))?;
    earlier_months::released(&mut tx, caller, meta, (id, Some(entry_id))).await?;
    let after = recalculated(module, &mut tx, &before).await?;
    record(
        &mut tx,
        caller,
        meta,
        (ENTRY_DELETED, id),
        Some(entry_facts(stored, &before)),
        Some(json!({ "net_amount": after.net_amount })),
    )
    .await?;
    tx.commit().await?;
    Ok(after)
}

// --- edited amounts ------------------------------------------------------------------------------

/// Another amount for the award or the leave balance, or back to the calculated one.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct SettlementAmountInput {
    /// AWARD or LEAVE (COMPENSATION: NOT_ALLOWED, it is typed on the exit lines).
    pub part: SettlementAmountPart,
    /// Halalas 0 – 100 000 000 000 (OUT_OF_RANGE); null = back to the calculated amount. The calculated amount itself is the same as
    /// null.
    pub amount: Option<Money>,
    /// 10–500 characters (LENGTH).
    pub reason: String,
    /// `award_calculated` / `leave_calculated` the caller saw: 409 AMOUNTS_CHANGED when it is not today's. Nothing is stored then:
    /// recalculate and look again.
    pub seen_calculated: Money,
    /// `id` of the `award_edit` / `leave_edit` the caller saw, null when there was none. 409 STALE_VERSION when another one stands now:
    /// somebody saved an amount or took it back meanwhile. Nothing is stored then: read the settlement again and show his amount first.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    #[serde(deserialize_with = "crate::settlement_settings::stated")]
    pub expected_edit_id: Option<Uuid>,
    /// The amount is below the calculated one and the caller was told by how much. Without it: 409 `amount` BELOW_CALCULATED.
    #[serde(default)]
    #[cfg_attr(feature = "openapi", schema(default = false))]
    pub accept_below_calculated: bool,
}

/// Needs `eos.settlement.manage`. 404 unknown; 409 NOT_DRAFT, `seen_calculated` AMOUNTS_CHANGED, `expected_edit_id` STALE_VERSION
/// (q1092-6), `amount` BELOW_CALCULATED; 400
/// `settlement_id` OWN_SETTLEMENT, `amount` NOTHING_TO_UNDO (back to the calculated amount, and nobody had set another one) and those
/// of [`SettlementAmountInput`]. Recalculates. The same amount and reason again change nothing. Audited without the reason.
pub async fn set_amount(
    module: &Eos,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &SettlementAmountInput,
) -> Result<Settlement, AppError> {
    let reason = input.reason.trim();
    let mut problems = Vec::new();
    if input.part == SettlementAmountPart::Compensation {
        problems.push(field_error("part", "NOT_ALLOWED"));
    }
    if input
        .amount
        .is_some_and(|amount| !(0..=MAX_AMOUNT).contains(&amount.halalas()))
    {
        problems.push(field_error("amount", "OUT_OF_RANGE"));
    }
    if !REASON.contains(&reason.chars().count()) {
        problems.push(field_error("reason", "LENGTH"));
    }
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let before = draft_for(&mut tx, caller, id).await?;
    // The calculated amount of today, not of the last calculation.
    let today = recalculated(module, &mut tx, &before).await?;
    let (calculated, standing) = part_of(&today, input.part);
    if input.seen_calculated != calculated {
        return Err(conflict(
            "The calculated amount changed since it was read: recalculate the settlement and look at it again.",
            "seen_calculated",
            settlements::AMOUNTS_CHANGED,
        ));
    }
    let amount = input.amount.filter(|amount| *amount != calculated);
    // Sent twice: it stands already, whatever id was seen.
    if let (Some(amount), Some(edit)) = (amount, standing)
        && edit.amount == amount
        && !edit.outdated
        && edit.reason == reason
    {
        return Ok(before);
    }
    if standing.map(|edit| edit.id) != input.expected_edit_id {
        return Err(conflict(
            "Somebody else saved an amount here since it was read, or took it back. Read the settlement again and look at it first.",
            "expected_edit_id",
            "STALE_VERSION",
        ));
    }
    if amount.is_none() && standing.is_none() {
        return Err(invalid("amount", "NOTHING_TO_UNDO"));
    }
    if amount.is_some_and(|amount| amount < calculated) && !input.accept_below_calculated {
        return Err(conflict(
            "The amount is below the calculated one: show by how much, and send it again with accept_below_calculated.",
            "amount",
            BELOW_CALCULATED,
        ));
    }
    insert_edit(
        &mut tx,
        caller,
        id,
        (input.part, calculated, amount),
        Some(reason),
    )
    .await?;
    let after = recalculated(module, &mut tx, &today).await?;
    let facts = |s: &Settlement| {
        let (calculated, edit) = part_of(s, input.part);
        json!({
            "part": input.part, "calculated": calculated, "edited_to": edit.map(|edit| edit.amount),
            "net_amount": s.net_amount,
        })
    };
    let facts = (facts(&before), facts(&after));
    record(
        &mut tx,
        caller,
        meta,
        (AMOUNT_EDITED, id),
        Some(facts.0),
        Some(facts.1),
    )
    .await?;
    tx.commit().await?;
    Ok(after)
}

fn part_of(s: &Settlement, part: SettlementAmountPart) -> (Money, Option<&SettlementEdit>) {
    match part {
        SettlementAmountPart::Leave => (s.leave_calculated, s.leave_edit.as_ref()),
        _ => (s.award_calculated, s.award_edit.as_ref()),
    }
}

async fn insert_edit(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    id: Uuid,
    (part, calculated, amount): (SettlementAmountPart, Money, Option<Money>),
    reason: Option<&str>,
) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO eos_settlement_edits (tenant_id, settlement_id, part, calculated, amount, reason, edited_by_membership_id) \
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(part.db_value())
    .bind(calculated.halalas())
    .bind(amount.map(Money::halalas))
    .bind(reason)
    .bind(caller.principal.membership_id)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("insert edited settlement amount"))?;
    Ok(())
}

/// Keeps in the history that the compensation of the contract was typed, changed or taken away on the exit lines. Nothing when it is
/// as before, or when the type of the settlement has none.
pub(crate) async fn note_compensation(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    before: &Settlement,
    after: &Settlement,
) -> Result<(), AppError> {
    let Some(calculated) = after.compensation_calculated else {
        return Ok(());
    };
    if before.contract_compensation == after.contract_compensation {
        return Ok(());
    }
    let change = (
        SettlementAmountPart::Compensation,
        calculated,
        after.contract_compensation,
    );
    insert_edit(tx, caller, after.id, change, None).await
}

// --- sending -------------------------------------------------------------------------------------

/// 409 on `award` / `leave` [`EDIT_OUTDATED`]: an edit that was made for another calculated amount is not sent.
pub(crate) fn refuse_outdated(settlement: &Settlement) -> Result<(), AppError> {
    let stale = [SettlementAmountPart::Award, SettlementAmountPart::Leave]
        .into_iter()
        .find(|part| {
            part_of(settlement, *part)
                .1
                .is_some_and(|edit| edit.outdated)
        });
    stale.map_or(Ok(()), |part| {
        Err(conflict(
            "The calculated amount changed since another one was set by hand: recalculate the settlement and save the amount again, or go back to the calculated one.",
            part.field(),
            EDIT_OUTDATED,
        ))
    })
}

/// What the request of the approver says beside the net; each only when it is not 0. And what a formula of his pay group gave while the
/// amount was raised to the rules, and how many could not be worked out (T-0290 S-B).
pub(crate) fn facts_of(s: &Settlement) -> serde_json::Map<String, serde_json::Value> {
    let mut facts = serde_json::Map::new();
    let mut edited = |edit: Option<&SettlementEdit>, calculated: Money, names: [&str; 3]| {
        let Some(edit) = edit else {
            return;
        };
        if edit.below_calculated.halalas() > 0 {
            facts.insert(names[0].to_owned(), json!(edit.below_calculated));
        }
        facts.insert(names[1].to_owned(), json!(calculated));
        facts.insert(names[2].to_owned(), json!(edit.amount));
    };
    edited(
        s.award_edit.as_ref(),
        s.award_calculated,
        ["award_below_calculated", "award_calculated", "award_edited"],
    );
    edited(
        s.leave_edit.as_ref(),
        s.leave_calculated,
        ["leave_below_calculated", "leave_calculated", "leave_edited"],
    );
    let typed = s.contract_compensation.is_some();
    let counted = s.formulas.iter().filter(|used| used.counts(typed));
    let stopped = counted.clone().filter(|used| used.problem.is_some());
    let stopped = stopped.count();
    if stopped > 0 {
        facts.insert("formulas_not_worked_out".to_owned(), json!(stopped));
    }
    for used in counted.filter(|used| used.raised) {
        let names = match used.formula {
            SettlementFormulaKind::Award | SettlementFormulaKind::ResignationAward => {
                ["award_by_formula", "award_raised_to_rules"]
            }
            SettlementFormulaKind::LeaveBalance => ["leave_by_formula", "leave_raised_to_rules"],
            SettlementFormulaKind::Art77 => {
                ["compensation_by_formula", "compensation_raised_to_rules"]
            }
        };
        // 0 too: a formula that gives nothing is the one to hear of.
        facts.insert(names[0].to_owned(), json!(used.amount));
        facts.insert(names[1].to_owned(), json!(used.by_rules));
    }
    for (name, value) in settlement_differences::facts_of(s)
        .into_iter()
        .chain(crate::last_salary::facts_of(s))
        .chain(crate::settlement_sheets::facts_of(s))
    {
        facts.insert(name.to_owned(), json!(value));
    }
    for (name, sum) in [
        ("settlement_additions", s.additions_total),
        ("settlement_additions_outside", s.additions_outside_total),
        ("settlement_deductions", s.deductions_total),
    ] {
        if sum.halalas() > 0 {
            facts.insert(name.to_owned(), json!(sum));
        }
    }
    facts
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edited(amount: i64, made_for: i64) -> Option<EditedAmount> {
        Some(EditedAmount { amount, made_for })
    }

    #[test]
    fn nothing_by_hand_leaves_the_calculation_alone() {
        let applied = ByHand::default().apply(1_500_000, 70_001);
        assert_eq!((applied.award, applied.leave), (1_500_000, 70_001));
        assert!(applied.lines.is_empty() && applied.warnings.is_empty());
    }

    /// The calculated lines stay; one line more per edit brings their sum to what is paid.
    #[test]
    fn an_edit_is_paid_and_the_lines_say_the_difference() {
        let by_hand = ByHand {
            award: edited(1_000_000, 1_500_000),
            leave: edited(80_000, 70_001),
            ..ByHand::default()
        };
        let applied = by_hand.apply(1_500_000, 70_001);
        assert_eq!((applied.award, applied.leave), (1_000_000, 80_000));
        let lines: Vec<(&str, EosLineKind, i64)> = applied
            .lines
            .iter()
            .map(|line| (line.code.as_str(), line.kind, line.amount))
            .collect();
        assert_eq!(
            lines,
            [
                ("AWARD_EDITED", EosLineKind::Deduction, 500_000),
                ("LEAVE_EDITED", EosLineKind::Earning, 9_999)
            ]
        );
        assert!(applied.warnings.is_empty());
        // Another calculation: the edit stays in the sum and is no longer trusted.
        let later = by_hand.apply(1_600_000, 70_001);
        assert_eq!(later.award, 1_000_000);
        assert_eq!(later.warnings, [EDIT_OUTDATED]);
    }

    #[test]
    fn below_is_never_negative() {
        let of = |amount, calculated| {
            below(Money::from_halalas(amount), Money::from_halalas(calculated)).halalas()
        };
        assert_eq!((of(1, 3), of(3, 3), of(4, 3)), (2, 0, 0));
    }

    #[test]
    fn an_entry_needs_an_amount_and_a_short_note() {
        let check = |amount, note: &str| check_entry(Money::from_halalas(amount), Some(note));
        assert_eq!(check(1, "  ").unwrap(), None);
        assert_eq!(check(1, " a ").unwrap().as_deref(), Some("a"));
        for amount in [0, -1, MAX_AMOUNT + 1] {
            assert_eq!(
                check(amount, "").unwrap_err().details[0].code,
                "OUT_OF_RANGE"
            );
        }
        let long = "x".repeat(MAX_NOTE + 1);
        assert_eq!(check(1, &long).unwrap_err().details[0].code, "TOO_LONG");
    }
}
