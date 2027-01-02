//! Salaries of a locked run that are paid together (card T-0261, slice 1): a transfer has one way of payment and one day.
//! It is prepared, or paid at once; a prepared one is paid later or cancelled, and a paid one is cancelled until somebody
//! confirmed the money, signed for it, or repays a loan that was paid out with it.
//!
//! The system RECORDS what a person did at the bank or by hand; it sends no money. Where one salary is stays with
//! [`crate::payments`]: paying a transfer records each of its salaries there ([`payments::pay_out`]), cancelling it takes
//! them back ([`payments::take_back`]), with every rule of a single record.
//! - A salary is in one live transfer at most (migration 0177, partial unique index). A prepared one holds it: nobody
//!   pays or carries it elsewhere, and its run is not reopened.
//! - What is recorded for people ([`payments::record`]) is a transfer too: one per way of payment, `recorded_singly`.
//!   Payments recorded before migration 0177 have none.
//! - Nobody pays himself: the caller's own salary stays out of what he makes or pays, and the answer names him. Once the bank file
//!   of a transfer was made with him in it, his money may be on its way: then somebody else marks it paid (q1153-1).
//! - Locks: the runs first ([`payments::lock_runs`]), then the numbers of the company, then open runs (loans). Every change of a
//!   transfer holds the lock of its run.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Datelike, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, Money, PageInfo, PageRequest, Timestamp};
use loans::loans::PayoutMethod;
use people::insights::EmployeeRef;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::group_rights::{GroupRight, groups_of, groups_with, on_run};
use crate::open_differences::month_filter;
use crate::payment_blocks::{self, RunPaymentBlocks, SalaryPaymentWay, ways_of};
use crate::payments::{
    self, Amount, LOAN_REPAID, Paid, PaymentFields, REASON, SalaryPaymentAction,
    SalaryPaymentEventKind, SalaryPaymentStatus, SalaryPaymentTarget, Save, amounts_of,
    check_targets_up_to, key_reused, lock_runs_of, month_of, names_of, refusal, refused_people,
    require_tracked, trimmed,
};
use crate::payslips::PayslipEmployee;
use crate::runs::{PayrollRun, load};
use crate::wps::WageType;
use crate::{Payroll, conflict, field_error, invalid, query_failed, receipts};

pub const TRANSFER_CREATED: Action = Action::new("payroll.transfer.create");
pub const TRANSFER_PAID: Action = Action::new("payroll.transfer.pay");
pub const TRANSFER_CANCELLED: Action = Action::new("payroll.transfer.cancel");
pub const TRANSFER_DAY_CHANGED: Action = Action::new("payroll.transfer.update_day");

/// People one transfer takes.
pub const MAX_PEOPLE: usize = 5_000;
const MAX_REFERENCE: usize = 60;
const MAX_SEARCH: usize = 100;

/// PREPARED: the people are chosen, nothing is paid. PAID. CANCELLED: its salaries are free again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PayrollTransferState {
    Prepared,
    Paid,
    Cancelled,
}

impl PayrollTransferState {
    const fn db_value(self) -> &'static str {
        match self {
            PayrollTransferState::Prepared => "PREPARED",
            PayrollTransferState::Paid => "PAID",
            PayrollTransferState::Cancelled => "CANCELLED",
        }
    }

    fn from_db(value: &str) -> Result<Self, sqlx::Error> {
        match value {
            "PREPARED" => Ok(PayrollTransferState::Prepared),
            "PAID" => Ok(PayrollTransferState::Paid),
            "CANCELLED" => Ok(PayrollTransferState::Cancelled),
            _ => Err(sqlx::Error::Decode("unknown transfer state".into())),
        }
    }
}

/// What the caller may do with a transfer now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PayrollTransferAction {
    Pay,
    Cancel,
    ChangeDay,
    Export,
}

/// Salaries that are paid together: one way, one day (T-0261). It records what somebody does at the bank or by hand; the
/// system sends no money.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayrollTransfer {
    pub id: Uuid,
    /// Counts up in the company.
    pub number: i64,
    pub run_id: Uuid,
    /// Of the run it is paid with, `YYYY-MM`.
    pub month: String,
    pub legal_entity_id: Uuid,
    pub legal_entity_name_ar: String,
    pub legal_entity_name_en: String,
    pub pay_group_id: Uuid,
    pub pay_group_name_ar: String,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub pay_group_name_en: Option<String>,
    pub way: SalaryPaymentWay,
    pub state: PayrollTransferState,
    /// Made by recordRunPayments, from payments recorded for people and not for a block.
    pub recorded_singly: bool,
    /// Those it has; of a cancelled one those it had when it was cancelled.
    pub people: i64,
    /// Their sum.
    pub amount: Money,
    /// The day the money is to be there, when somebody said so.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub planned_on: Option<CivilDate>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub paid_on: Option<CivilDate>,
    /// The number of the bank. HR only.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub reference: Option<String>,
    /// What was written when it was marked paid. HR only.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub reason: Option<String>,
    pub created_at: Timestamp,
    /// Null for a user without an employee record, as the two below.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub created_by: Option<EmployeeRef>,
    /// When it was marked paid.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub paid_at: Option<Timestamp>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub paid_by: Option<EmployeeRef>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub cancelled_at: Option<Timestamp>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub cancelled_by: Option<EmployeeRef>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub cancel_reason: Option<String>,
    /// The last bank file made of it.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub file_exported_at: Option<Timestamp>,
    /// The day the bank pays that file. The file made again keeps it; another day is asked for (`acknowledge_bank_file`). Null: no
    /// file, or nobody knows its day.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub file_value_date: Option<CivilDate>,
    /// Send it back as `expected_version`.
    pub version: i32,
    pub allowed_actions: Vec<PayrollTransferAction>,
}

/// Why a salary is not in a transfer any more. CANCELLED: with the whole transfer. UNDONE: its payment was taken back alone.
/// OWN_SALARY: the one who marked the transfer paid does not pay himself. NOT_IN_FILE: its bank file left him out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TransferLeave {
    Cancelled,
    Undone,
    OwnSalary,
    NotInFile,
}

impl TransferLeave {
    fn from_db(value: &str) -> Result<Self, sqlx::Error> {
        match value {
            "CANCELLED" => Ok(TransferLeave::Cancelled),
            "UNDONE" => Ok(TransferLeave::Undone),
            "OWN_SALARY" => Ok(TransferLeave::OwnSalary),
            "NOT_IN_FILE" => Ok(TransferLeave::NotInFile),
            _ => Err(sqlx::Error::Decode("unknown transfer leave".into())),
        }
    }
}

/// A salary of a transfer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayrollTransferPerson {
    pub payslip_id: Uuid,
    pub run_id: Uuid,
    pub month: String,
    pub employee: PayslipEmployee,
    pub amount: Money,
    /// Where it is now; null once it left the transfer.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub status: Option<SalaryPaymentStatus>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub left: Option<TransferLeave>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub left_at: Option<Timestamp>,
}

/// A transfer with everybody it has or had.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayrollTransferDetail {
    pub transfer: PayrollTransfer,
    /// By employee code. The masked account and identity numbers are in listPayslips.
    pub people: Vec<PayrollTransferPerson>,
}

/// The transfer after a change, and the page of its run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayrollTransferResult {
    pub transfer: PayrollTransfer,
    /// The caller himself, when his own salary was among them: it stays in the rest and somebody else pays it.
    pub left_out: Vec<EmployeeRef>,
    pub page: RunPaymentBlocks,
}

/// A page of transfers, the newest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayrollTransferPage {
    pub items: Vec<PayrollTransfer>,
    pub page: PageInfo,
}

// --- what is sent -------------------------------------------------------------------------------

/// That the money was given or sent, BEFORE this is saved.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PayrollTransferPaid {
    /// From the first day of the run's month (DATE_BEFORE_MONTH) to today in Saudi Arabia (FUTURE_DATE).
    pub paid_on: CivilDate,
    /// 10–300 characters (LENGTH). HR only.
    pub reason: String,
    /// The number of the bank, up to 60 characters (TOO_LONG).
    #[serde(default)]
    pub reference: Option<String>,
}

