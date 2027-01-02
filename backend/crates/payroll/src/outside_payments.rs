//! What was paid by hand outside a locked run (T-0280 S3m-3, migration 0148): who got which item, when, and who says so.
//!
//! - **What it is about.** Every amount in `facts.outside_run` of a payslip, whatever it is for: one person and one code of one
//!   run. Entries of the same code are one amount, their sum. People the run leaves out are here too: leaving somebody out stops
//!   his salary only.
//! - **Nothing is paid until somebody says so.** No record = due. The system sends no money and changes no run, payslip or total.
//! - **Only a LOCKED run.** Before, an amount can still change and nobody approved it. The day of payment may be earlier. While a
//!   record stands the run is not reopened ([`crate::reopen`], and a trigger).
//! - **Taken back** with a reason: the amount is due again and the record stays in the history.
//! - A right of its own, [`GroupRight::PayOutside`]; nobody records or takes back an amount of his own,
//!   the account owner excepted.
//! - Lock order: the run. Every change holds its row lock, so two people wait for each other.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use access::{Caller, DefaultRole};
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Duration, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, ErrorCode, FieldError, Money, Timestamp};
use people::insights::EmployeeRef;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::entry_names;
use crate::group_rights::{GroupRight, may_on_run, on_run};
use crate::payments::{MAX_PAYMENTS, REASON, key_reused, names_of, trimmed};
use crate::payslips::{Payslip, PayslipEmployee, payslips_of};
use crate::runs::{PayrollRun, RunStatus, load, lock_status};
use crate::{Payroll, conflict, field_error, invalid, query_failed};

pub const OUTSIDE_PAYMENT_RECORDED: Action = Action::new("payroll.outside_payment.record");
pub const OUTSIDE_PAYMENT_TAKEN_BACK: Action = Action::new("payroll.outside_payment.take_back");

const MAX_REFERENCE: usize = 60;
/// A day of payment further back than this before the month is a slip of the pen.
const EARLIEST_DAYS: i64 = 366;

/// Where one amount outside the run is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OutsidePaymentStatus {
    /// Nobody recorded that it was paid.
    Due,
    /// Recorded as paid by hand.
    Paid,
    /// Zero or below: nothing is handed over.
    NothingToPay,
}

/// What the caller may do with one amount now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OutsidePaymentAction {
    Record,
    TakeBack,
}

/// One record that an amount was paid by hand.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct OutsidePayment {
    /// Send it to take the record back.
    pub id: Uuid,
    /// Halalas, > 0.
    pub amount: Money,
    pub paid_on: CivilDate,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub reference: Option<String>,
    pub recorded_at: Timestamp,
    pub recorded_by_membership_id: Uuid,
    /// The person behind it; null for a user without an employee record.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub recorded_by: Option<EmployeeRef>,
    /// Null while the record stands.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub taken_back: Option<OutsidePaymentTakenBack>,
}

/// Who took a record back, when and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct OutsidePaymentTakenBack {
    pub at: Timestamp,
    pub by_membership_id: Uuid,
    /// Null for a user without an employee record.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub by: Option<EmployeeRef>,
    pub reason: String,
}

/// One item that one person gets outside the run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct OutsidePaymentItem {
    /// As in the payslip list of the run.
    pub employee: PayslipEmployee,
    /// As in `facts.outside_run` of his payslip.
    pub code: String,
    /// Its name when the run was calculated; as it is now for an item that is no longer in the payslip.
    pub name_ar: String,
    pub name_en: String,
    /// The sum of this item for him in this run, in halalas. 0 when only records that were taken back are left of it.
    pub amount: Money,
    pub status: OutsidePaymentStatus,
    /// PAID only.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub payment: Option<OutsidePayment>,
    /// The records that were taken back, newest first.
    pub taken_back: Vec<OutsidePayment>,
    /// Empty for a reader, for his own amount (the account owner excepted) and when there is nothing to do.
    pub allowed_actions: Vec<OutsidePaymentAction>,
    /// The caller's own amount: somebody else records it, unless he is the account owner.
    pub is_own: bool,
}

