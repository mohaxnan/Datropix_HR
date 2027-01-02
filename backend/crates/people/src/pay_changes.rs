//! The pay of a contract on a day (T-0278 S0, migration 0125). A contract row keeps the pay of its FIRST day; every later
//! salary change is a row of `contract_pay_changes` with the day it starts, so a past month reads the pay it had, and the
//! contract stays one contract: its type, dates, probation, renewals and reviews do not notice the change.
//!
//! THE RULE, in one place ([`join_pay_on`]): the change with the latest `effective_from` on or before the day, among
//! changes of the same date the last one written; without one, the amounts of the contract row. Every reader of contract
//! pay goes through these macros.
//!
//! THE AMOUNT ON A DAY is the last one entered for a date on or before the day, in the order of the dates; on the same date the
//! later entry wins. A row holds all three amounts, also the ones nobody entered, so a change for an EARLIER date is carried
//! on ([`carried`]): on every later date an amount that was not entered there follows it, by a new row of that date.
//! What was entered on a date is read from the history line of its rows, never guessed from equal amounts (b970-2): a row
//! that HR entered has a line of its own date that names the field; a carried row points to the line of the earlier change.
//!
//! The write is one piece of `payroll::salary`, which also moves the recurring allowances and the open runs: only that
//! module calls [`hold`] and [`record`]. Nothing here checks a permission: the caller does.

use std::collections::{BTreeMap, HashMap};

use access::{Caller, Principal};
use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate};
use serde::{Deserialize, Serialize};
use sqlx::Row;
use uuid::Uuid;

use crate::common::{conflict, query_failed, write_failed};
use crate::directory::employee_facts;
use crate::employees::lock;
use crate::employment_changes::refuse_own_record;
use crate::events::{self, EmploymentEventType, FieldChange, change};

/// `LEFT JOIN` of the change in force on `$day` for the contract `$contract` (an SQL expression for its id) as `$pay`.
/// Only literals are joined: no value ever enters the query text.
macro_rules! join_pay_on {
    ($tenant:literal, $contract:literal, $day:literal, $pay:literal) => {
        concat!(
            "LEFT JOIN LATERAL (SELECT cpc.basic_salary, cpc.housing_allowance, cpc.other_allowances \
               FROM contract_pay_changes cpc WHERE cpc.tenant_id = ",
            $tenant,
            " AND cpc.contract_id = ",
            $contract,
            " AND cpc.effective_from <= ",
            $day,
            " ORDER BY cpc.effective_from DESC, cpc.change_no DESC LIMIT 1) ",
            $pay,
            " ON true"
        )
    };
}

/// The three amounts of the contract `$contract` joined with [`join_pay_on`] as `$pay`, under their own names.
macro_rules! pay_columns {
    ($contract:literal, $pay:literal) => {
        concat!(
            "COALESCE(",
            $pay,
            ".basic_salary, ",
            $contract,
            ".basic_salary) AS basic_salary, COALESCE(",
            $pay,
            ".housing_allowance, ",
            $contract,
            ".housing_allowance) AS housing_allowance, COALESCE(",
            $pay,
            ".other_allowances, ",
            $contract,
            ".other_allowances) AS other_allowances"
        )
    };
}

/// The sum of the three amounts, as [`pay_columns`].
macro_rules! pay_total {
    ($contract:literal, $pay:literal) => {
        concat!(
            "(COALESCE(",
            $pay,
            ".basic_salary, ",
            $contract,
            ".basic_salary) + COALESCE(",
            $pay,
            ".housing_allowance, ",
            $contract,
            ".housing_allowance) + COALESCE(",
            $pay,
            ".other_allowances, ",
            $contract,
            ".other_allowances))"
        )
    };
}

pub(crate) use {join_pay_on, pay_columns, pay_total};

/// 409 detail codes (field `effective_from`): no contract pays the person on the day.
pub const NO_CONTRACT: &str = "NO_CONTRACT";
pub const BEFORE_CONTRACT_START: &str = "BEFORE_CONTRACT_START";
pub const CONTRACT_ENDED: &str = "CONTRACT_ENDED";
/// The person's last working day is before the day.
pub const AFTER_LAST_WORKING_DAY: &str = "AFTER_LAST_WORKING_DAY";