/// A transfer of a block: the whole rest of it or some of its people. Without `paid` it is PREPARED and holds its salaries:
/// nobody pays or moves them elsewhere. The caller's own salary is left out and named in the answer. Refusals name the
/// person as `payslips[n]`, and then nothing is stored: 400 NOT_IN_RUN, DUPLICATE; 409 ALREADY_PAID, IN_TRANSFER, CARRIED,
/// NOTHING_TO_PAY, OTHER_WAY (he is in another block now), STALE. 400 `payslips` REQUIRED, TOO_MANY, OWN_SALARY (only
/// himself); `way` NOT_ALLOWED (NO_WAY, CHEQUE), CASH_NOT_EXEMPT.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PayrollTransferInput {
    pub way: SalaryPaymentWay,
    /// 1–5,000.
    pub payslips: Vec<SalaryPaymentTarget>,
    /// 400 OUT_OF_RANGE: before the run's month or more than a year after it; PAST_DATE: before today in Saudi Arabia while the
    /// transfer is not paid (one that is recorded with `paid` may have it).
    #[serde(default)]
    pub planned_on: Option<CivilDate>,
    /// It is paid already: the transfer is PAID at once. 400 as `paid.paid_on`, `paid.reason`, `paid.reference`.
    #[serde(default)]
    pub paid: Option<PayrollTransferPaid>,
    /// One per opened form, sent again with every retry. With other content: 409 `idempotency_key` KEY_REUSED.
    pub idempotency_key: Uuid,
}

/// Marks a PREPARED transfer paid.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PayrollTransferPayInput {
    /// 409 STALE when it changed since it was read.
    pub expected_version: i32,
    pub paid: PayrollTransferPaid,
}

/// Cancels a transfer: all its salaries are to be paid again. It brings no money back.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PayrollTransferCancelInput {
    /// 409 STALE when it changed since it was read.
    pub expected_version: i32,
    /// 10–300 characters (LENGTH). HR only.
    pub reason: String,
    /// True = the person knows that the bank file of this PREPARED transfer was made and may be at the bank. Without it such a
    /// transfer is 409 `acknowledge_bank_file` BANK_FILE_EXPORTED. Default false.
    #[serde(default)]
    pub acknowledge_bank_file: bool,
}

/// Another day for a PREPARED transfer.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PayrollTransferDayInput {
    /// 409 STALE when it changed since it was read.
    pub expected_version: i32,
    /// Null takes the day away. 400 OUT_OF_RANGE, PAST_DATE as in PayrollTransferInput; the day it has already is no mistake.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub planned_on: Option<CivilDate>,
}

/// Which transfers to list.
#[derive(Debug, Clone, Default)]
pub struct TransferFilter {
    pub run_id: Option<Uuid>,
    pub legal_entity_id: Option<Uuid>,
    pub pay_group_id: Option<Uuid>,
    /// `YYYY-MM`.
    pub month: Option<String>,
    pub way: Option<SalaryPaymentWay>,
    pub state: Option<PayrollTransferState>,
    /// Inclusive, on the day it was paid, else the planned day, else the day it was made.
    pub from: Option<CivilDate>,
    pub to: Option<CivilDate>,
    /// The number of a transfer (with or without `#`), or a part of its pay group's name or of its reference. Up to 100 characters.
    pub q: Option<String>,
}

// --- rows ---------------------------------------------------------------------------------------

/// What the caller may do with transfers, by pay group of their run (`None` = of every group).
pub(crate) struct Rights {
    pub(crate) own: Option<Uuid>,
    pays: Option<Vec<Uuid>>,
    exports: Option<Vec<Uuid>>,
    /// The company may pay in cash (its recorded exemption).
    pub(crate) cash: bool,
}

fn covers(groups: Option<&[Uuid]>, group: Uuid) -> bool {
    groups.is_none_or(|groups| groups.contains(&group))
}

impl Rights {
    pub(crate) async fn of(tx: &mut TenantTx, caller: &Caller<'_>) -> Result<Self, AppError> {
        let member = caller.principal.membership_id;
        Ok(Rights {
            own: people::directory::employee_of_membership(tx, member).await?,
            pays: groups_of(tx, caller, GroupRight::RecordPayments).await?,
            exports: groups_of(tx, caller, GroupRight::Export).await?,
            cash: tenancy::settings::pays_wages_in_cash(tx).await?,
        })
    }

    pub(crate) fn pays_in(&self, pay_group: Uuid) -> bool {
        covers(self.pays.as_deref(), pay_group)
    }
}

/// A transfer as stored, nobody named yet.
struct Stored {
    id: Uuid,
    number: i64,
    run_id: Uuid,
    period_start: NaiveDate,
    legal_entity_id: Uuid,
    pay_group_id: Uuid,
    pay_group_names: (String, Option<String>),
    way: SalaryPaymentWay,
    state: PayrollTransferState,
    recorded_singly: bool,
    people: i64,
    amount: i64,
    /// Somebody other than the caller is in it; the caller is.
    has_others: bool,
    has_own: bool,
    /// A salary of it is confirmed or signed for.
    has_received: bool,
    planned_on: Option<NaiveDate>,
    paid_on: Option<NaiveDate>,
    reference: Option<String>,
    reason: Option<String>,
    created: (Uuid, DateTime<Utc>),
    paid: Option<(Uuid, DateTime<Utc>)>,
    cancelled: Option<(Uuid, DateTime<Utc>)>,
    cancel_reason: Option<String>,
    file_exported_at: Option<DateTime<Utc>>,
    file_value_date: Option<NaiveDate>,
    version: i32,
}

fn to_stored(row: &sqlx::postgres::PgRow) -> Result<Stored, sqlx::Error> {
    let way: String = row.try_get("way")?;
    let state: String = row.try_get("state")?;
    let paid_by: Option<Uuid> = row.try_get("paid_by_membership_id")?;
    let cancelled_by: Option<Uuid> = row.try_get("cancelled_by_membership_id")?;
    Ok(Stored {
        id: row.try_get("id")?,
        number: row.try_get("number")?,
        run_id: row.try_get("run_id")?,
        period_start: row.try_get("period_start")?,
        legal_entity_id: row.try_get("legal_entity_id")?,
        pay_group_id: row.try_get("pay_group_id")?,
        pay_group_names: (row.try_get("group_ar")?, row.try_get("group_en")?),
        way: SalaryPaymentWay::from_db(&way)?,
        state: PayrollTransferState::from_db(&state)?,
        recorded_singly: row.try_get("recorded_singly")?,
        people: row.try_get("people")?,
        amount: row.try_get("amount")?,
        has_others: row.try_get("has_others")?,
        has_own: row.try_get("has_own")?,
        has_received: row.try_get("has_received")?,
        planned_on: row.try_get("planned_on")?,
        paid_on: row.try_get("paid_on")?,
        reference: row.try_get("reference")?,
        reason: row.try_get("reason")?,
        created: (
            row.try_get("created_by_membership_id")?,
            row.try_get("created_at")?,
        ),
        paid: paid_by.zip(row.try_get("paid_at")?),
        cancelled: cancelled_by.zip(row.try_get("cancelled_at")?),
        cancel_reason: row.try_get("cancel_reason")?,
        file_exported_at: row.try_get("file_exported_at")?,
        file_value_date: row.try_get("file_value_date")?,
        version: row.try_get("version")?,
    })
}

/// What [`stored`] reads, the newest first.
#[derive(Default)]
struct Wanted<'a> {
    id: Option<Uuid>,
    run_id: Option<Uuid>,
    /// Without the cancelled ones.
    live: bool,
    /// The pay groups the caller may see.
    groups: Option<&'a [Uuid]>,
    legal_entity_id: Option<Uuid>,
    pay_group_id: Option<Uuid>,
    month: Option<NaiveDate>,
    way: Option<SalaryPaymentWay>,
    state: Option<PayrollTransferState>,
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
    search: Option<&'a str>,
    /// Numbers below this one.
    before: Option<i64>,
    limit: Option<i64>,
}