/// How many items and their sum.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct OutsidePaymentSum {
    pub items: i64,
    pub amount: Money,
}

impl OutsidePaymentSum {
    fn add(&mut self, amount: Money) {
        self.items += 1;
        self.amount = Money::from_halalas(self.amount.halalas() + amount.halalas());
    }
}

/// What is paid by hand outside a locked run, and how far that is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct OutsidePayments {
    pub run_id: Uuid,
    /// `YYYY-MM`.
    pub month: String,
    pub due: OutsidePaymentSum,
    pub paid: OutsidePaymentSum,
    /// Everybody, by employee code, then by item. Empty when the run has nothing outside it.
    pub items: Vec<OutsidePaymentItem>,
}

/// One amount to record, as the caller saw it.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct OutsidePaymentTarget {
    pub employee_id: Uuid,
    /// `code` of the item.
    pub code: String,
    /// `amount` of the item on the screen.
    pub expected_amount: Money,
}

/// The same day and reference for one amount or several. All of them or none. The money was handed over BEFORE this is saved.
/// Refusals name the amount as `items[n]`: 400 OWN_AMOUNT, NOT_IN_RUN, DUPLICATE; 409 ALREADY_PAID, NOTHING_TO_PAY, STALE (another
/// amount than `expected_amount`). 400 `items` REQUIRED (an empty list) or TOO_MANY.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct OutsidePaymentInput {
    /// 1–500 amounts.
    pub items: Vec<OutsidePaymentTarget>,
    /// Today in Saudi Arabia or earlier (FUTURE_DATE), also before the month; not more than 366 days before it (TOO_EARLY).
    pub paid_on: CivilDate,
    /// The number of the transfer or receipt, up to 60 characters (TOO_LONG).
    pub reference: Option<String>,
    /// A UUID made once per opened form and sent again with every retry: stored once, and a repeat answers with the amounts as
    /// they are now. With other content: 409 `idempotency_key` KEY_REUSED.
    pub idempotency_key: Uuid,
}

/// Takes records back: the amounts are due again. It brings no money back. All of them or none. Refusals name the record as
/// `payment_ids[n]`: 400 OWN_AMOUNT, NOT_IN_RUN, DUPLICATE; 409 STALE when it was taken back already. Sent again by the same
/// member with the same reason it changes nothing.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct OutsidePaymentTakeBackInput {
    /// 1–500 records. 400 `payment_ids` REQUIRED or TOO_MANY.
    pub payment_ids: Vec<Uuid>,
    /// 10–300 characters (LENGTH).
    pub reason: String,
}

// --- what stands --------------------------------------------------------------------------------

/// One item of one person, from the payslip.
struct Amount {
    name_ar: String,
    name_en: String,
    amount: i64,
}

type Key = (Uuid, String);

/// The amounts outside the run: one per person and code. Two entries of one code are one amount.
fn amounts_of(payslips: &[Payslip]) -> BTreeMap<Key, Amount> {
    let mut amounts: BTreeMap<Key, Amount> = BTreeMap::new();
    for slip in payslips {
        for one in &slip.facts.outside_run {
            amounts
                .entry((slip.employee_id, one.code.clone()))
                .or_insert_with(|| Amount {
                    name_ar: one.name_ar.clone(),
                    name_en: one.name_en.clone(),
                    amount: 0,
                })
                .amount += one.amount;
        }
    }
    amounts
}

/// A record as stored, nobody named yet.
struct Stored {
    id: Uuid,
    employee_id: Uuid,
    code: String,
    amount: i64,
    paid_on: NaiveDate,
    reference: Option<String>,
    key: Uuid,
    recorded_by: Uuid,
    recorded_at: DateTime<Utc>,
    taken_back: Option<(DateTime<Utc>, Uuid, String)>,
}