/// The three monthly amounts of a contract, in halalas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PayAmounts {
    pub basic_salary: i64,
    pub housing_allowance: i64,
    pub other_allowances: i64,
}

/// The contract that pays a person on a day, with its pay on that day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PayingContract {
    pub contract_id: Uuid,
    pub start_date: NaiveDate,
    pub end_date: Option<NaiveDate>,
    pub pay: PayAmounts,
}

/// The pay from a day on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DatedPay {
    pub from: NaiveDate,
    pub pay: PayAmounts,
}

/// The contract amounts HR entered on a date; `None` = not entered there, it follows the date before.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EnteredAmounts {
    pub basic_salary: Option<i64>,
    pub housing_allowance: Option<i64>,
    pub other_allowances: Option<i64>,
}

/// The salary changes of a contract from one date.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaterChange {
    pub contract_id: Uuid,
    pub from: NaiveDate,
    /// The pay recorded from this date on.
    pub pay: PayAmounts,
    pub entered: EnteredAmounts,
    /// Code of a recurring allowance → what was entered for it here (`None` = it ends).
    pub allowances: BTreeMap<String, Option<i64>>,
}

impl PayingContract {
    /// A change after its last day is never paid: the end was moved after the change was recorded.
    fn runs_on(&self, day: NaiveDate) -> bool {
        self.end_date.is_none_or(|end| day <= end)
    }
}

/// What is recorded already and starts after a day, by date.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaterPay {
    /// Salary changes of the same contract that start while it runs.
    pub changes: Vec<LaterChange>,
    /// Other contracts, for example a renewal, with the pay of their first day.
    pub contracts: Vec<DatedPay>,
    /// (first day without it, code) of the recurring allowances that a change of any contract of the person ends.
    pub ended_allowances: Vec<(NaiveDate, String)>,
    /// Code → the last day of its own that a recurring allowance had when a change from exactly this day took it away: given
    /// back from the same day, it ends there again (q970-14). The last such change counts.
    pub taken_away: BTreeMap<String, NaiveDate>,
}

/// Holds the person and his contracts until the transaction ends, so that a contract, a decision on it and a salary
/// change never pass each other. 409 `employee_id` OWN_RECORD for the caller's own record, 404 unknown.
pub async fn hold(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    employee_id: Uuid,
) -> Result<(), AppError> {
    refuse_own_record(tx, caller, employee_id).await?;
    lock(tx, employee_id).await?;
    sqlx::query(
        "SELECT id FROM contracts WHERE tenant_id = $1 AND employee_id = $2 ORDER BY id FOR UPDATE",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("hold the contracts of a person"))?;
    Ok(())
}