async fn stored(
    tx: &mut TenantTx,
    own: Option<Uuid>,
    wanted: Wanted<'_>,
) -> Result<Vec<Stored>, AppError> {
    let rows = sqlx::query(
        "SELECT t.id, t.number, t.run_id, t.way, t.state, t.recorded_singly, t.planned_on, t.paid_on, t.reference, t.reason, \
                t.created_by_membership_id, t.created_at, t.paid_by_membership_id, t.paid_at, t.cancelled_by_membership_id, \
                t.cancelled_at, t.cancel_reason, t.file_exported_at, t.file_value_date, t.version, r.period_start, r.legal_entity_id, \
                r.pay_group_id, g.name_ar AS group_ar, g.name_en AS group_en, \
                sums.people, sums.amount, sums.has_others, sums.has_own, sums.has_received \
         FROM payroll_transfers t \
         JOIN payroll_runs r ON r.tenant_id = t.tenant_id AND r.id = t.run_id \
         JOIN payroll_pay_groups g ON g.tenant_id = r.tenant_id AND g.id = r.pay_group_id \
         CROSS JOIN LATERAL ( \
             SELECT count(*) AS people, COALESCE(sum(p.amount), 0)::bigint AS amount, \
                    COALESCE(bool_or(p.employee_id IS DISTINCT FROM $2::uuid), false) AS has_others, \
                    COALESCE(bool_or(p.employee_id = $2::uuid), false) AS has_own, \
                    COALESCE(bool_or(s.state = 'RECEIVED'), false) AS has_received \
             FROM payroll_transfer_people p \
             LEFT JOIN payroll_salary_places s ON s.tenant_id = p.tenant_id AND s.run_id = p.run_id \
                    AND s.employee_id = p.employee_id AND s.closed_at IS NULL AND s.transfer_id = p.transfer_id \
             WHERE p.tenant_id = t.tenant_id AND p.transfer_id = t.id \
               AND (p.closed_at IS NULL OR (t.state = 'CANCELLED' AND p.closed_as = 'CANCELLED' \
                    AND (t.file_exported_at IS NULL OR p.closed_at > t.file_exported_at)))) AS sums \
         WHERE t.tenant_id = $1 AND ($3::uuid IS NULL OR t.id = $3) AND ($4::uuid IS NULL OR t.run_id = $4) \
           AND (NOT $5::boolean OR t.state <> 'CANCELLED') \
           AND ($6::uuid[] IS NULL OR r.pay_group_id = ANY($6)) \
           AND ($7::uuid IS NULL OR r.legal_entity_id = $7) AND ($8::uuid IS NULL OR r.pay_group_id = $8) \
           AND ($9::date IS NULL OR r.period_start = $9) AND ($10::text IS NULL OR t.way = $10) \
           AND ($11::text IS NULL OR t.state = $11) \
           AND ($12::date IS NULL \
                OR COALESCE(t.paid_on, t.planned_on, (t.created_at AT TIME ZONE 'Asia/Riyadh')::date) >= $12) \
           AND ($13::date IS NULL \
                OR COALESCE(t.paid_on, t.planned_on, (t.created_at AT TIME ZONE 'Asia/Riyadh')::date) <= $13) \
           AND ($14::bigint IS NULL OR t.number < $14) \
           AND ($16::text IS NULL OR t.number = $17 OR strpos(lower(g.name_ar), lower($16)) > 0 \
                OR strpos(lower(g.name_en), lower($16)) > 0 OR strpos(lower(t.reference), lower($16)) > 0) \
         ORDER BY t.number DESC LIMIT $15::bigint",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(own)
    .bind(wanted.id)
    .bind(wanted.run_id)
    .bind(wanted.live)
    .bind(wanted.groups)
    .bind(wanted.legal_entity_id)
    .bind(wanted.pay_group_id)
    .bind(wanted.month)
    .bind(wanted.way.map(SalaryPaymentWay::db_value))
    .bind(wanted.state.map(PayrollTransferState::db_value))
    .bind(wanted.from)
    .bind(wanted.to)
    .bind(wanted.before)
    .bind(wanted.limit)
    .bind(wanted.search)
    .bind(wanted.search.and_then(number_in))
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read transfers"))?;
    rows.iter()
        .map(to_stored)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode transfers"))
}

/// The number that somebody searches for: `12` or `#12`.
fn number_in(search: &str) -> Option<i64> {
    let digits = search.strip_prefix('#').unwrap_or(search).trim();
    digits
        .bytes()
        .all(|b| b.is_ascii_digit())
        .then(|| digits.parse().ok())
        .flatten()
}

/// The caller's own salary is in the bank file of it: taken out now, it would be open again and sent a second time.
const fn own_in_file(transfer: &Stored) -> bool {
    transfer.has_own && transfer.file_exported_at.is_some()
}

/// What may be done with it now. Cancelling may still be refused for a loan that is being repaid.
fn actions(transfer: &Stored, rights: &Rights) -> Vec<PayrollTransferAction> {
    use PayrollTransferAction::{Cancel, ChangeDay, Export, Pay};
    let in_cash = transfer.way == SalaryPaymentWay::Cash;
    let pays = rights.pays_in(transfer.pay_group_id);
    let exports = covers(rights.exports.as_deref(), transfer.pay_group_id);
    let all = match transfer.state {
        PayrollTransferState::Cancelled => vec![],
        PayrollTransferState::Paid => vec![(
            Cancel,
            pays && !transfer.has_own && !transfer.has_received && transfer.people > 0,
        )],
        PayrollTransferState::Prepared => vec![
            (
                Pay,
                pays && transfer.has_others && !own_in_file(transfer) && (!in_cash || rights.cash),
            ),
            (Cancel, pays),
            (ChangeDay, pays),
            (Export, exports && !in_cash),
        ],
    };
    all.into_iter()
        .filter_map(|(action, may)| may.then_some(action))
        .collect()
}

/// `stored` with the names behind them, in their order.
async fn show(
    tx: &mut TenantTx,
    rights: &Rights,
    stored: Vec<Stored>,
) -> Result<Vec<PayrollTransfer>, AppError> {
    if stored.is_empty() {
        return Ok(Vec::new());
    }
    let members: BTreeSet<Uuid> = stored
        .iter()
        .flat_map(|t| [Some(t.created), t.paid, t.cancelled])
        .flatten()
        .map(|(member, _)| member)
        .collect();
    let names = names_of(tx, members).await?;
    let entities: HashMap<Uuid, (String, String)> = tenancy::legal_entities::names(tx)
        .await?
        .into_iter()
        .map(|(id, name_ar, name_en)| (id, (name_ar, name_en)))
        .collect();
    let by = |who: Option<(Uuid, DateTime<Utc>)>| who.and_then(|(id, _)| names.get(&id).cloned());
    let at = |who: Option<(Uuid, DateTime<Utc>)>| who.map(|(_, at)| Timestamp::from_datetime(at));
    Ok(stored
        .into_iter()
        .map(|t| {
            let (legal_entity_name_ar, legal_entity_name_en) = entities
                .get(&t.legal_entity_id)
                .cloned()
                .unwrap_or_default();
            PayrollTransfer {
                allowed_actions: actions(&t, rights),
                id: t.id,
                number: t.number,
                run_id: t.run_id,
                month: month_of(t.period_start),
                legal_entity_id: t.legal_entity_id,
                legal_entity_name_ar,
                legal_entity_name_en,
                pay_group_id: t.pay_group_id,
                pay_group_name_ar: t.pay_group_names.0,
                pay_group_name_en: t.pay_group_names.1,
                way: t.way,
                state: t.state,
                recorded_singly: t.recorded_singly,
                people: t.people,
                amount: Money::from_halalas(t.amount),
                planned_on: t.planned_on.map(CivilDate::from_naive),
                paid_on: t.paid_on.map(CivilDate::from_naive),
                reference: t.reference,
                reason: t.reason,
                created_at: Timestamp::from_datetime(t.created.1),
                created_by: by(Some(t.created)),
                paid_at: at(t.paid),
                paid_by: by(t.paid),
                cancelled_at: at(t.cancelled),
                cancelled_by: by(t.cancelled),
                cancel_reason: t.cancel_reason,
                file_exported_at: t.file_exported_at.map(Timestamp::from_datetime),
                file_value_date: t.file_value_date.map(CivilDate::from_naive),
                version: t.version,
            }
        })
        .collect())
}

/// The live transfers of a run, the newest first.
pub(crate) async fn live_of_run(
    tx: &mut TenantTx,
    rights: &Rights,
    run_id: Uuid,
) -> Result<Vec<PayrollTransfer>, AppError> {
    let wanted = Wanted {
        run_id: Some(run_id),
        live: true,
        ..Wanted::default()
    };
    let found = stored(tx, rights.own, wanted).await?;
    show(tx, rights, found).await
}

async fn one(tx: &mut TenantTx, own: Option<Uuid>, id: Uuid) -> Result<Stored, AppError> {
    let wanted = Wanted {
        id: Some(id),
        ..Wanted::default()
    };
    stored(tx, own, wanted)
        .await?
        .pop()
        .ok_or_else(AppError::not_found)
}

// --- read ---------------------------------------------------------------------------------------

/// Needs `payroll.run.read`, or a role in a pay group: then the transfers of its runs. The newest first, the cancelled ones
/// too. 400 `q` TOO_LONG.
pub async fn list(
    module: &Payroll,
    caller: &Caller<'_>,
    filter: &TransferFilter,
    page: &PageRequest,
) -> Result<PayrollTransferPage, AppError> {
    let month = month_filter("month", filter.month.as_deref())?;
    let search = trimmed(filter.q.as_deref());
    if search
        .as_ref()
        .is_some_and(|text| text.chars().count() > MAX_SEARCH)
    {
        return Err(invalid("q", "TOO_LONG"));
    }
    let before = page
        .cursor
        .as_deref()
        .map(|cursor| cursor.parse::<i64>())
        .transpose()
        .map_err(|_| invalid("cursor", "INVALID_VALUE"))?;
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let groups = groups_with(&mut tx, caller, GroupRight::View).await?;
    let rights = Rights::of(&mut tx, caller).await?;
    let wanted = Wanted {
        run_id: filter.run_id,
        groups: groups.as_deref(),
        legal_entity_id: filter.legal_entity_id,
        pay_group_id: filter.pay_group_id,
        month,
        way: filter.way,
        state: filter.state,
        from: filter.from.map(|day| day.as_naive()),
        to: filter.to.map(|day| day.as_naive()),
        search: search.as_deref(),
        before,
        limit: Some(i64::from(page.limit) + 1),
        ..Wanted::default()
    };
    let mut found = stored(&mut tx, rights.own, wanted).await?;
    let limit = usize::try_from(page.limit).unwrap_or(usize::MAX);
    let more = found.len() > limit;
    found.truncate(limit);
    let page = match (more, found.last()) {
        (true, Some(last)) => {
            PageInfo::more(last.number.to_string()).map_err(|_| AppError::internal())?
        }
        _ => PageInfo::last(),
    };
    let items = show(&mut tx, &rights, found).await?;
    tx.commit().await?;
    Ok(PayrollTransferPage { items, page })
}

/// Needs `payroll.run.read`. 404 unknown transfer.
pub async fn get(
    module: &Payroll,
    caller: &Caller<'_>,
    transfer_id: Uuid,
) -> Result<PayrollTransferDetail, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    may(&mut tx, caller, GroupRight::View, transfer_id).await?;
    let rights = Rights::of(&mut tx, caller).await?;
    let found = one(&mut tx, rights.own, transfer_id).await?;
    let transfer = show(&mut tx, &rights, vec![found])
        .await?
        .pop()
        .ok_or_else(AppError::internal)?;
    let people = people_of(&mut tx, transfer_id).await?;
    tx.commit().await?;
    Ok(PayrollTransferDetail { transfer, people })
}