fn to_stored(row: &sqlx::postgres::PgRow) -> Result<Stored, sqlx::Error> {
    let at: Option<DateTime<Utc>> = row.try_get("taken_back_at")?;
    let by: Option<Uuid> = row.try_get("taken_back_by_membership_id")?;
    let reason: Option<String> = row.try_get("taken_back_reason")?;
    Ok(Stored {
        id: row.try_get("id")?,
        employee_id: row.try_get("employee_id")?,
        code: row.try_get("code")?,
        amount: row.try_get("amount")?,
        paid_on: row.try_get("paid_on")?,
        reference: row.try_get("reference")?,
        key: row.try_get("idempotency_key")?,
        recorded_by: row.try_get("recorded_by_membership_id")?,
        recorded_at: row.try_get("recorded_at")?,
        taken_back: at
            .zip(by)
            .zip(reason)
            .map(|((at, by), reason)| (at, by, reason)),
    })
}

/// Every record of the run, newest first.
async fn stored_of(tx: &mut TenantTx, run_id: Uuid) -> Result<Vec<Stored>, AppError> {
    sqlx::query(
        "SELECT id, employee_id, code, amount, paid_on, reference, idempotency_key, recorded_by_membership_id, recorded_at, \
                taken_back_at, taken_back_by_membership_id, taken_back_reason \
         FROM payroll_outside_payments WHERE tenant_id = $1 AND run_id = $2 ORDER BY recorded_at DESC, id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read what was paid by hand"))?
    .iter()
    .map(to_stored)
    .collect::<Result<_, _>>()
    .map_err(query_failed("decode what was paid by hand"))
}

fn shown(stored: Stored, names: &HashMap<Uuid, EmployeeRef>) -> OutsidePayment {
    OutsidePayment {
        id: stored.id,
        amount: Money::from_halalas(stored.amount),
        paid_on: CivilDate::from_naive(stored.paid_on),
        reference: stored.reference,
        recorded_at: Timestamp::from_datetime(stored.recorded_at),
        recorded_by_membership_id: stored.recorded_by,
        recorded_by: names.get(&stored.recorded_by).cloned(),
        taken_back: stored
            .taken_back
            .map(|(at, by, reason)| OutsidePaymentTakenBack {
                at: Timestamp::from_datetime(at),
                by_membership_id: by,
                by: names.get(&by).cloned(),
                reason,
            }),
    }
}

fn not_locked() -> AppError {
    conflict(
        "What is paid outside the run can be recorded only after the payroll run is locked.",
        "status",
        "RUN_NOT_LOCKED",
    )
}

/// The employee whose amounts the caller may not touch: himself. Nobody for the account owner.
async fn barred_from(
    tx: &mut TenantTx,
    member: Uuid,
    own: Option<Uuid>,
) -> Result<Option<Uuid>, AppError> {
    if own.is_none() {
        return Ok(None);
    }
    let owner = access::roles::find_role(tx, DefaultRole::Owner.code()).await?;
    let roles = access::pools::roles_of(tx, member).await?;
    Ok(own.filter(|_| !owner.is_some_and(|role| roles.contains(&role.id))))
}

/// The items that the payslips no longer have, because the run was reopened and changed after the records were taken back: with
/// amount 0 and the name as it is now, so that the history stays readable.
async fn add_gone(
    tx: &mut TenantTx,
    amounts: &mut BTreeMap<Key, Amount>,
    stored: &[Stored],
) -> Result<(), AppError> {
    let gone: BTreeSet<Key> = stored
        .iter()
        .map(|one| (one.employee_id, one.code.clone()))
        .filter(|key| !amounts.contains_key(key))
        .collect();
    if gone.is_empty() {
        return Ok(());
    }
    let own: HashMap<String, (String, Option<String>)> = entry_names::all_remembered(tx)
        .await?
        .into_iter()
        .map(|known| (known.name.0, (known.name.1, known.name.2)))
        .collect();
    for key in gone {
        let (name_ar, name_en) = match (entry_names::label(&key.1), own.get(&key.1)) {
            (Some((ar, en)), _) => (ar.to_owned(), en.to_owned()),
            (None, Some((ar, en))) => (ar.clone(), en.clone().unwrap_or_else(|| ar.clone())),
            (None, None) => (key.1.clone(), key.1.clone()),
        };
        amounts.insert(
            key,
            Amount {
                name_ar,
                name_en,
                amount: 0,
            },
        );
    }
    Ok(())
}