/// The contract that pays `employee_id` on `day`: the one [`crate::payroll::employees_for_period`] takes for a period of
/// that one day. 404 unknown person; 409 `effective_from` with the reason when nothing pays him then.
pub async fn paying_contract_on(
    tx: &mut TenantTx,
    employee_id: Uuid,
    day: NaiveDate,
) -> Result<PayingContract, AppError> {
    let facts = employee_facts(tx, employee_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    if facts.end_date.is_some_and(|last| last < day) {
        return Err(conflict(
            "effective_from",
            AFTER_LAST_WORKING_DAY,
            "This is after the person's last working day.",
        ));
    }
    let row = sqlx::query(concat!(
        "SELECT c.id, c.start_date, c.end_date, ",
        pay_columns!("c", "pay"),
        " FROM contracts c ",
        join_pay_on!("c.tenant_id", "c.id", "$3", "pay"),
        " WHERE c.tenant_id = $1 AND c.employee_id = $2 AND c.start_date <= $3 \
           AND (c.end_date IS NULL OR c.end_date >= $3) \
         ORDER BY c.start_date DESC, c.created_at DESC LIMIT 1"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(day)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read the paying contract"))?;
    let Some(row) = row else {
        return Err(no_contract(tx, employee_id, day).await?);
    };
    let decode = || -> Result<PayingContract, sqlx::Error> {
        Ok(PayingContract {
            contract_id: row.try_get("id")?,
            start_date: row.try_get("start_date")?,
            end_date: row.try_get("end_date")?,
            pay: PayAmounts {
                basic_salary: row.try_get("basic_salary")?,
                housing_allowance: row.try_get("housing_allowance")?,
                other_allowances: row.try_get("other_allowances")?,
            },
        })
    };
    decode().map_err(query_failed("decode the paying contract"))
}

/// Why no contract pays on `day`.
async fn no_contract(
    tx: &mut TenantTx,
    employee_id: Uuid,
    day: NaiveDate,
) -> Result<AppError, AppError> {
    let first: Option<NaiveDate> = sqlx::query_scalar(
        "SELECT min(start_date) FROM contracts WHERE tenant_id = $1 AND employee_id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("read the first contract day"))?;
    let (code, message) = match first {
        None => (NO_CONTRACT, "This person has no contract."),
        Some(first) if day < first => (
            BEFORE_CONTRACT_START,
            "This is before the person's contract starts.",
        ),
        Some(_) => (CONTRACT_ENDED, "The person's contract has ended by then."),
    };
    Ok(conflict("effective_from", code, message))
}

/// Who recorded a salary change, when and why.
#[derive(Clone, PartialEq, Eq)]
pub struct RecordedChange {
    pub membership_id: Uuid,
    pub at: DateTime<Utc>,
    pub reason: String,
    /// Its line in the employment history.
    pub history_event_id: Uuid,
}

/// Who entered each part of the pay for each of `days`, in the contract that pays `employee_id` then: by day and the name the
/// employment history has for the part (`basic_salary`, `allowance:<code>`). The last one who entered THAT part for that day counts; a
/// part nobody entered is missing, also when another was entered, and so is one that follows an earlier day. With `until` only
/// what was recorded up to then. No permission check.
pub async fn recorded_on(
    tx: &mut TenantTx,
    employee_id: Uuid,
    days: &[NaiveDate],
    until: Option<DateTime<Utc>>,
) -> Result<HashMap<(NaiveDate, String), RecordedChange>, AppError> {
    let rows: Vec<(NaiveDate, String, Uuid, DateTime<Utc>, String, Uuid)> = sqlx::query_as(
        "SELECT DISTINCT ON (d.day, change->>'field') d.day, change->>'field', p.created_by_membership_id, p.created_at, p.reason, \
           p.history_event_id \
         FROM UNNEST($3::date[]) AS d (day) \
         CROSS JOIN LATERAL (SELECT c.id FROM contracts c WHERE c.tenant_id = $1 AND c.employee_id = $2 \
             AND c.start_date <= d.day AND (c.end_date IS NULL OR c.end_date >= d.day) \
             ORDER BY c.start_date DESC, c.created_at DESC LIMIT 1) AS paying \
         JOIN contract_pay_changes p ON p.tenant_id = $1 AND p.contract_id = paying.id AND p.effective_from = d.day \
         JOIN employment_events e ON e.tenant_id = p.tenant_id AND e.id = p.history_event_id AND e.effective_date = d.day \
         CROSS JOIN LATERAL jsonb_array_elements(e.changes) AS change \
         WHERE ($4::timestamptz IS NULL OR p.created_at <= $4) AND change->>'field' IS NOT NULL \
         ORDER BY d.day, change->>'field', p.change_no DESC",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(days)
    .bind(until)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read who changed a salary"))?;
    Ok(rows
        .into_iter()
        .map(
            |(day, field, membership_id, at, reason, history_event_id)| {
                let change = RecordedChange {
                    membership_id,
                    at,
                    reason,
                    history_event_id,
                };
                ((day, field), change)
            },
        )
        .collect())
}

/// The name of a recurring allowance in [`recorded_on`].
pub fn allowance_field(code: &str) -> String {
    format!("{}{code}", events::ALLOWANCE_FIELD)
}

/// What is recorded to be paid after `day` instead of the pay of `contract`.
pub async fn later_pay(
    tx: &mut TenantTx,
    employee_id: Uuid,
    contract: &PayingContract,
    day: NaiveDate,
) -> Result<LaterPay, AppError> {
    let mut changes = changes_after(tx, employee_id, day).await?;
    let ended_allowances = changes
        .iter()
        .flat_map(|change| {
            let ended = change.allowances.iter().filter(|(_, now)| now.is_none());
            ended.map(|(code, _)| (change.from, code.clone()))
        })
        .collect();
    changes.retain(|change| {
        change.contract_id == contract.contract_id && contract.runs_on(change.from)
    });
    let rows: Vec<(NaiveDate, i64, i64, i64)> = sqlx::query_as(concat!(
        "SELECT c.start_date, ",
        pay_columns!("c", "pay"),
        " FROM contracts c ",
        join_pay_on!("c.tenant_id", "c.id", "c.start_date", "pay"),
        " WHERE c.tenant_id = $1 AND c.employee_id = $2 AND c.id <> $3 AND c.start_date > $4 \
         ORDER BY c.start_date, c.created_at"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(contract.contract_id)
    .bind(day)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read later contracts"))?;
    Ok(LaterPay {
        changes,
        contracts: rows.into_iter().map(dated).collect(),
        ended_allowances,
        taken_away: taken_away_on(tx, employee_id, day).await?,
    })
}

/// See [`LaterPay::taken_away`].
async fn taken_away_on(
    tx: &mut TenantTx,
    employee_id: Uuid,
    day: NaiveDate,
) -> Result<BTreeMap<String, NaiveDate>, AppError> {
    let rows: Vec<(String, Option<NaiveDate>)> = sqlx::query_as(
        "SELECT DISTINCT ON (ended.key) ended.key, ended.value::date \
         FROM contract_pay_changes p \
         JOIN contracts c ON c.tenant_id = p.tenant_id AND c.id = p.contract_id \
         CROSS JOIN LATERAL jsonb_each_text(p.ended_allowances) AS ended \
         WHERE p.tenant_id = $1 AND c.employee_id = $2 AND p.effective_from = $3 \
         ORDER BY ended.key, p.created_at DESC, p.change_no DESC",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(day)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the allowances taken away on a day"))?;
    Ok(rows
        .into_iter()
        .filter_map(|(code, last)| last.map(|last| (code, last)))
        .collect())
}

fn dated(
    (from, basic_salary, housing_allowance, other_allowances): (NaiveDate, i64, i64, i64),
) -> DatedPay {
    DatedPay {
        from,
        pay: PayAmounts {
            basic_salary,
            housing_allowance,
            other_allowances,
        },
    }
}

/// The salary changes of a person that start after `day`, by date and contract.
async fn changes_after(
    tx: &mut TenantTx,
    employee_id: Uuid,
    day: NaiveDate,
) -> Result<Vec<LaterChange>, AppError> {
    let rows = sqlx::query(
        "SELECT p.contract_id, p.effective_from, p.basic_salary, p.housing_allowance, p.other_allowances, \
           CASE WHEN ev.effective_date = p.effective_from THEN ev.changes END AS entered \
         FROM contract_pay_changes p \
         JOIN contracts c ON c.tenant_id = p.tenant_id AND c.id = p.contract_id \
         JOIN employment_events ev ON ev.tenant_id = p.tenant_id AND ev.id = p.history_event_id \
         WHERE p.tenant_id = $1 AND c.employee_id = $2 AND p.effective_from > $3 \
         ORDER BY p.effective_from, p.contract_id, p.change_no",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(day)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read later pay"))?;
    let mut later: Vec<LaterChange> = Vec::new();
    for row in &rows {
        let decode = || -> Result<(LaterChange, Vec<FieldChange>), sqlx::Error> {
            let entered: Option<serde_json::Value> = row.try_get("entered")?;
            let entered = entered.map(serde_json::from_value).transpose();
            Ok((
                LaterChange {
                    contract_id: row.try_get("contract_id")?,
                    from: row.try_get("effective_from")?,
                    pay: PayAmounts {
                        basic_salary: row.try_get("basic_salary")?,
                        housing_allowance: row.try_get("housing_allowance")?,
                        other_allowances: row.try_get("other_allowances")?,
                    },
                    entered: EnteredAmounts::default(),
                    allowances: BTreeMap::new(),
                },
                entered
                    .map_err(|error| sqlx::Error::Decode(Box::new(error)))?
                    .unwrap_or_default(),
            ))
        };
        let (row, fields) = decode().map_err(query_failed("decode later pay"))?;
        // The rows of one date and contract are one change: the last row is its pay, the last entry of a field counts.
        match later.last_mut() {
            Some(last) if (last.from, last.contract_id) == (row.from, row.contract_id) => {
                last.pay = row.pay;
                last.enter(fields)?;
            }
            _ => {
                later.push(row);
                if let Some(last) = later.last_mut() {
                    last.enter(fields)?;
                }
            }
        }
    }
    Ok(later)
}

impl LaterChange {
    fn enter(&mut self, fields: Vec<FieldChange>) -> Result<(), AppError> {
        for field in fields {
            let amount: Option<i64> = field
                .after
                .map(|text| text.parse())
                .transpose()
                .map_err(|_| AppError::internal())?;
            match field.field.as_str() {
                BASIC_SALARY => self.entered.basic_salary = amount,
                HOUSING_ALLOWANCE => self.entered.housing_allowance = amount,
                OTHER_ALLOWANCES => self.entered.other_allowances = amount,
                name => {
                    if let Some(code) = name.strip_prefix(events::ALLOWANCE_FIELD) {
                        self.allowances.insert(code.to_owned(), amount);
                    }
                }
            }
        }
        Ok(())
    }
}

/// The later dates of a contract whose pay moves when the pay before them becomes `pay`: an amount that was entered on a
/// date stays, any other is the one of the date before.
fn carried(pay: PayAmounts, later: &[LaterChange]) -> Vec<MovedPay> {
    let mut before = pay;
    let mut moved = Vec::new();
    for change in later {
        let entered = change.entered;
        let pay = PayAmounts {
            basic_salary: entered.basic_salary.unwrap_or(before.basic_salary),
            housing_allowance: entered
                .housing_allowance
                .unwrap_or(before.housing_allowance),
            other_allowances: entered.other_allowances.unwrap_or(before.other_allowances),
        };
        if pay != change.pay {
            moved.push(MovedPay {
                from: change.from,
                before: change.pay,
                pay,
            });
        }
        before = pay;
    }
    moved
}

/// Everything recorded that decides the contract pay of a person, as one text: two reads give the same text only when
/// nothing of it changed in between. For a version, never shown.
pub async fn fingerprint(tx: &mut TenantTx, employee_id: Uuid) -> Result<String, AppError> {
    sqlx::query_scalar(
        "SELECT COALESCE(string_agg(concat_ws(',', c.id, c.start_date, c.end_date, c.basic_salary, c.housing_allowance, \
                c.other_allowances, (SELECT max(p.change_no) FROM contract_pay_changes p \
                                     WHERE p.tenant_id = c.tenant_id AND p.contract_id = c.id)), ';' ORDER BY c.id), '') \
         FROM contracts c WHERE c.tenant_id = $1 AND c.employee_id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("read the pay of a person"))
}

/// The field names of the contract amounts in a history line.
const BASIC_SALARY: &str = "basic_salary";
const HOUSING_ALLOWANCE: &str = "housing_allowance";
const OTHER_ALLOWANCES: &str = "other_allowances";
/// Field of a history line for a later date the change moved: this, the date, `:` and the amount's name.
const LATER_FIELD: &str = "later:";

/// The amounts that differ, as fields of a history line.
fn field_changes(prefix: &str, before: PayAmounts, after: PayAmounts) -> Vec<FieldChange> {
    [
        (BASIC_SALARY, before.basic_salary, after.basic_salary),
        (
            HOUSING_ALLOWANCE,
            before.housing_allowance,
            after.housing_allowance,
        ),
        (
            OTHER_ALLOWANCES,
            before.other_allowances,
            after.other_allowances,
        ),
    ]
    .into_iter()
    .filter_map(|(field, old, now)| {
        change(
            &format!("{prefix}{field}"),
            Some(old.to_string()),
            Some(now.to_string()),
        )
    })
    .collect()
}

/// A later date that pays another amount because it follows an earlier change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MovedPay {
    pub from: NaiveDate,
    pub before: PayAmounts,
    pub pay: PayAmounts,
}

/// What a salary change is, as HR says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SalaryChangeKind {
    /// His pay changes from a day on.
    Raise,
    /// An amount was entered wrong.
    Correction,
}

impl SalaryChangeKind {
    const fn as_db(self) -> &'static str {
        match self {
            SalaryChangeKind::Raise => "RAISE",
            SalaryChangeKind::Correction => "CORRECTION",
        }
    }

    pub(crate) fn from_db(value: &str) -> Option<Self> {
        [SalaryChangeKind::Raise, SalaryChangeKind::Correction]
            .into_iter()
            .find(|kind| kind.as_db() == value)
    }
}

/// A raise that was agreed from an earlier day than it is paid from: the closed months between keep what they paid, for good
/// (migration 0171).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct PastNotPaid {
    /// The day it was agreed from, before the first day it is paid.
    pub agreed_from: CivilDate,
    /// Why the months between are not paid, 10–300 characters after trimming.
    /// Everybody who may read employees sees it in the history of the
    /// employee, so a form says so next to the field.
    pub reason: String,
}

/// A raise whose past is not paid, as it was recorded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RaiseWithoutPast {
    pub id: Uuid,
    pub employee_id: Uuid,
    /// The first day it is paid.
    pub effective_from: NaiveDate,
    pub past: PastNotPaid,
    /// Why the pay changed.
    pub reason: String,
    /// Its line in the employment history, and what that says.
    pub history_event_id: Uuid,
    pub changes: Vec<FieldChange>,
    pub recorded_by_membership_id: Uuid,
    pub recorded_at: DateTime<Utc>,
    /// The changes of the same contract that were recorded after it, oldest first.
    pub later: Vec<RecordedAfter>,
}

/// A change that was recorded after another one of the same contract, with the whole pay of the contract from its day on.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct RecordedAfter {
    pub effective_from: NaiveDate,
    pub recorded_at: DateTime<Utc>,
    /// Rows of one entry share it: the later ones were carried along ([`record`]).
    pub history_event_id: Uuid,
    /// What the entry changed, as the history says it.
    pub changes: Vec<FieldChange>,
    /// The rows of the entry, for what refers to one of them.
    pub entry_ids: Vec<Uuid>,
    basic_salary: i64,
    housing_allowance: i64,
    other_allowances: i64,
}

impl RecordedAfter {
    /// The monthly amount of `field` (as [`FieldChange::field`] names it) from its day on; `None` = this change says nothing about it.
    pub fn amount_of(&self, field: &str) -> Option<i64> {
        match field {
            BASIC_SALARY => Some(self.basic_salary),
            HOUSING_ALLOWANCE => Some(self.housing_allowance),
            OTHER_ALLOWANCES => Some(self.other_allowances),
            _ => {
                let change = self.changes.iter().find(|change| change.field == field)?;
                Some(amount(change.after.as_deref()))
            }
        }
    }
}

/// A monthly amount of a [`FieldChange`]; an allowance that is not paid is 0.
fn amount(value: Option<&str>) -> i64 {
    value.and_then(|value| value.parse().ok()).unwrap_or(0)
}

impl RaiseWithoutPast {
    /// The amounts the raise changed: (field, monthly amount before, from its day on). Without the later dates it moved.
    pub fn amounts(&self) -> impl Iterator<Item = (&str, i64, i64)> {
        let own = self.changes.iter();
        own.filter(|change| !change.field.starts_with(LATER_FIELD))
            .map(|change| {
                let (before, after) = (change.before.as_deref(), change.after.as_deref());
                (change.field.as_str(), amount(before), amount(after))
            })
    }
}

/// The raises of `employees` whose past is not paid, by the first day they are paid; only those that are paid from `until` at the
/// latest. No permission check.
pub async fn raises_without_past(
    tx: &mut TenantTx,
    employees: &[Uuid],
    until: Option<NaiveDate>,
) -> Result<Vec<RaiseWithoutPast>, AppError> {
    let rows = sqlx::query(
        "SELECT p.id, c.employee_id, p.effective_from, p.agreed_from, p.past_unpaid_reason, p.reason, p.history_event_id, e.changes, \
           p.created_by_membership_id, p.created_at, q.later \
         FROM contract_pay_changes p \
         JOIN contracts c ON c.tenant_id = p.tenant_id AND c.id = p.contract_id \
         JOIN employment_events e ON e.tenant_id = p.tenant_id AND e.id = p.history_event_id \
         CROSS JOIN LATERAL ( \
           SELECT COALESCE(jsonb_agg(jsonb_build_object('effective_from', l.effective_from, 'recorded_at', l.created_at, \
             'history_event_id', l.history_event_id, 'changes', le.changes, \
             'entry_ids', (SELECT jsonb_agg(o.id) FROM contract_pay_changes o \
                           WHERE o.tenant_id = l.tenant_id AND o.history_event_id = l.history_event_id), \
             'basic_salary', l.basic_salary, 'housing_allowance', l.housing_allowance, \
             'other_allowances', l.other_allowances) ORDER BY l.change_no), '[]') AS later \
           FROM contract_pay_changes l \
           JOIN employment_events le ON le.tenant_id = l.tenant_id AND le.id = l.history_event_id \
           WHERE l.tenant_id = p.tenant_id AND l.contract_id = p.contract_id \
             AND l.change_no > p.change_no AND l.history_event_id <> p.history_event_id) q \
         WHERE p.tenant_id = $1 AND c.employee_id = ANY($2) AND p.agreed_from IS NOT NULL \
           AND ($3::date IS NULL OR p.effective_from <= $3) \
         ORDER BY p.effective_from, p.created_at, p.id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .bind(until)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the raises whose past is not paid"))?;
    let read = |row: &sqlx::postgres::PgRow| -> Result<RaiseWithoutPast, sqlx::Error> {
        let changes: serde_json::Value = row.try_get("changes")?;
        let later: sqlx::types::Json<Vec<RecordedAfter>> = row.try_get("later")?;
        Ok(RaiseWithoutPast {
            id: row.try_get("id")?,
            employee_id: row.try_get("employee_id")?,
            effective_from: row.try_get("effective_from")?,
            past: PastNotPaid {
                agreed_from: CivilDate::from_naive(row.try_get("agreed_from")?),
                reason: row.try_get("past_unpaid_reason")?,
            },
            reason: row.try_get("reason")?,
            history_event_id: row.try_get("history_event_id")?,
            changes: serde_json::from_value(changes)
                .map_err(|error| sqlx::Error::Decode(Box::new(error)))?,
            recorded_by_membership_id: row.try_get("created_by_membership_id")?,
            recorded_at: row.try_get("created_at")?,
            later: later.0,
        })
    };
    rows.iter()
        .map(read)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode the raises whose past is not paid"))
}

/// One salary change to write.
#[derive(Debug, Clone, Copy)]
pub struct NewPay<'a> {
    pub employee_id: Uuid,
    pub contract: &'a PayingContract,
    pub effective_from: NaiveDate,
    pub pay: PayAmounts,
    pub reason: &'a str,
    /// (code, monthly amount before, after) of the recurring allowances that change with it; `None` = not paid.
    pub allowances: &'a [(String, Option<i64>, Option<i64>)],
    /// Code → the last day of its own (`None` = open-ended) of each recurring allowance the change takes away.
    pub ended: &'a BTreeMap<String, Option<NaiveDate>>,
    pub kind: Option<SalaryChangeKind>,
    /// Checked by the caller; only with [`SalaryChangeKind::Raise`].
    pub past: Option<&'a PastNotPaid>,
}

/// What [`record`] wrote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recorded {
    pub id: Uuid,
    /// The line in the employment history.
    pub history_event_id: Uuid,
    /// The later dates, while the contract runs, that pay another amount now because it follows this change.
    pub moved: Vec<MovedPay>,
}

/// Writes the change and its SALARY_CHANGE line in the employment history; and carries it on to the later changes of the
/// contract ([`carried`]). The caller called [`hold`] in this transaction and audits.
pub async fn record(
    tx: &mut TenantTx,
    principal: &Principal,
    new: &NewPay<'_>,
) -> Result<Recorded, AppError> {
    let mut later = changes_after(tx, new.employee_id, new.effective_from).await?;
    later.retain(|change| change.contract_id == new.contract.contract_id);
    let carried = carried(new.pay, &later);
    let mut changes = field_changes("", new.contract.pay, new.pay);
    changes.extend(new.allowances.iter().filter_map(|(code, old, now)| {
        change(
            &format!("{}{code}", events::ALLOWANCE_FIELD),
            old.map(|amount| amount.to_string()),
            now.map(|amount| amount.to_string()),
        )
    }));
    for moved in carried.iter().filter(|m| new.contract.runs_on(m.from)) {
        changes.extend(field_changes(
            &format!("{LATER_FIELD}{}:", moved.from),
            moved.before,
            moved.pay,
        ));
    }
    let line = events::append_with_reason(
        tx,
        new.employee_id,
        EmploymentEventType::SalaryChange,
        new.effective_from,
        &changes,
        new.reason,
    )
    .await?;
    let own = DatedPay {
        from: new.effective_from,
        pay: new.pay,
    };
    let id = insert(tx, principal, new, own, line, Some(new.ended)).await?;
    for change in &carried {
        let row = DatedPay {
            from: change.from,
            pay: change.pay,
        };
        // A carried row takes no allowance away, and is no raise of its own.
        insert(tx, principal, new, row, line, None).await?;
    }
    let paid = |moved: &MovedPay| new.contract.runs_on(moved.from);
    Ok(Recorded {
        id,
        history_event_id: line,
        moved: carried.iter().copied().filter(paid).collect(),
    })
}

/// One row, with the next number of the contract. `entered`: the allowances it takes away; `None` for a row that was carried.
async fn insert(
    tx: &mut TenantTx,
    principal: &Principal,
    new: &NewPay<'_>,
    change: DatedPay,
    line: Uuid,
    entered: Option<&BTreeMap<String, Option<NaiveDate>>>,
) -> Result<Uuid, AppError> {
    crate::housing_item::refuse_when_off(
        tx,
        new.employee_id,
        new.contract.end_date,
        change.pay.housing_allowance,
    )
    .await?;
    let kind = entered.and(new.kind).map(SalaryChangeKind::as_db);
    let past = entered.and(new.past);
    let ended = entered
        .filter(|ended| !ended.is_empty())
        .map(serde_json::to_value)
        .transpose()
        .map_err(|_| AppError::internal())?;
    sqlx::query_scalar(
        "INSERT INTO contract_pay_changes (tenant_id, contract_id, change_no, effective_from, basic_salary, \
           housing_allowance, other_allowances, reason, history_event_id, created_by_membership_id, ended_allowances, kind, \
           agreed_from, past_unpaid_reason) \
         SELECT $1, $2, COALESCE(max(change_no), 0) + 1, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13 \
         FROM contract_pay_changes WHERE tenant_id = $1 AND contract_id = $2 RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(new.contract.contract_id)
    .bind(change.from)
    .bind(change.pay.basic_salary)
    .bind(change.pay.housing_allowance)
    .bind(change.pay.other_allowances)
    .bind(new.reason)
    .bind(line)
    .bind(principal.membership_id)
    .bind(ended)
    .bind(kind)
    .bind(past.map(|past| past.agreed_from.as_naive()))
    .bind(past.map(|past| past.reason.as_str()))
    .fetch_one(&mut **tx)
    .await
    .map_err(write_failed("record a salary change", &[]))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn pay(basic_salary: i64, housing_allowance: i64) -> PayAmounts {
        PayAmounts {
            basic_salary,
            housing_allowance,
            other_allowances: 0,
        }
    }

    fn on(month: u32, now: PayAmounts, basic: Option<i64>, housing: Option<i64>) -> LaterChange {
        LaterChange {
            contract_id: Uuid::nil(),
            from: NaiveDate::from_ymd_opt(2027, month, 1).unwrap(),
            pay: now,
            entered: EnteredAmounts {
                basic_salary: basic,
                housing_allowance: housing,
                other_allowances: None,
            },
            allowances: BTreeMap::new(),
        }
    }

    fn moved(new: PayAmounts, later: &[LaterChange]) -> Vec<(u32, PayAmounts)> {
        let month = |m: &MovedPay| chrono::Datelike::month(&m.from);
        carried(new, later)
            .iter()
            .map(|m| (month(m), m.pay))
            .collect()
    }

    #[test]
    fn what_was_not_entered_on_a_later_date_follows_and_what_was_stays() {
        // May: housing entered. June: nothing of the contract. July: the basic entered.
        let later = [
            on(5, pay(600, 200), None, Some(200)),
            on(6, pay(600, 200), None, None),
            on(7, pay(800, 200), Some(800), None),
        ];
        assert_eq!(
            moved(pay(650, 170), &later),
            vec![(5, pay(650, 200)), (6, pay(650, 200))]
        );
        assert_eq!(moved(pay(600, 150), &later), vec![]);
        assert_eq!(moved(pay(650, 150), &[]), vec![]);
    }

    /// b970-2: the raise of June equals the pay before it only because April was mistyped.
    #[test]
    fn an_entered_amount_that_equals_the_one_before_it_stays() {
        let later = [on(6, pay(700, 150), Some(700), None)];
        assert_eq!(moved(pay(600, 150), &later), vec![]);
        // The housing of the same row was not entered: it follows, the basic stays.
        assert_eq!(moved(pay(600, 170), &later), vec![(6, pay(700, 170))]);
    }
}