/// The run of a transfer, when the caller has `right` there. 404 for an unknown transfer, after the company's right for
/// somebody without a role.
async fn may(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    right: GroupRight,
    transfer_id: Uuid,
) -> Result<Uuid, AppError> {
    let run: Option<Uuid> =
        sqlx::query_scalar("SELECT run_id FROM payroll_transfers WHERE tenant_id = $1 AND id = $2")
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(transfer_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(query_failed("find the run of a transfer"))?;
    // No such transfer: the answer of an unknown run, and the same refusal for who may not look.
    let run = run.unwrap_or(transfer_id);
    on_run(tx, caller, right, run).await?;
    Ok(run)
}

/// Everybody a transfer has or had, by employee code.
async fn people_of(
    tx: &mut TenantTx,
    transfer_id: Uuid,
) -> Result<Vec<PayrollTransferPerson>, AppError> {
    type Row = (
        Uuid,
        Uuid,
        NaiveDate,
        Uuid,
        i64,
        Option<String>,
        Option<String>,
        Option<DateTime<Utc>>,
    );
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT p.payslip_id, p.run_id, r.period_start, p.employee_id, p.amount, s.state, \
                CASE WHEN p.closed_as = 'CANCELLED' AND p.closed_at <= t.file_exported_at THEN 'NOT_IN_FILE' \
                     ELSE p.closed_as END, p.closed_at \
         FROM payroll_transfer_people p \
         JOIN payroll_transfers t ON t.tenant_id = p.tenant_id AND t.id = p.transfer_id \
         JOIN payroll_runs r ON r.tenant_id = p.tenant_id AND r.id = p.run_id \
         LEFT JOIN payroll_salary_places s ON s.tenant_id = p.tenant_id AND s.run_id = p.run_id \
                AND s.employee_id = p.employee_id AND s.closed_at IS NULL AND p.closed_at IS NULL \
         WHERE p.tenant_id = $1 AND p.transfer_id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(transfer_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the people of a transfer"))?;
    let employees: Vec<Uuid> = rows.iter().map(|row| row.3).collect();
    let facts: HashMap<Uuid, PayslipEmployee> = people::payroll::row_facts(tx, &employees)
        .await?
        .into_iter()
        .map(|facts| (facts.employee_id, PayslipEmployee::from(facts)))
        .collect();
    let mut people = rows
        .into_iter()
        .map(
            |(payslip_id, run_id, month, employee, amount, place, left, left_at)| {
                let left = left
                    .as_deref()
                    .map(TransferLeave::from_db)
                    .transpose()
                    .map_err(query_failed("decode who left a transfer"))?;
                let status = SalaryPaymentStatus::of(true, place.as_deref())
                    .map_err(query_failed("decode the people of a transfer"))?;
                Ok(PayrollTransferPerson {
                    payslip_id,
                    run_id,
                    month: month_of(month),
                    employee: facts
                        .get(&employee)
                        .cloned()
                        .ok_or_else(AppError::internal)?,
                    amount: Money::from_halalas(amount),
                    status: left.is_none().then_some(status),
                    left,
                    left_at: left_at.map(Timestamp::from_datetime),
                })
            },
        )
        .collect::<Result<Vec<_>, AppError>>()?;
    people.sort_by(|a, b| {
        let key = |p: &PayrollTransferPerson| (p.employee.employee_code.clone(), p.month.clone());
        key(a).cmp(&key(b))
    });
    Ok(people)
}

// --- write one ----------------------------------------------------------------------------------

/// A transfer that is made now.
struct New<'a> {
    way: SalaryPaymentWay,
    planned_on: Option<NaiveDate>,
    /// PAID with these, and what was written about it.
    paid: Option<(&'a PaymentFields, Option<&'a str>)>,
    /// The key of the form and the hash of what it asked; `None` = recorded singly.
    form: Option<(Uuid, &'a [u8])>,
}

/// Writes a transfer and its people. The caller holds the lock of the run.
async fn insert(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    run_id: Uuid,
    new: &New<'_>,
    amounts: &[&Amount],
) -> Result<Uuid, AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    // One number after the other; held until the end of the transaction.
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended('payroll_transfers:' || $1::text, 0))",
    )
    .bind(tenant)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("lock the numbers of transfers"))?;
    let (fields, reason) = new.paid.unzip();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO payroll_transfers \
           (tenant_id, number, run_id, way, state, recorded_singly, planned_on, paid_on, reference, reason, idempotency_key, \
            request_hash, created_by_membership_id, paid_by_membership_id, paid_at) \
         SELECT $1, 1 + COALESCE((SELECT max(t.number) FROM payroll_transfers t WHERE t.tenant_id = $1), 0), $2, $3, \
                CASE WHEN $6::date IS NULL THEN 'PREPARED' ELSE 'PAID' END, $4, $5::date, $6::date, $7::text, $8::text, \
                $9::uuid, $10::bytea, $11::uuid, CASE WHEN $6::date IS NULL THEN NULL ELSE $11::uuid END, \
                CASE WHEN $6::date IS NULL THEN NULL ELSE clock_timestamp() END \
         RETURNING id",
    )
    .bind(tenant)
    .bind(run_id)
    .bind(new.way.db_value())
    .bind(new.form.is_none())
    .bind(new.planned_on)
    .bind(fields.map(|fields| fields.paid_on))
    .bind(fields.and_then(PaymentFields::reference))
    .bind(reason.flatten())
    .bind(new.form.map(|(key, _)| key))
    .bind(new.form.map(|(_, hash)| hash))
    .bind(caller.principal.membership_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(|error| {
        // The same key at another run at the same moment: the numbers cannot meet.
        let taken = error
            .as_database_error()
            .is_some_and(|e| e.is_unique_violation());
        if taken {
            key_reused()
        } else {
            query_failed("make a transfer")(error)
        }
    })?;
    let payslips: Vec<Uuid> = amounts.iter().map(|amount| amount.payslip_id).collect();
    let added = sqlx::query(
        "INSERT INTO payroll_transfer_people (tenant_id, transfer_id, run_id, employee_id, payslip_id, amount) \
         SELECT tenant_id, $2, run_id, employee_id, id, net_amount FROM payroll_payslips \
         WHERE tenant_id = $1 AND id = ANY($3)",
    )
    .bind(tenant)
    .bind(id)
    .bind(&payslips)
    .execute(&mut **tx)
    .await
    .map_err(|error| {
        // The second layer under the run's row lock.
        let taken = error
            .as_database_error()
            .is_some_and(|e| e.is_unique_violation());
        if taken {
            refused_people(vec![field_error("payslips", "IN_TRANSFER")])
        } else {
            query_failed("put salaries into a transfer")(error)
        }
    })?;
    if added.rows_affected() != amounts.len() as u64 {
        return Err(AppError::internal());
    }
    Ok(id)
}