/// The run as it is now. The caller is allowed to see it and the run is LOCKED.
async fn now(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    run: PayrollRun,
) -> Result<OutsidePayments, AppError> {
    let mut amounts = amounts_of(&payslips_of(tx, run.id, None).await?);
    let stored = stored_of(tx, run.id).await?;
    add_gone(tx, &mut amounts, &stored).await?;
    let mut answer = OutsidePayments {
        run_id: run.id,
        month: run.month,
        due: OutsidePaymentSum::default(),
        paid: OutsidePaymentSum::default(),
        items: Vec::with_capacity(amounts.len()),
    };
    if amounts.is_empty() {
        return Ok(answer);
    }
    let member = caller.principal.membership_id;
    let own = people::directory::employee_of_membership(tx, member).await?;
    let barred = barred_from(tx, member, own).await?;
    let records = may_on_run(tx, caller, GroupRight::PayOutside, run.id).await?;
    let members: BTreeSet<Uuid> = stored
        .iter()
        .flat_map(|one| {
            let back = one.taken_back.as_ref().map(|(_, by, _)| *by);
            std::iter::once(one.recorded_by).chain(back)
        })
        .collect();
    let names = names_of(tx, members).await?;
    let mut standing: HashMap<Key, OutsidePayment> = HashMap::new();
    let mut taken_back: HashMap<Key, Vec<OutsidePayment>> = HashMap::new();
    for one in stored {
        let key = (one.employee_id, one.code.clone());
        if one.taken_back.is_some() {
            taken_back.entry(key).or_default().push(shown(one, &names));
        } else {
            standing.insert(key, shown(one, &names));
        }
    }
    let employees: BTreeSet<Uuid> = amounts.keys().map(|(employee, _)| *employee).collect();
    let employees: Vec<Uuid> = employees.into_iter().collect();
    let people: HashMap<Uuid, PayslipEmployee> = people::payroll::row_facts(tx, &employees)
        .await?
        .into_iter()
        .map(|facts| (facts.employee_id, PayslipEmployee::from(facts)))
        .collect();
    for (key, one) in amounts {
        let payment = standing.remove(&key);
        let amount = Money::from_halalas(one.amount);
        let status = match &payment {
            Some(_) => OutsidePaymentStatus::Paid,
            None if one.amount > 0 => OutsidePaymentStatus::Due,
            None => OutsidePaymentStatus::NothingToPay,
        };
        let action = match status {
            OutsidePaymentStatus::Due => {
                answer.due.add(amount);
                Some(OutsidePaymentAction::Record)
            }
            OutsidePaymentStatus::Paid => {
                answer.paid.add(amount);
                Some(OutsidePaymentAction::TakeBack)
            }
            OutsidePaymentStatus::NothingToPay => None,
        };
        let is_own = own == Some(key.0);
        answer.items.push(OutsidePaymentItem {
            employee: people.get(&key.0).cloned().ok_or_else(AppError::internal)?,
            taken_back: taken_back.remove(&key).unwrap_or_default(),
            code: key.1,
            name_ar: one.name_ar,
            name_en: one.name_en,
            amount,
            status,
            payment,
            allowed_actions: action
                .filter(|_| records && barred != Some(key.0))
                .into_iter()
                .collect(),
            is_own,
        });
    }
    answer.items.sort_by(|a, b| {
        (&a.employee.employee_code, a.employee.employee_id, &a.code).cmp(&(
            &b.employee.employee_code,
            b.employee.employee_id,
            &b.code,
        ))
    });
    Ok(answer)
}

/// Needs `payroll.run.read`. 404 unknown run; 409 `status` RUN_NOT_LOCKED.
pub async fn list(
    module: &Payroll,
    caller: &Caller<'_>,
    run_id: Uuid,
) -> Result<OutsidePayments, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    on_run(&mut tx, caller, GroupRight::View, run_id).await?;
    let run = load(&mut tx, run_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    if run.status != RunStatus::Locked {
        return Err(not_locked());
    }
    let answer = now(&mut tx, caller, run).await?;
    tx.commit().await?;
    Ok(answer)
}

/// Whether an amount of the run stands as paid by hand: then it is not reopened.
pub(crate) async fn any_standing(tx: &mut TenantTx, run_id: Uuid) -> Result<bool, AppError> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM payroll_outside_payments \
         WHERE tenant_id = $1 AND run_id = $2 AND taken_back_at IS NULL)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("check what was paid by hand"))
}

// --- change -------------------------------------------------------------------------------------

fn nothing_saved(details: Vec<FieldError>) -> AppError {
    AppError {
        code: ErrorCode::Conflict,
        message: "Nothing was saved: some of these amounts cannot be changed like this now."
            .to_owned(),
        details,
    }
}

/// 400 for an empty list, one that is too long, or one that names something twice.
fn check_list<T: Ord>(field: &str, all: impl ExactSizeIterator<Item = T>) -> Result<(), AppError> {
    if all.len() == 0 {
        return Err(invalid(field, "REQUIRED"));
    }
    if all.len() > MAX_PAYMENTS {
        return Err(invalid(field, "TOO_MANY"));
    }
    let mut seen = BTreeSet::new();
    let twice: Vec<FieldError> = all
        .enumerate()
        .filter_map(|(index, one)| {
            (!seen.insert(one)).then(|| field_error(format!("{field}[{index}]"), "DUPLICATE"))
        })
        .collect();
    if twice.is_empty() {
        Ok(())
    } else {
        Err(AppError::validation(twice))
    }
}

fn check_details(
    input: &OutsidePaymentInput,
    today: NaiveDate,
    month_start: NaiveDate,
) -> Result<Option<String>, AppError> {
    let mut problems = Vec::new();
    let paid_on = input.paid_on.as_naive();
    if paid_on > today {
        problems.push(field_error("paid_on", "FUTURE_DATE"));
    } else if paid_on < month_start - Duration::days(EARLIEST_DAYS) {
        problems.push(field_error("paid_on", "TOO_EARLY"));
    }
    let reference = trimmed(input.reference.as_deref());
    if reference
        .as_ref()
        .is_some_and(|text| text.chars().count() > MAX_REFERENCE)
    {
        problems.push(field_error("reference", "TOO_LONG"));
    }
    if problems.is_empty() {
        Ok(reference)
    } else {
        Err(AppError::validation(problems))
    }
}

/// True when this very form is stored already; 409 KEY_REUSED when its key was used for another one. `here` = the records of the run.
async fn is_repeat(
    tx: &mut TenantTx,
    here: &[Stored],
    input: &OutsidePaymentInput,
    reference: Option<&str>,
) -> Result<bool, AppError> {
    let everywhere: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM payroll_outside_payments WHERE tenant_id = $1 AND idempotency_key = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(input.idempotency_key)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("find the form of a key"))?;
    if everywhere == 0 {
        return Ok(false);
    }
    let sent: BTreeSet<(Uuid, &str, i64)> = input
        .items
        .iter()
        .map(|one| {
            (
                one.employee_id,
                one.code.as_str(),
                one.expected_amount.halalas(),
            )
        })
        .collect();
    let of_key = || here.iter().filter(|one| one.key == input.idempotency_key);
    let stored: BTreeSet<(Uuid, &str, i64)> = of_key()
        .map(|one| (one.employee_id, one.code.as_str(), one.amount))
        .collect();
    let same = sent == stored
        && i64::try_from(stored.len()) == Ok(everywhere)
        && of_key().all(|one| {
            one.paid_on == input.paid_on.as_naive() && one.reference.as_deref() == reference
        });
    if same { Ok(true) } else { Err(key_reused()) }
}

/// The run with its row locked. 404 unknown, 409 not locked for good.
async fn locked_run(tx: &mut TenantTx, run_id: Uuid) -> Result<PayrollRun, AppError> {
    let run = lock_status(tx, run_id).await?;
    if run.status == RunStatus::Locked {
        Ok(run)
    } else {
        Err(not_locked())
    }
}