/// The PAID transfers of salaries that are recorded for people: one per way of payment. Payslip → transfer.
pub(crate) async fn for_people(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    run: &PayrollRun,
    amounts: &[Amount],
    fields: &PaymentFields,
) -> Result<HashMap<Uuid, Uuid>, AppError> {
    let employees: Vec<Uuid> = amounts.iter().map(|amount| amount.employee_id).collect();
    let ways = ways_of(tx, &employees, run.period_start.as_naive()).await?;
    let mut parts: BTreeMap<SalaryPaymentWay, Vec<&Amount>> = BTreeMap::new();
    for amount in amounts {
        let today = ways
            .get(&amount.employee_id)
            .map_or(SalaryPaymentWay::NoWay, |one| one.way);
        let way = way_recorded(fields.method(), today);
        parts.entry(way).or_default().push(amount);
    }
    let mut made = HashMap::new();
    for (way, amounts) in parts {
        let new = New {
            way,
            planned_on: None,
            paid: Some((fields, fields.method_reason())),
            form: None,
        };
        let id = insert(tx, caller, run.id, &new, &amounts).await?;
        made.extend(amounts.iter().map(|amount| (amount.payslip_id, id)));
    }
    Ok(made)
}

/// The way of a payment that somebody recorded with a method, for a person whose file says `today`.
pub(crate) fn way_recorded(method: PayoutMethod, today: SalaryPaymentWay) -> SalaryPaymentWay {
    match (method, today) {
        (PayoutMethod::Cash, _) => SalaryPaymentWay::Cash,
        (PayoutMethod::Cheque, _) => SalaryPaymentWay::Cheque,
        // By the bank all the same.
        (_, SalaryPaymentWay::Cash | SalaryPaymentWay::NoWay | SalaryPaymentWay::Cheque) => {
            SalaryPaymentWay::Direct
        }
        (_, way) => way,
    }
}

/// Before payments are taken back: the transfers that lose the last of their salaries with them. Those salaries leave as
/// cancelled, so that the transfer keeps whom it had; the others leave by themselves as undone (trigger of 0177).
pub(crate) async fn leave_with(
    tx: &mut TenantTx,
    amounts: &[Amount],
) -> Result<Vec<Uuid>, AppError> {
    let transfers: BTreeSet<Uuid> = amounts.iter().filter_map(|a| a.transfer_id).collect();
    if transfers.is_empty() {
        return Ok(Vec::new());
    }
    let transfers: Vec<Uuid> = transfers.into_iter().collect();
    let runs: Vec<Uuid> = amounts.iter().map(|a| a.run_id).collect();
    let employees: Vec<Uuid> = amounts.iter().map(|a| a.employee_id).collect();
    let emptied: Vec<Uuid> = sqlx::query_scalar(
        "SELECT p.transfer_id FROM payroll_transfer_people p \
         LEFT JOIN UNNEST($3::uuid[], $4::uuid[]) AS x (run_id, employee_id) \
                ON x.run_id = p.run_id AND x.employee_id = p.employee_id \
         WHERE p.tenant_id = $1 AND p.transfer_id = ANY($2) AND p.closed_at IS NULL \
         GROUP BY p.transfer_id HAVING bool_and(x.run_id IS NOT NULL)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&transfers)
    .bind(&runs)
    .bind(&employees)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("find the transfers that end"))?;
    leave(tx, &emptied, None, "CANCELLED").await?;
    Ok(emptied)
}

/// Takes the salaries out of `transfers`: of everybody, or of one person.
async fn leave(
    tx: &mut TenantTx,
    transfers: &[Uuid],
    employee_id: Option<Uuid>,
    as_what: &str,
) -> Result<(), AppError> {
    if transfers.is_empty() {
        return Ok(());
    }
    sqlx::query(
        "UPDATE payroll_transfer_people SET closed_at = clock_timestamp(), closed_as = $4 \
         WHERE tenant_id = $1 AND transfer_id = ANY($2) AND closed_at IS NULL AND ($3::uuid IS NULL OR employee_id = $3)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(transfers)
    .bind(employee_id)
    .bind(as_what)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("take salaries out of a transfer"))?;
    Ok(())
}

/// Ends transfers whose salaries are all free.
pub(crate) async fn mark_cancelled(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    transfers: &[Uuid],
    reason: &str,
) -> Result<(), AppError> {
    if transfers.is_empty() {
        return Ok(());
    }
    sqlx::query(
        "UPDATE payroll_transfers SET state = 'CANCELLED', version = version + 1, cancelled_at = clock_timestamp(), \
         cancelled_by_membership_id = $3, cancel_reason = $4 WHERE tenant_id = $1 AND id = ANY($2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(transfers)
    .bind(caller.principal.membership_id)
    .bind(reason)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("cancel a transfer"))?;
    Ok(())
}

/// Ids, the way and the sum; no reference and no reason.
async fn audit_step(
    tx: &mut TenantTx,
    (caller, meta): (&Caller<'_>, &RequestMeta),
    action: Action,
    (before, after): (Option<&PayrollTransfer>, &PayrollTransfer),
) -> Result<(), AppError> {
    let said = |t: &PayrollTransfer| {
        json!({
            "number": t.number, "run_id": t.run_id, "way": t.way, "state": t.state, "people": t.people,
            "total_amount": t.amount, "planned_on": t.planned_on, "paid_on": t.paid_on,
        })
    };
    audit::record(
        tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action,
            entity_type: "payroll_transfer",
            entity_id: Some(after.id),
            before: before.map(said),
            after: Some(said(after)),
        },
    )
    .await?;
    Ok(())
}

// --- change -------------------------------------------------------------------------------------

/// What was sent about a payment, checked and trimmed.
fn check_paid(
    paid: &PayrollTransferPaid,
    way: SalaryPaymentWay,
    today: NaiveDate,
    month_start: NaiveDate,
) -> Result<(PaymentFields, String), AppError> {
    let mut problems = Vec::new();
    let paid_on = paid.paid_on.as_naive();
    if paid_on > today {
        problems.push(field_error("paid.paid_on", "FUTURE_DATE"));
    } else if paid_on < month_start {
        problems.push(field_error("paid.paid_on", "DATE_BEFORE_MONTH"));
    }
    let reference = trimmed(paid.reference.as_deref());
    if reference
        .as_ref()
        .is_some_and(|text| text.chars().count() > MAX_REFERENCE)
    {
        problems.push(field_error("paid.reference", "TOO_LONG"));
    }
    let reason = paid.reason.trim().to_owned();
    if !REASON.contains(&reason.chars().count()) {
        problems.push(field_error("paid.reason", "LENGTH"));
    }
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }
    let in_cash = way == SalaryPaymentWay::Cash;
    let fields = PaymentFields::of_transfer(in_cash, paid_on, reference, reason.clone());
    Ok((fields, reason))
}

/// From the first day of the run's month to a year after its end.
fn check_planned(planned_on: Option<NaiveDate>, run: &PayrollRun) -> Result<(), AppError> {
    let end = run.period_end.as_naive();
    let last = end
        .with_year(end.year() + 1)
        .unwrap_or(end + chrono::Days::new(366));
    let in_range = |day: NaiveDate| (run.period_start.as_naive()..=last).contains(&day);
    if planned_on.is_none_or(in_range) {
        Ok(())
    } else {
        Err(invalid("planned_on", "OUT_OF_RANGE"))
    }
}

/// Nobody plans to pay on a day that is over. What was paid already may say what had been planned, so old transfers can be
/// recorded as they were.
fn check_ahead(planned_on: Option<NaiveDate>, today: NaiveDate) -> Result<(), AppError> {
    if planned_on.is_some_and(|day| day < today) {
        return Err(invalid("planned_on", "PAST_DATE"));
    }
    Ok(())
}

async fn check_cash(tx: &mut TenantTx, way: SalaryPaymentWay) -> Result<(), AppError> {
    if way == SalaryPaymentWay::Cash && !tenancy::settings::pays_wages_in_cash(tx).await? {
        return Err(invalid("way", "CASH_NOT_EXEMPT"));
    }
    Ok(())
}

/// What one form asked, for a retry of it.
fn hash_of(run_id: Uuid, input: &PayrollTransferInput) -> Vec<u8> {
    let payslips: BTreeMap<Uuid, i32> = input
        .payslips
        .iter()
        .map(|target| (target.payslip_id, target.expected_version))
        .collect();
    let paid = input.paid.as_ref().map(|paid| {
        json!([
            paid.paid_on,
            paid.reason.trim(),
            trimmed(paid.reference.as_deref())
        ])
    });
    let asked = json!([run_id, input.way, payslips, input.planned_on, paid]).to_string();
    ring::digest::digest(&ring::digest::SHA256, asked.as_bytes())
        .as_ref()
        .to_vec()
}