/// Ids, the sum and the day; no reference, no reason.
async fn log(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    action: Action,
    run_id: Uuid,
    amounts: &[(Uuid, &str, i64)],
    paid_on: Option<CivilDate>,
) -> Result<(), AppError> {
    let employees: BTreeSet<Uuid> = amounts.iter().map(|(employee, ..)| *employee).collect();
    let codes: BTreeSet<&str> = amounts.iter().map(|(_, code, _)| *code).collect();
    let total: i64 = amounts.iter().map(|(.., amount)| amount).sum();
    audit::record(
        tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action,
            entity_type: "payroll_run",
            entity_id: Some(run_id),
            before: None,
            after: Some(json!({
                "items": amounts.len(), "total_amount": total, "employee_ids": employees, "codes": codes,
                "paid_on": paid_on,
            })),
        },
    )
    .await?;
    Ok(())
}

/// Needs `payroll.run.pay_outside`. 404 unknown run; 409 `status` RUN_NOT_LOCKED; the others see [`OutsidePaymentInput`]. Audited.
pub async fn record(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    run_id: Uuid,
    input: &OutsidePaymentInput,
) -> Result<OutsidePayments, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    on_run(&mut tx, caller, GroupRight::PayOutside, run_id).await?;
    let keys = input
        .items
        .iter()
        .map(|one| (one.employee_id, one.code.as_str()));
    check_list("items", keys)?;
    let run = locked_run(&mut tx, run_id).await?;
    let reference = check_details(input, module.today(), run.period_start.as_naive())?;
    let stored = stored_of(&mut tx, run_id).await?;
    if !is_repeat(&mut tx, &stored, input, reference.as_deref()).await? {
        let amounts = amounts_of(&payslips_of(&mut tx, run_id, None).await?);
        let paid: BTreeSet<(Uuid, &str)> = stored
            .iter()
            .filter(|one| one.taken_back.is_none())
            .map(|one| (one.employee_id, one.code.as_str()))
            .collect();
        let member = caller.principal.membership_id;
        let own = people::directory::employee_of_membership(&mut tx, member).await?;
        let barred = barred_from(&mut tx, member, own).await?;
        let (mut wrong, mut refused) = (Vec::new(), Vec::new());
        let mut picked: Vec<(Uuid, &str, i64)> = Vec::with_capacity(input.items.len());
        for (index, one) in input.items.iter().enumerate() {
            let field = format!("items[{index}]");
            let Some(found) = amounts.get(&(one.employee_id, one.code.clone())) else {
                wrong.push(field_error(field, "NOT_IN_RUN"));
                continue;
            };
            if barred == Some(one.employee_id) {
                wrong.push(field_error(field, "OWN_AMOUNT"));
            } else if paid.contains(&(one.employee_id, one.code.as_str())) {
                refused.push(field_error(field, "ALREADY_PAID"));
            } else if found.amount <= 0 {
                refused.push(field_error(field, "NOTHING_TO_PAY"));
            } else if found.amount != one.expected_amount.halalas() {
                refused.push(field_error(field, "STALE"));
            } else {
                picked.push((one.employee_id, one.code.as_str(), found.amount));
            }
        }
        if !wrong.is_empty() {
            return Err(AppError::validation(wrong));
        }
        if !refused.is_empty() {
            return Err(nothing_saved(refused));
        }
        insert(
            &mut tx,
            member,
            run_id,
            &picked,
            input,
            reference.as_deref(),
        )
        .await?;
        let action = OUTSIDE_PAYMENT_RECORDED;
        let paid_on = Some(input.paid_on);
        log(&mut tx, caller, meta, action, run_id, &picked, paid_on).await?;
    }
    let answer = now(&mut tx, caller, run).await?;
    tx.commit().await?;
    Ok(answer)
}