/// The transfer this form made before, if it did; 409 KEY_REUSED when its key was used for something else.
async fn made_before(tx: &mut TenantTx, key: Uuid, hash: &[u8]) -> Result<Option<Uuid>, AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let made: Option<(Uuid, Vec<u8>)> = sqlx::query_as(
        "SELECT id, request_hash FROM payroll_transfers WHERE tenant_id = $1 AND idempotency_key = $2",
    )
    .bind(tenant)
    .bind(key)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find the transfer of a key"))?;
    if let Some((id, asked)) = made {
        return if asked == hash {
            Ok(Some(id))
        } else {
            Err(key_reused())
        };
    }
    let used: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM payroll_payment_events WHERE tenant_id = $1 AND idempotency_key = $2)",
    )
    .bind(tenant)
    .bind(key)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("find the save of a key"))?;
    if used { Err(key_reused()) } else { Ok(None) }
}

/// The amounts of a new transfer, and the caller himself when he is among them. Every refused person is named.
async fn choose(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    run: &PayrollRun,
    input: &PayrollTransferInput,
) -> Result<(Vec<Amount>, Option<Uuid>), AppError> {
    let own = people::directory::employee_of_membership(tx, caller.principal.membership_id).await?;
    let mut amounts: HashMap<Uuid, Amount> = amounts_of(tx, run.id, None)
        .await?
        .into_iter()
        .map(|amount| (amount.payslip_id, amount))
        .collect();
    let employees: Vec<Uuid> = input
        .payslips
        .iter()
        .filter_map(|target| amounts.get(&target.payslip_id))
        .map(|amount| amount.employee_id)
        .collect();
    let ways = ways_of(tx, &employees, run.period_start.as_naive()).await?;
    let mut picked = Vec::with_capacity(input.payslips.len());
    let mut himself = None;
    let (mut wrong, mut refused) = (Vec::new(), Vec::new());
    for (index, target) in input.payslips.iter().enumerate() {
        let field = format!("payslips[{index}]");
        let Some(amount) = amounts.remove(&target.payslip_id) else {
            wrong.push(field_error(field, "NOT_IN_RUN"));
            continue;
        };
        if own == Some(amount.employee_id) {
            himself = own;
            continue;
        }
        let way = ways.get(&amount.employee_id).map(|one| one.way);
        let problem = refusal(
            &amount,
            SalaryPaymentAction::Record,
            target.expected_version,
        )
        .or((way != Some(input.way)).then_some("OTHER_WAY"));
        match problem {
            Some(code) => refused.push(field_error(field, code)),
            None => picked.push(amount),
        }
    }
    if !wrong.is_empty() {
        return Err(AppError::validation(wrong));
    }
    if !refused.is_empty() {
        return Err(refused_people(refused));
    }
    if picked.is_empty() {
        return Err(invalid("payslips", "OWN_SALARY"));
    }
    Ok((picked, himself))
}

/// Needs `payroll.run.manage`. Prepares a transfer of a block, or records it as paid at once: all of its people or nobody,
/// without the caller himself. 404 unknown run; 409 `status` RUN_NOT_LOCKED / NOT_TRACKED; the others see
/// [`PayrollTransferInput`]. Audited.
pub async fn create(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    run_id: Uuid,
    input: &PayrollTransferInput,
) -> Result<PayrollTransferResult, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    on_run(&mut tx, caller, GroupRight::RecordPayments, run_id).await?;
    check_targets_up_to(&input.payslips, MAX_PEOPLE)?;
    if !input.way.can_be_transferred() {
        return Err(invalid("way", "NOT_ALLOWED"));
    }
    let payslips: Vec<Uuid> = input.payslips.iter().map(|t| t.payslip_id).collect();
    let run = lock_runs_of(&mut tx, run_id, &payslips).await?;
    require_tracked(&run)?;
    let hash = hash_of(run_id, input);
    if let Some(made) = made_before(&mut tx, input.idempotency_key, &hash).await? {
        let himself = not_taken(&mut tx, caller, made, &payslips).await?;
        return answer(tx, caller, &run, made, himself).await;
    }
    let month_start = run.period_start.as_naive();
    let planned_on = input.planned_on.map(|day| day.as_naive());
    check_planned(planned_on, &run)?;
    if input.paid.is_none() {
        check_ahead(planned_on, module.today())?;
    }
    let paid = input
        .paid
        .as_ref()
        .map(|paid| check_paid(paid, input.way, module.today(), month_start))
        .transpose()?;
    check_cash(&mut tx, input.way).await?;
    let (amounts, himself) = choose(&mut tx, caller, &run, input).await?;
    let new = New {
        way: input.way,
        planned_on,
        paid: paid
            .as_ref()
            .map(|(fields, reason)| (fields, Some(reason.as_str()))),
        form: Some((input.idempotency_key, &hash)),
    };
    let all: Vec<&Amount> = amounts.iter().collect();
    let id = insert(&mut tx, caller, run_id, &new, &all).await?;
    let (_, now) = shown(&mut tx, caller, id).await?;
    audit_step(&mut tx, (caller, meta), TRANSFER_CREATED, (None, &now)).await?;
    if let Some((fields, _)) = paid {
        let key = Some(input.idempotency_key);
        let who = (caller, meta);
        pay_all(
            &mut tx,
            who,
            module.today(),
            &run,
            id,
            &amounts,
            fields,
            key,
        )
        .await?;
    }
    answer(tx, caller, &run, id, himself).await
}