async fn insert(
    tx: &mut TenantTx,
    member: Uuid,
    run_id: Uuid,
    picked: &[(Uuid, &str, i64)],
    input: &OutsidePaymentInput,
    reference: Option<&str>,
) -> Result<(), AppError> {
    let employees: Vec<Uuid> = picked.iter().map(|(employee, ..)| *employee).collect();
    let codes: Vec<&str> = picked.iter().map(|(_, code, _)| *code).collect();
    let amounts: Vec<i64> = picked.iter().map(|(.., amount)| *amount).collect();
    sqlx::query(
        "INSERT INTO payroll_outside_payments (tenant_id, run_id, employee_id, code, amount, paid_on, reference, \
             idempotency_key, recorded_by_membership_id) \
         SELECT $1, $2, one.employee_id, one.code, one.amount, $6, $7, $8, $9 \
         FROM UNNEST($3::uuid[], $4::text[], $5::bigint[]) AS one (employee_id, code, amount)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .bind(&employees)
    .bind(&codes)
    .bind(&amounts)
    .bind(input.paid_on.as_naive())
    .bind(reference)
    .bind(input.idempotency_key)
    .bind(member)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("record what was paid by hand"))?;
    Ok(())
}

/// Needs `payroll.run.pay_outside`. 404 unknown run; 409 `status` RUN_NOT_LOCKED; the others see [`OutsidePaymentTakeBackInput`].
/// Audited.
pub async fn take_back(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    run_id: Uuid,
    input: &OutsidePaymentTakeBackInput,
) -> Result<OutsidePayments, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    on_run(&mut tx, caller, GroupRight::PayOutside, run_id).await?;
    check_list("payment_ids", input.payment_ids.iter())?;
    let reason = input.reason.trim();
    if !REASON.contains(&reason.chars().count()) {
        return Err(invalid("reason", "LENGTH"));
    }
    let run = locked_run(&mut tx, run_id).await?;
    let stored = stored_of(&mut tx, run_id).await?;
    let by_id: HashMap<Uuid, &Stored> = stored.iter().map(|one| (one.id, one)).collect();
    let member = caller.principal.membership_id;
    let own = people::directory::employee_of_membership(&mut tx, member).await?;
    let barred = barred_from(&mut tx, member, own).await?;
    let (mut wrong, mut refused) = (Vec::new(), Vec::new());
    let mut picked: Vec<&Stored> = Vec::with_capacity(input.payment_ids.len());
    for (index, id) in input.payment_ids.iter().enumerate() {
        let field = format!("payment_ids[{index}]");
        let Some(one) = by_id.get(id).copied() else {
            wrong.push(field_error(field, "NOT_IN_RUN"));
            continue;
        };
        if barred == Some(one.employee_id) {
            wrong.push(field_error(field, "OWN_AMOUNT"));
            continue;
        }
        match &one.taken_back {
            None => picked.push(one),
            // The same form again.
            Some((_, by, why)) if *by == member && why == reason => {}
            Some(_) => refused.push(field_error(field, "STALE")),
        }
    }
    if !wrong.is_empty() {
        return Err(AppError::validation(wrong));
    }
    if !refused.is_empty() {
        return Err(nothing_saved(refused));
    }
    if !picked.is_empty() {
        let ids: Vec<Uuid> = picked.iter().map(|one| one.id).collect();
        sqlx::query(
            "UPDATE payroll_outside_payments SET taken_back_at = now(), taken_back_by_membership_id = $3, \
             taken_back_reason = $4 WHERE tenant_id = $1 AND id = ANY($2) AND taken_back_at IS NULL",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(&ids)
        .bind(member)
        .bind(reason)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("take back what was paid by hand"))?;
        let amounts: Vec<(Uuid, &str, i64)> = picked
            .iter()
            .map(|one| (one.employee_id, one.code.as_str(), one.amount))
            .collect();
        let action = OUTSIDE_PAYMENT_TAKEN_BACK;
        log(&mut tx, caller, meta, action, run_id, &amounts, None).await?;
    }
    let answer = now(&mut tx, caller, run).await?;
    tx.commit().await?;
    Ok(answer)
}