/// Records every salary of a PAID transfer as paid, and tells the task engine how the run stands.
#[expect(
    clippy::too_many_arguments,
    reason = "one save: who, when, the run, the transfer and what is paid"
)]
async fn pay_all(
    tx: &mut TenantTx,
    who: (&Caller<'_>, &RequestMeta),
    today: NaiveDate,
    run: &PayrollRun,
    transfer_id: Uuid,
    amounts: &[Amount],
    fields: PaymentFields,
    key: Option<Uuid>,
) -> Result<(), AppError> {
    let payslips = amounts.iter().map(|amount| amount.payslip_id);
    let transfers = payslips.clone().map(|id| (id, transfer_id)).collect();
    let save = Save {
        payment: Some(fields),
        ..Save::new(run.id, SalaryPaymentEventKind::Recorded, payslips)
    };
    let paid = Paid {
        amounts,
        transfers: &transfers,
        key,
    };
    payments::pay_out(tx, who, today, &save, paid).await?;
    receipts::tell_state(tx, who.0, run, &save.payslips).await?;
    Ok(())
}

/// The caller himself, when his payslip is one of `payslips` and the transfer does not have it.
async fn not_taken(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    transfer_id: Uuid,
    payslips: &[Uuid],
) -> Result<Option<Uuid>, AppError> {
    let own = people::directory::employee_of_membership(tx, caller.principal.membership_id).await?;
    sqlx::query_scalar(
        "SELECT p.employee_id FROM payroll_payslips p WHERE p.tenant_id = $1 AND p.id = ANY($2) AND p.employee_id = $3 \
           AND NOT EXISTS (SELECT 1 FROM payroll_transfer_people m WHERE m.tenant_id = p.tenant_id AND m.transfer_id = $4 \
             AND m.run_id = p.run_id AND m.employee_id = p.employee_id) LIMIT 1",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(payslips)
    .bind(own)
    .bind(transfer_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find who was left out of a transfer"))
}

/// A transfer as it is now.
async fn shown(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    id: Uuid,
) -> Result<(Rights, PayrollTransfer), AppError> {
    let rights = Rights::of(tx, caller).await?;
    let found = one(tx, rights.own, id).await?;
    let now = show(tx, &rights, vec![found])
        .await?
        .pop()
        .ok_or_else(AppError::internal)?;
    Ok((rights, now))
}

/// Ends the transaction with the transfer and the page of its run.
async fn answer(
    mut tx: TenantTx,
    caller: &Caller<'_>,
    run: &PayrollRun,
    id: Uuid,
    himself: Option<Uuid>,
) -> Result<PayrollTransferResult, AppError> {
    let (rights, transfer) = shown(&mut tx, caller, id).await?;
    let names = match himself {
        Some(one) => people::insights::refs_by_employee_or_membership(&mut tx, &[one]).await?,
        None => HashMap::new(),
    };
    let left_out = himself
        .and_then(|one| names.get(&one).cloned())
        .into_iter()
        .collect();
    let page = payment_blocks::build(&mut tx, &rights, run).await?;
    tx.commit().await?;
    Ok(PayrollTransferResult {
        transfer,
        left_out,
        page,
    })
}

/// The transfer with its run, both locked for a change. The runs of its salaries are locked first and always, so the
/// transfer cannot change between.
async fn hold(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    transfer_id: Uuid,
) -> Result<(PayrollRun, Stored), AppError> {
    let run_id = may(tx, caller, GroupRight::RecordPayments, transfer_id).await?;
    let payslips: Vec<Uuid> = sqlx::query_scalar(
        "SELECT payslip_id FROM payroll_transfer_people WHERE tenant_id = $1 AND transfer_id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(transfer_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the payslips of a transfer"))?;
    let run = lock_runs_of(tx, run_id, &payslips).await?;
    let own = people::directory::employee_of_membership(tx, caller.principal.membership_id).await?;
    Ok((run, one(tx, own, transfer_id).await?))
}

fn stale() -> AppError {
    conflict(
        "Someone else changed this transfer. Read it again.",
        "expected_version",
        "STALE",
    )
}

fn require_prepared(transfer: &Stored) -> Result<(), AppError> {
    if transfer.state == PayrollTransferState::Prepared {
        return Ok(());
    }
    Err(conflict(
        "This transfer is not waiting to be paid.",
        "state",
        "NOT_PREPARED",
    ))
}

/// The salaries a live transfer has now.
async fn held_by(
    tx: &mut TenantTx,
    run_id: Uuid,
    transfer_id: Uuid,
) -> Result<Vec<Amount>, AppError> {
    let mut amounts = amounts_of(tx, run_id, None).await?;
    amounts.retain(|amount| amount.transfer_id == Some(transfer_id));
    Ok(amounts)
}

/// Needs `payroll.run.manage`. Marks a PREPARED transfer paid. The caller's own salary leaves it and is named in the answer.
/// 404 unknown transfer; 409 `state` NOT_PREPARED, `expected_version` STALE, `people` OWN_SALARY_IN_FILE; 400 `people`
/// OWN_SALARY, `way` CASH_NOT_EXEMPT.
/// The same answer for the same save sent again. Audited.
pub async fn pay(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    transfer_id: Uuid,
    input: &PayrollTransferPayInput,
) -> Result<PayrollTransferResult, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let (run, transfer) = hold(&mut tx, caller, transfer_id).await?;
    let me = caller.principal.membership_id;
    let own = people::directory::employee_of_membership(&mut tx, me).await?;
    let month_start = run.period_start.as_naive();
    let (fields, reason) = check_paid(&input.paid, transfer.way, module.today(), month_start)?;
    let repeated = transfer.state == PayrollTransferState::Paid
        && !transfer.recorded_singly
        && i64::from(transfer.version) == i64::from(input.expected_version) + 1
        && transfer.paid.is_some_and(|(by, _)| by == me)
        && transfer.paid_on == Some(fields.paid_on)
        && transfer.reference.as_deref() == fields.reference()
        && transfer.reason.as_deref() == Some(reason.as_str());
    if repeated {
        let himself = own_left(&mut tx, transfer_id, own).await?;
        return answer(tx, caller, &run, transfer_id, himself).await;
    }
    require_prepared(&transfer)?;
    if transfer.version != input.expected_version {
        return Err(stale());
    }
    check_cash(&mut tx, transfer.way).await?;
    let (mine, others): (Vec<Amount>, Vec<Amount>) = held_by(&mut tx, run.id, transfer_id)
        .await?
        .into_iter()
        .partition(|amount| own == Some(amount.employee_id));
    if others.is_empty() {
        return Err(invalid("people", "OWN_SALARY"));
    }
    if own_in_file(&transfer) {
        return Err(conflict(
            "Your own salary is in the bank file of this transfer: somebody else marks it paid.",
            "people",
            "OWN_SALARY_IN_FILE",
        ));
    }
    let himself = own.filter(|_| !mine.is_empty());
    if himself.is_some() {
        leave(&mut tx, &[transfer_id], himself, "OWN_SALARY").await?;
    }
    let (_, before) = shown(&mut tx, caller, transfer_id).await?;
    sqlx::query(
        "UPDATE payroll_transfers SET state = 'PAID', version = version + 1, paid_on = $3, reference = $4, reason = $5, \
         paid_by_membership_id = $6, paid_at = clock_timestamp() WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(transfer_id)
    .bind(fields.paid_on)
    .bind(fields.reference())
    .bind(&reason)
    .bind(me)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("mark a transfer paid"))?;
    let (_, after) = shown(&mut tx, caller, transfer_id).await?;
    let steps = (Some(&before), &after);
    audit_step(&mut tx, (caller, meta), TRANSFER_PAID, steps).await?;
    let (who, today) = ((caller, meta), module.today());
    pay_all(
        &mut tx,
        who,
        today,
        &run,
        transfer_id,
        &others,
        fields,
        None,
    )
    .await?;
    answer(tx, caller, &run, transfer_id, himself).await
}

/// The caller, when his own salary left this transfer as it was paid.
async fn own_left(
    tx: &mut TenantTx,
    transfer_id: Uuid,
    own: Option<Uuid>,
) -> Result<Option<Uuid>, AppError> {
    sqlx::query_scalar(
        "SELECT employee_id FROM payroll_transfer_people \
         WHERE tenant_id = $1 AND transfer_id = $2 AND employee_id = $3 AND closed_as = 'OWN_SALARY' LIMIT 1",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(transfer_id)
    .bind(own)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find who left a transfer"))
}

/// Needs `payroll.run.manage`. Cancels a PREPARED or PAID transfer: all of it or nothing. 404 unknown transfer; 409 `state`
/// CANCELLED, `expected_version` STALE, `acknowledge_bank_file` BANK_FILE_EXPORTED; 409 `people[<employee id>]` RECEIVED_BY_EMPLOYEE, RECEIPT_RECORDED, LOAN_REPAID; 400
/// `people` OWN_SALARY (a paid one has the caller's own salary). Audited.
pub async fn cancel(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    transfer_id: Uuid,
    input: &PayrollTransferCancelInput,
) -> Result<PayrollTransferResult, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let (run, transfer) = hold(&mut tx, caller, transfer_id).await?;
    let reason = input.reason.trim();
    if !REASON.contains(&reason.chars().count()) {
        return Err(invalid("reason", "LENGTH"));
    }
    if transfer.state == PayrollTransferState::Cancelled {
        return Err(conflict(
            "This transfer is cancelled already.",
            "state",
            "CANCELLED",
        ));
    }
    if transfer.version != input.expected_version {
        return Err(stale());
    }
    let (_, before) = shown(&mut tx, caller, transfer_id).await?;
    let paid = transfer.state == PayrollTransferState::Paid;
    if !paid && transfer.file_exported_at.is_some() && !input.acknowledge_bank_file {
        return Err(conflict(
            "The bank file of this transfer was made and may be at the bank. Say so to cancel it.",
            "acknowledge_bank_file",
            crate::reopen::BANK_FILE_EXPORTED,
        ));
    }
    if paid && transfer.has_own {
        return Err(invalid("people", "OWN_SALARY"));
    }
    let amounts = if paid {
        held_by(&mut tx, run.id, transfer_id).await?
    } else {
        Vec::new()
    };
    let person = |employee: Uuid, code| field_error(format!("people[{employee}]"), code);
    let refused: Vec<_> = amounts
        .iter()
        .filter_map(|amount| {
            refusal(amount, SalaryPaymentAction::Undo, amount.version)
                .map(|code| person(amount.employee_id, code))
        })
        .collect();
    if !refused.is_empty() {
        return Err(refused_people(refused));
    }
    if amounts.is_empty() {
        leave(&mut tx, &[transfer_id], None, "CANCELLED").await?;
        mark_cancelled(&mut tx, caller, &[transfer_id], reason).await?;
    } else {
        // As every single undo; the transfer loses all of its salaries, so it ends with them.
        let payslips = amounts.iter().map(|amount| amount.payslip_id);
        let save = Save {
            reason: Some(reason.to_owned()),
            ..Save::new(run.id, SalaryPaymentEventKind::Undone, payslips)
        };
        let repaid = payments::take_back(&mut tx, (caller, meta), &save, None, &amounts).await?;
        if !repaid.is_empty() {
            let refused = repaid.into_iter().map(|one| person(one, LOAN_REPAID));
            return Err(refused_people(refused.collect()));
        }
        receipts::tell_state(&mut tx, caller, &run, &save.payslips).await?;
    }
    let (_, after) = shown(&mut tx, caller, transfer_id).await?;
    let steps = (Some(&before), &after);
    audit_step(&mut tx, (caller, meta), TRANSFER_CANCELLED, steps).await?;
    answer(tx, caller, &run, transfer_id, None).await
}

/// Needs `payroll.run.manage`. Another planned day for a PREPARED transfer, or none. 404 unknown transfer; 409 `state`
/// NOT_PREPARED, `expected_version` STALE; 400 `planned_on` OUT_OF_RANGE, PAST_DATE. Audited.
pub async fn change_day(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    transfer_id: Uuid,
    input: &PayrollTransferDayInput,
) -> Result<PayrollTransferResult, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let (run, transfer) = hold(&mut tx, caller, transfer_id).await?;
    let planned_on = input.planned_on.map(|day| day.as_naive());
    check_planned(planned_on, &run)?;
    require_prepared(&transfer)?;
    if transfer.version != input.expected_version {
        return Err(stale());
    }
    if planned_on != transfer.planned_on {
        check_ahead(planned_on, module.today())?;
    }
    let (_, before) = shown(&mut tx, caller, transfer_id).await?;
    sqlx::query(
        "UPDATE payroll_transfers SET planned_on = $3, version = version + 1 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(transfer_id)
    .bind(planned_on)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("change the day of a transfer"))?;
    let (_, after) = shown(&mut tx, caller, transfer_id).await?;
    let steps = (Some(&before), &after);
    audit_step(&mut tx, (caller, meta), TRANSFER_DAY_CHANGED, steps).await?;
    answer(tx, caller, &run, transfer_id, None).await
}

// --- the bank file and the reopening ------------------------------------------------------------

/// Locks the runs of a transfer in the order of every payment, before its bank file is made: each of them is marked as exported.
pub(crate) async fn lock_for_file(
    tx: &mut TenantTx,
    run_id: Uuid,
    transfer_id: Uuid,
) -> Result<(), AppError> {
    let payslips: Vec<Uuid> = sqlx::query_scalar(
        "SELECT p.payslip_id FROM payroll_transfer_people p \
         JOIN payroll_transfers t ON t.tenant_id = p.tenant_id AND t.id = p.transfer_id \
         WHERE p.tenant_id = $1 AND p.transfer_id = $2 AND t.run_id = $3 AND p.closed_at IS NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(transfer_id)
    .bind(run_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the payslips of a bank file"))?;
    lock_runs_of(tx, run_id, &payslips).await?;
    Ok(())
}

/// A PREPARED transfer whose bank file is made.
pub(crate) struct ForFile {
    /// Whose salaries it pays: run of the payslip → employees.
    pub by_run: BTreeMap<Uuid, BTreeSet<Uuid>>,
    pub before: Option<FileBefore>,
}

/// Its bank file was made before.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FileBefore {
    /// The value date and the kind of money of the one made last; None = made before they were kept.
    pub of: Option<(NaiveDate, WageType)>,
}

/// Whose salaries the bank file of a PREPARED transfer pays, and the file before. 400 `transfer_id` NOT_IN_RUN; 409 `transfer_id`
/// NOT_PREPARED. The caller holds the lock of the run.
pub(crate) async fn for_file(
    tx: &mut TenantTx,
    run_id: Uuid,
    transfer_id: Uuid,
) -> Result<ForFile, AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let found: Option<(String, bool, Option<NaiveDate>, Option<String>)> = sqlx::query_as(
        "SELECT state, file_exported_at IS NOT NULL, file_value_date, file_wage_type FROM payroll_transfers \
         WHERE tenant_id = $1 AND id = $2 AND run_id = $3",
    )
    .bind(tenant)
    .bind(transfer_id)
    .bind(run_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find the transfer of a bank file"))?;
    let Some((state, made_before, day, kind)) = found else {
        return Err(invalid("transfer_id", "NOT_IN_RUN"));
    };
    if state != PayrollTransferState::Prepared.db_value() {
        return Err(conflict(
            "The bank file is made of a transfer that is not paid yet.",
            "transfer_id",
            "NOT_PREPARED",
        ));
    }
    let people: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT run_id, employee_id FROM payroll_transfer_people \
         WHERE tenant_id = $1 AND transfer_id = $2 AND closed_at IS NULL",
    )
    .bind(tenant)
    .bind(transfer_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read whom a bank file pays"))?;
    let mut by_run: BTreeMap<Uuid, BTreeSet<Uuid>> = BTreeMap::new();
    for (run, employee) in people {
        by_run.entry(run).or_default().insert(employee);
    }
    let of = day.zip(kind.as_deref().and_then(WageType::from_db));
    Ok(ForFile {
        by_run,
        before: made_before.then_some(FileBefore { of }),
    })
}

/// The bank file of this transfer was made now, without `left_out` (run of the payslip, employee): they leave it. They are stored
/// as CANCELLED and told apart by their time, before that of the file ([`people_of`]). Who read it with them reads it again.
pub(crate) async fn file_made(
    tx: &mut TenantTx,
    transfer_id: Uuid,
    (value_date, wage_type): (NaiveDate, WageType),
    left_out: &[(Uuid, Uuid)],
) -> Result<(), AppError> {
    let (runs, employees): (Vec<Uuid>, Vec<Uuid>) = left_out.iter().copied().unzip();
    sqlx::query(
        "UPDATE payroll_transfer_people p SET closed_at = clock_timestamp(), closed_as = 'CANCELLED' \
         FROM UNNEST($3::uuid[], $4::uuid[]) AS x (run_id, employee_id) \
         WHERE p.tenant_id = $1 AND p.transfer_id = $2 AND p.closed_at IS NULL \
           AND p.run_id = x.run_id AND p.employee_id = x.employee_id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(transfer_id)
    .bind(&runs)
    .bind(&employees)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("take out whom a bank file leaves out"))?;
    sqlx::query(
        "UPDATE payroll_transfers SET file_exported_at = clock_timestamp(), version = version + $3, \
                file_value_date = $4, file_wage_type = $5 \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(transfer_id)
    .bind(i32::from(!left_out.is_empty()))
    .bind(value_date)
    .bind(wage_type.db_value())
    .execute(&mut **tx)
    .await
    .map_err(query_failed("record the bank file of a transfer"))?;
    Ok(())
}

/// A live transfer has a salary of this run or waits at it: the run stays locked (also a trigger of 0177).
pub(crate) async fn any_live(tx: &mut TenantTx, run_id: Uuid) -> Result<bool, AppError> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM payroll_transfer_people p WHERE p.tenant_id = $1 AND p.run_id = $2 \
                          AND p.closed_at IS NULL) \
             OR EXISTS (SELECT 1 FROM payroll_transfers t WHERE t.tenant_id = $1 AND t.run_id = $2 AND t.state = 'PREPARED')",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("find the live transfers of a run"))
}

/// Needs `payroll.run.read`. The payment page of a LOCKED run. 404 unknown run; 409 RUN_NOT_LOCKED.
pub async fn blocks(
    module: &Payroll,
    caller: &Caller<'_>,
    run_id: Uuid,
) -> Result<RunPaymentBlocks, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    on_run(&mut tx, caller, GroupRight::View, run_id).await?;
    let run = load(&mut tx, run_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    let rights = Rights::of(&mut tx, caller).await?;
    let page = payment_blocks::build(&mut tx, &rights, &run).await?;
    tx.commit().await?;
    Ok(page)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_retry_of_a_form_is_the_same_whatever_the_order_of_its_people() {
        let target = |n: u128| SalaryPaymentTarget {
            payslip_id: Uuid::from_u128(n),
            expected_version: 0,
        };
        let form = |payslips, reason: &str| PayrollTransferInput {
            way: SalaryPaymentWay::Direct,
            payslips,
            planned_on: None,
            paid: Some(PayrollTransferPaid {
                paid_on: CivilDate::from_naive(NaiveDate::from_ymd_opt(2027, 1, 1).unwrap()),
                reason: reason.to_owned(),
                reference: None,
            }),
            idempotency_key: Uuid::from_u128(1),
        };
        let run = Uuid::from_u128(7);
        let one = hash_of(run, &form(vec![target(1), target(2)], "Synthetic reason"));
        assert_eq!(one.len(), 32);
        assert_eq!(
            one,
            hash_of(run, &form(vec![target(2), target(1)], " Synthetic reason "))
        );
        assert_ne!(
            one,
            hash_of(run, &form(vec![target(2), target(1)], "Another reason"))
        );
        assert_ne!(
            one,
            hash_of(run, &form(vec![target(1)], "Synthetic reason"))
        );
    }

    #[test]
    fn a_number_is_searched_with_or_without_its_sign() {
        assert_eq!(number_in("12"), Some(12));
        assert_eq!(number_in("#12"), Some(12));
        for other in ["", "#", "TRX-12", "-12", "99999999999999999999"] {
            assert_eq!(number_in(other), None, "{other}");
        }
    }

    #[test]
    fn a_payment_by_bank_is_never_in_the_block_of_cash() {
        use SalaryPaymentWay::{Abroad, Cash, Direct, NoWay, WageFile};
        let bank = PayoutMethod::BankTransfer;
        for (method, today, way) in [
            (bank, WageFile, WageFile),
            (bank, Abroad, Abroad),
            (bank, Cash, Direct),
            (bank, NoWay, Direct),
            (PayoutMethod::Cash, WageFile, Cash),
            (PayoutMethod::Cheque, WageFile, SalaryPaymentWay::Cheque),
        ] {
            assert_eq!(way_recorded(method, today), way, "{method:?} {today:?}");
        }
    }
}
