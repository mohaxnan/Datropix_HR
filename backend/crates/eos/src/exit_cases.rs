//! The exit case (card T-0152 slice 1, migration 0074): HR starts one case per leaver, changes it,
//! confirms it (DRAFT → IN_PROGRESS: the settlement DRAFT is made or recalculated with the settlement
//! type of the legal reason) or cancels it. The rules are in [`crate::exit_rules`]; this module
//! reads and writes. Every service opens the caller's tenant transaction, checks `eos.exit.*`
//! FIRST (company-wide), writes one history row (`exit_case_events`) and one audit row in the same
//! transaction. Free texts (internal reason, deferral reason, cancel note) are never logged, never
//! audited and never in a history row; the internal reason is not in lists.
//!
//! Confirming a case, and cancelling a confirmed one, tell the task engine in the same transaction
//! (`announce`, T-0258): the exit plan that fits the leaver opens its tasks, a cancel ends the open ones.
//! This module knows nothing of plans or tasks.
//!
//! The money lines of notice and Art. 77 are in [`crate::exit_lines`] and on the settlement (S2).
//! Not in this slice: the clearance gate (S3), closing
//! access and the handover on the last day (S4), the leaver sheet (S5).

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use jobs::{DomainEvent, EventType};
use kernel::{AppError, CivilDate, EmployeeRef, Money, Timestamp};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value, json};
use sqlx::Row;
use sqlx::postgres::PgRow;
use uuid::Uuid;

use crate::earlier_months;
use crate::exit_close::ExitCloseReason;
use crate::exit_rules::{
    self, ExitArt87Case, ExitInitiatedBy, ExitLegalReason, ExitNoticeSide, ExitPerson, ExitTerms,
    MAX_CANCEL_NOTE, MAX_INTERNAL_REASON,
};
use crate::settlement_sheets;
use crate::settlements::{self, SETTLEMENT_CANCELLED, SettlementStatus};
use crate::{EXIT_MANAGE, EXIT_READ, Eos, conflict, field_error, invalid, query_failed};

/// The state change of a record, as the task engine reads it (`tasks::engine::RECORD_STATE_CHANGED`).
const RECORD_STATE_CHANGED: EventType = EventType::from_static("record.state_changed");

pub const EXIT_CASE_CREATED: Action = Action::new("eos.exit_case.create");
pub const EXIT_CASE_UPDATED: Action = Action::new("eos.exit_case.update");
pub const EXIT_CASE_CONFIRMED: Action = Action::new("eos.exit_case.confirm");
pub const EXIT_CASE_CANCELLED: Action = Action::new("eos.exit_case.cancel");

macro_rules! case_columns {
    () => {
        "id, employee_id, initiated_by, legal_reason, internal_reason, rehire_eligible, notice_date, \
         last_working_day, notice_days, notice_required_days, notice_given_days, resignation_submitted_on, \
         deferred_until, deferral_reason, objection_heard_on, consent_on, art87_case, art87_date, \
         takeover_employee_id, access_ends, status, version, cancel_reason, cancel_note, confirmed_at, \
         cancelled_at, created_at, completed_at, close_reason, close_note"
    };
}
pub(crate) use case_columns;

/// When the leaver's access to this company ends (slice 4 acts on it).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ExitAccessEnds {
    /// At the end of the last working day (23:59 Asia/Riyadh).
    #[default]
    EndOfLastDay,
    /// As soon as the case is confirmed.
    OnConfirm,
}

impl ExitAccessEnds {
    pub const fn db_value(self) -> &'static str {
        match self {
            ExitAccessEnds::EndOfLastDay => "END_OF_LAST_DAY",
            ExitAccessEnds::OnConfirm => "ON_CONFIRM",
        }
    }

    fn from_db(value: &str) -> Option<Self> {
        [Self::EndOfLastDay, Self::OnConfirm]
            .into_iter()
            .find(|v| v.db_value() == value)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ExitCaseStatus {
    /// Being prepared: nothing planned yet.
    Draft,
    /// Confirmed: the settlement DRAFT exists; the last day is ahead or being closed.
    InProgress,
    /// Closed: the settlement is paid, or there was nothing to pay, or somebody closed it because the employee owed the company
    /// (`close_reason`). IN_PROGRESS again when that payment is undone.
    Completed,
    Cancelled,
}

impl ExitCaseStatus {
    pub const fn db_value(self) -> &'static str {
        match self {
            ExitCaseStatus::Draft => "DRAFT",
            ExitCaseStatus::InProgress => "IN_PROGRESS",
            ExitCaseStatus::Completed => "COMPLETED",
            ExitCaseStatus::Cancelled => "CANCELLED",
        }
    }

    fn from_db(value: &str) -> Option<Self> {
        [
            Self::Draft,
            Self::InProgress,
            Self::Completed,
            Self::Cancelled,
        ]
        .into_iter()
        .find(|v| v.db_value() == value)
    }

    const fn is_open(self) -> bool {
        matches!(self, ExitCaseStatus::Draft | ExitCaseStatus::InProgress)
    }
}

/// Why a case was cancelled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ExitCancelReason {
    /// The worker withdrew his resignation within 7 days, before it was accepted (Art. 79 bis).
    Withdrawn,
    /// The company or the worker decided otherwise.
    DecidedOtherwise,
    EnteredInError,
}

impl ExitCancelReason {
    pub const fn db_value(self) -> &'static str {
        match self {
            ExitCancelReason::Withdrawn => "WITHDRAWN",
            ExitCancelReason::DecidedOtherwise => "DECIDED_OTHERWISE",
            ExitCancelReason::EnteredInError => "ENTERED_IN_ERROR",
        }
    }

    fn from_db(value: &str) -> Option<Self> {
        [
            Self::Withdrawn,
            Self::DecidedOtherwise,
            Self::EnteredInError,
        ]
        .into_iter()
        .find(|v| v.db_value() == value)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ExitCaseEventKind {
    Created,
    Changed,
    Confirmed,
    Cancelled,
    /// The case closed.
    Completed,
    /// The payment it had closed on was undone.
    Reopened,
}

impl ExitCaseEventKind {
    const fn db_value(self) -> &'static str {
        match self {
            ExitCaseEventKind::Created => "CREATED",
            ExitCaseEventKind::Changed => "CHANGED",
            ExitCaseEventKind::Confirmed => "CONFIRMED",
            ExitCaseEventKind::Cancelled => "CANCELLED",
            ExitCaseEventKind::Completed => "COMPLETED",
            ExitCaseEventKind::Reopened => "REOPENED",
        }
    }

    fn from_db(value: &str) -> Option<Self> {
        [
            Self::Created,
            Self::Changed,
            Self::Confirmed,
            Self::Cancelled,
            Self::Completed,
            Self::Reopened,
        ]
        .into_iter()
        .find(|v| v.db_value() == value)
    }
}

/// One row of a case's history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ExitCaseEvent {
    pub id: Uuid,
    pub kind: ExitCaseEventKind,
    /// `{field: {"from": …, "to": …}}` for dates, reason, codes and status; a changed free text
    /// shows as `{"changed": true}` only.
    #[cfg_attr(feature = "openapi", schema(value_type = Object))]
    pub changes: Value,
    /// Who did it; null = the system.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub actor_membership_id: Option<Uuid>,
    /// His number and names. Absent for the system and for a user without an employee record.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actor: Option<EmployeeRef>,
    pub created_at: Timestamp,
}

/// An exit case with what the rules compute from it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ExitCase {
    pub id: Uuid,
    pub employee_id: Uuid,
    pub initiated_by: ExitInitiatedBy,
    pub legal_reason: ExitLegalReason,
    /// The Labour Law articles of the reason, e.g. "74(3 bis), 79 bis, 85".
    pub articles: String,
    /// The type the settlement is calculated with (its award policy in the rules).
    pub settlement_type: crate::rules::TerminationType,
    /// HR only (≤ 200); null in lists and for anyone else.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub internal_reason: Option<String>,
    /// null = not said.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub rehire_eligible: Option<bool>,
    pub notice_date: CivilDate,
    pub last_working_day: CivilDate,
    /// A longer notice agreed in the contract; null = the law's notice.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub notice_days: Option<i32>,
    /// Art. 75: 30 days from the employee, 60 from the employer (indefinite contract, read as
    /// monthly pay), none on a fixed term or without notice; or the longer `notice_days`.
    pub notice_required_days: i32,
    /// `last_working_day − notice_date` (the day the notice is given is not counted; 0 = told on
    /// the last working day).
    pub notice_given_days: i32,
    /// `notice_required_days − notice_given_days`, at least 0 (Art. 76: paid by whoever owed it).
    pub notice_shortfall_days: i32,
    /// Who owed the notice; null = no notice under this reason or contract.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub notice_owed_by: Option<ExitNoticeSide>,
    /// Art. 88: the last day to pay the dues (last working day + 7 when the employer ended it, + 14
    /// when the worker did, + 7 otherwise).
    pub due_by: CivilDate,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub resignation_submitted_on: Option<CivilDate>,
    /// Art. 79 bis: a resignation without a reply counts as accepted on this day (day 30, or the
    /// deferral date). Null unless a resignation.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub deemed_accepted_on: Option<CivilDate>,
    /// Art. 79 bis: the last day the worker may withdraw (unless accepted before). Null unless a
    /// resignation.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub withdrawal_open_until: Option<CivilDate>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub deferred_until: Option<CivilDate>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub deferral_reason: Option<String>,
    /// Art. 80: the day the worker was told and could answer (required to confirm a dismissal).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub objection_heard_on: Option<CivilDate>,
    /// The worker's written consent (mutual agreement; an early release from his notice).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub consent_on: Option<CivilDate>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub art87_case: Option<ExitArt87Case>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub art87_date: Option<CivilDate>,
    /// Who takes over his team and roles on the last day (slice 4); null = his own manager.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub takeover_employee_id: Option<Uuid>,
    pub access_ends: ExitAccessEnds,
    pub status: ExitCaseStatus,
    /// Send it back with every change (409 STALE_VERSION when another change came first).
    pub version: i32,
    /// The settlement the case made (open first, else the latest); null before confirmation.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub settlement_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub settlement_status: Option<SettlementStatus>,
    /// What the employee owes the company: the net of his CONFIRMED settlement is below 0. Such a case does not close by itself
    /// (warning EMPLOYEE_OWES); somebody closes it by hand. Absent when he owes nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub employee_owes: Option<Money>,
    /// The employee's own resignation request that opened the case (T-0257); absent when HR opened it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resignation_request_id: Option<Uuid>,
    /// The day the company accepted that request (its final approval); absent when HR opened the case.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resignation_accepted_on: Option<CivilDate>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub cancel_reason: Option<ExitCancelReason>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub cancel_note: Option<String>,
    /// NO_CONTRACT, MONTHLY_PAY_ASSUMED, JOB_SEARCH_DAY, NOTICE_PAY_OWED, NOTICE_OWED_BY_EMPLOYEE,
    /// RELEASED_BY_CONSENT, NOTICE_AND_COMPENSATION_BOTH, OBJECTION_DATE_MISSING,
    /// CONSENT_DATE_MISSING, ART87_CASE_MISSING, PAYMENT_OVERDUE, EMPLOYEE_OWES, ONLY_ADMIN, LOAN_PAYOUT_IN_PAYROLL (a sent or
    /// locked run, or one whose bank file was exported, pays him a loan) (more may come: show
    /// an unknown code as it is).
    pub warnings: Vec<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub confirmed_at: Option<Timestamp>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub cancelled_at: Option<Timestamp>,
    /// When it closed; absent unless it is COMPLETED.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completed_at: Option<Timestamp>,
    /// What became of the amount the employee owed; only for a case closed by hand.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub close_reason: Option<ExitCloseReason>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub close_note: Option<String>,
    pub created_at: Timestamp,
    /// When something last happened to it: the newest row of its history.
    pub updated_at: Timestamp,
    /// Absent when its exit opened no tasks, and in the answer of a change.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tasks: Option<ExitTaskProgress>,
    /// Only in the list. The last day to pay (`due_by`) has passed, the case is open, and its dues are not settled: no confirmed
    /// settlement that is paid, has nothing to pay, or by which the employee owes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub overdue: Option<bool>,
    /// Only in the list, and absent when he has none: his business unit now, or when he left.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub business_unit: Option<ExitCasePlace>,
    /// Only in the list: the pay group that pays him in the month of his last working day.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pay_group: Option<ExitCasePlace>,
    /// The history, oldest first; empty in lists.
    pub events: Vec<ExitCaseEvent>,
}

/// A business unit or a pay group by name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ExitCasePlace {
    pub id: Uuid,
    pub name_ar: String,
    /// null = no English name: show the Arabic one.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub name_en: Option<String>,
}

/// The tasks that were opened for an exit, as its plan stood then.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ExitTaskProgress {
    pub done: i64,
    /// Every task of the plan, those that open later included. Without the cancelled ones and the steps that open none.
    pub total: i64,
}

/// A new exit case.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct ExitCaseInput {
    pub employee_id: Uuid,
    /// Must fit the reason (PROBATION: EMPLOYEE or EMPLOYER).
    pub initiated_by: ExitInitiatedBy,
    pub legal_reason: ExitLegalReason,
    pub notice_date: CivilDate,
    /// On or after `notice_date` and the hire date.
    pub last_working_day: CivilDate,
    /// Up to 200 characters, HR only.
    pub internal_reason: Option<String>,
    pub rehire_eligible: Option<bool>,
    /// Required for a resignation; never in the future.
    pub resignation_submitted_on: Option<CivilDate>,
    /// Resignation only: acceptance deferred to this day (at most 60 days after submission), with
    /// `deferral_reason` (10–500 characters).
    pub deferred_until: Option<CivilDate>,
    pub deferral_reason: Option<String>,
    /// DISMISSAL_ART_80 only.
    pub objection_heard_on: Option<CivilDate>,
    /// MUTUAL_AGREEMENT or a resignation only.
    pub consent_on: Option<CivilDate>,
    /// RESIGNATION_FULL_AWARD only, with `art87_date`.
    pub art87_case: Option<ExitArt87Case>,
    pub art87_date: Option<CivilDate>,
    /// A longer notice agreed in the contract (never shorter than the law's).
    pub notice_days: Option<i32>,
    pub takeover_employee_id: Option<Uuid>,
    /// Default END_OF_LAST_DAY.
    pub access_ends: Option<ExitAccessEnds>,
}

/// A change of an open case: only the fields sent change; a nullable field sent as null is cleared.
#[derive(Debug, Clone, Default, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct ExitCasePatch {
    /// The version read.
    pub version: i32,
    pub initiated_by: Option<ExitInitiatedBy>,
    pub legal_reason: Option<ExitLegalReason>,
    pub notice_date: Option<CivilDate>,
    pub last_working_day: Option<CivilDate>,
    pub access_ends: Option<ExitAccessEnds>,
    #[cfg_attr(feature = "openapi", schema(value_type = Option<String>))]
    #[serde(default, deserialize_with = "present")]
    pub internal_reason: Option<Option<String>>,
    #[cfg_attr(feature = "openapi", schema(value_type = Option<bool>))]
    #[serde(default, deserialize_with = "present")]
    pub rehire_eligible: Option<Option<bool>>,
    #[cfg_attr(feature = "openapi", schema(value_type = Option<CivilDate>))]
    #[serde(default, deserialize_with = "present")]
    pub resignation_submitted_on: Option<Option<CivilDate>>,
    #[cfg_attr(feature = "openapi", schema(value_type = Option<CivilDate>))]
    #[serde(default, deserialize_with = "present")]
    pub deferred_until: Option<Option<CivilDate>>,
    #[cfg_attr(feature = "openapi", schema(value_type = Option<String>))]
    #[serde(default, deserialize_with = "present")]
    pub deferral_reason: Option<Option<String>>,
    #[cfg_attr(feature = "openapi", schema(value_type = Option<CivilDate>))]
    #[serde(default, deserialize_with = "present")]
    pub objection_heard_on: Option<Option<CivilDate>>,
    #[cfg_attr(feature = "openapi", schema(value_type = Option<CivilDate>))]
    #[serde(default, deserialize_with = "present")]
    pub consent_on: Option<Option<CivilDate>>,
    #[cfg_attr(feature = "openapi", schema(value_type = Option<ExitArt87Case>))]
    #[serde(default, deserialize_with = "present")]
    pub art87_case: Option<Option<ExitArt87Case>>,
    #[cfg_attr(feature = "openapi", schema(value_type = Option<CivilDate>))]
    #[serde(default, deserialize_with = "present")]
    pub art87_date: Option<Option<CivilDate>>,
    #[cfg_attr(feature = "openapi", schema(value_type = Option<i32>))]
    #[serde(default, deserialize_with = "present")]
    pub notice_days: Option<Option<i32>>,
    #[cfg_attr(feature = "openapi", schema(value_type = Option<Uuid>))]
    #[serde(default, deserialize_with = "present")]
    pub takeover_employee_id: Option<Option<Uuid>>,
}

/// A field that is present (`Some`), with its value or null.
fn present<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}

/// Confirm a DRAFT case.
#[derive(Debug, Clone, Copy, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct ExitConfirmInput {
    pub version: i32,
}

/// Cancel an open case.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct ExitCancelInput {
    pub version: i32,
    /// WITHDRAWN only for a resignation not yet accepted, within 7 days of its submission; for the case of an
    /// approved resignation request the only reason taken, at any time, with `note`.
    pub reason: ExitCancelReason,
    /// Up to 500 characters; required for the case of an approved resignation request.
    pub note: Option<String>,
}

// --- stored row ----------------------------------------------------------------------------------

/// A case as stored.
#[derive(Debug, Clone)]
pub(crate) struct Stored {
    pub(crate) id: Uuid,
    pub(crate) employee_id: Uuid,
    terms: ExitTerms,
    internal_reason: Option<String>,
    rehire_eligible: Option<bool>,
    notice_required_days: i32,
    notice_given_days: i32,
    takeover_employee_id: Option<Uuid>,
    access_ends: ExitAccessEnds,
    pub(crate) status: ExitCaseStatus,
    version: i32,
    cancel_reason: Option<ExitCancelReason>,
    cancel_note: Option<String>,
    confirmed_at: Option<DateTime<Utc>>,
    cancelled_at: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
    completed_at: Option<DateTime<Utc>>,
    close_reason: Option<ExitCloseReason>,
    close_note: Option<String>,
}

fn decode<T>(value: Option<T>) -> Result<T, sqlx::Error> {
    value.ok_or_else(|| sqlx::Error::Decode("unknown exit case code".into()))
}

pub(crate) fn to_stored(row: &PgRow) -> Result<Stored, sqlx::Error> {
    let art87: Option<String> = row.try_get("art87_case")?;
    let cancel: Option<String> = row.try_get("cancel_reason")?;
    let closed: Option<String> = row.try_get("close_reason")?;
    Ok(Stored {
        id: row.try_get("id")?,
        employee_id: row.try_get("employee_id")?,
        terms: ExitTerms {
            legal_reason: decode(ExitLegalReason::from_db(row.try_get("legal_reason")?))?,
            initiated_by: decode(ExitInitiatedBy::from_db(row.try_get("initiated_by")?))?,
            notice_date: row.try_get("notice_date")?,
            last_working_day: row.try_get("last_working_day")?,
            notice_days: row.try_get("notice_days")?,
            resignation_submitted_on: row.try_get("resignation_submitted_on")?,
            deferred_until: row.try_get("deferred_until")?,
            deferral_reason: row.try_get("deferral_reason")?,
            objection_heard_on: row.try_get("objection_heard_on")?,
            consent_on: row.try_get("consent_on")?,
            art87_case: art87
                .map(|v| decode(ExitArt87Case::from_db(&v)))
                .transpose()?,
            art87_date: row.try_get("art87_date")?,
        },
        internal_reason: row.try_get("internal_reason")?,
        rehire_eligible: row.try_get("rehire_eligible")?,
        notice_required_days: row.try_get("notice_required_days")?,
        notice_given_days: row.try_get("notice_given_days")?,
        takeover_employee_id: row.try_get("takeover_employee_id")?,
        access_ends: decode(ExitAccessEnds::from_db(row.try_get("access_ends")?))?,
        status: decode(ExitCaseStatus::from_db(row.try_get("status")?))?,
        version: row.try_get("version")?,
        cancel_reason: cancel
            .map(|v| decode(ExitCancelReason::from_db(&v)))
            .transpose()?,
        cancel_note: row.try_get("cancel_note")?,
        confirmed_at: row.try_get("confirmed_at")?,
        cancelled_at: row.try_get("cancelled_at")?,
        created_at: row.try_get("created_at")?,
        completed_at: row.try_get("completed_at")?,
        close_reason: closed
            .map(|v| decode(ExitCloseReason::from_db(&v)))
            .transpose()?,
        close_note: row.try_get("close_note")?,
    })
}

pub(crate) async fn load(
    tx: &mut TenantTx,
    id: Uuid,
    lock: bool,
) -> Result<Option<Stored>, AppError> {
    const LOAD_LOCKED: &str = concat!(
        "SELECT ",
        case_columns!(),
        " FROM exit_cases WHERE tenant_id = $1 AND id = $2 FOR UPDATE"
    );
    const LOAD: &str = concat!(
        "SELECT ",
        case_columns!(),
        " FROM exit_cases WHERE tenant_id = $1 AND id = $2"
    );
    let query = if lock {
        sqlx::query(LOAD_LOCKED)
    } else {
        sqlx::query(LOAD)
    };
    let row = query
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(query_failed("read exit case"))?;
    row.as_ref()
        .map(to_stored)
        .transpose()
        .map_err(query_failed("decode exit case"))
}

/// id, kind, changes, actor, created_at.
type EventRow = (Uuid, String, Value, Option<Uuid>, DateTime<Utc>);

async fn events_of(tx: &mut TenantTx, case_id: Uuid) -> Result<Vec<ExitCaseEvent>, AppError> {
    let rows: Vec<EventRow> = sqlx::query_as(
        "SELECT id, kind, changes, actor_membership_id, created_at FROM exit_case_events \
         WHERE tenant_id = $1 AND case_id = $2 ORDER BY created_at, id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(case_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read exit case events"))?;
    let who: Vec<Uuid> = rows.iter().filter_map(|row| row.3).collect();
    let people = people::insights::refs_by_employee_or_membership(tx, &who).await?;
    rows.into_iter()
        .map(|(id, kind, changes, actor, at)| {
            Ok(ExitCaseEvent {
                id,
                kind: ExitCaseEventKind::from_db(&kind).ok_or_else(AppError::internal)?,
                changes,
                actor_membership_id: actor,
                actor: actor.and_then(|by| people.get(&by).cloned()),
                created_at: Timestamp::from_datetime(at),
            })
        })
        .collect()
}

pub(crate) async fn add_event(
    tx: &mut TenantTx,
    case_id: Uuid,
    kind: ExitCaseEventKind,
    changes: Value,
    actor: Option<Uuid>,
) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO exit_case_events (tenant_id, case_id, kind, changes, actor_membership_id) \
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(case_id)
    .bind(kind.db_value())
    .bind(changes)
    .bind(actor)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("insert exit case event"))?;
    Ok(())
}

/// 403 SELF_EXIT_CASE when the employee is the caller himself: nobody opens, changes, confirms or
/// cancels his own exit case (security review s596-4).
pub(crate) async fn refuse_self(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    employee_id: Uuid,
) -> Result<(), AppError> {
    let membership = people::directory::employee_facts(tx, employee_id)
        .await?
        .and_then(|facts| facts.membership_id);
    if membership == Some(caller.principal.membership_id) {
        return Err(AppError {
            code: kernel::ErrorCode::Forbidden,
            message: "Nobody may handle his own exit case.".to_owned(),
            details: vec![crate::field_error("employee_id", "SELF_EXIT_CASE")],
        });
    }
    Ok(())
}

// --- the person ----------------------------------------------------------------------------------

/// What the rules read of the employee, and his membership. `None` = not in this company.
async fn person_of(
    tx: &mut TenantTx,
    employee_id: Uuid,
    last_working_day: NaiveDate,
) -> Result<Option<(ExitPerson, Option<Uuid>)>, AppError> {
    let Some(facts) = people::directory::employee_facts(tx, employee_id).await? else {
        return Ok(None);
    };
    // The same contract the settlement reads: the one that covers the last working day.
    let fixed_term = crate::exit_lines::contract_on(tx, employee_id, last_working_day)
        .await?
        .map(|contract| contract.fixed_term);
    Ok(Some((
        ExitPerson {
            hire_date: facts.hire_date,
            female: facts.gender == "FEMALE",
            fixed_term,
        },
        facts.membership_id,
    )))
}

/// The case as the API shows it. `private_for` = the reader's membership when the internal reason
/// may be shown (one case read by HR; `None` in lists): never to the leaver himself (security
/// review s596-4); `events` = its history (empty in lists).
pub(crate) async fn view(
    tx: &mut TenantTx,
    stored: Stored,
    today: NaiveDate,
    private_for: Option<Uuid>,
    events: Vec<ExitCaseEvent>,
) -> Result<ExitCase, AppError> {
    let (person, membership) = person_of(tx, stored.employee_id, stored.terms.last_working_day)
        .await?
        .ok_or_else(AppError::internal)?;
    let with_private = private_for.is_some_and(|reader| membership != Some(reader));
    let fixed = person.fixed_term.unwrap_or(false);
    let figures = exit_rules::notice(&stored.terms, fixed);
    let mut warnings: Vec<String> = exit_rules::warnings(
        &stored.terms,
        &person,
        &figures,
        stored.status.is_open(),
        today,
    )
    .into_iter()
    .map(str::to_owned)
    .collect();
    if stored.status.is_open()
        && let Some(membership) = membership
        && access::roles::is_only_active_owner(tx, membership).await?
    {
        warnings.push("ONLY_ADMIN".to_owned());
    }
    if stored.status == ExitCaseStatus::InProgress
        && loans::run_payout::carried_for(tx, stored.employee_id).await?
    {
        warnings.push(crate::decision::LOAN_PAYOUT_IN_PAYROLL.to_owned());
    }
    let settlement = settlements::of_exit_case(tx, stored.id).await?;
    if settlement.is_some_and(|s| s.nothing_to_pay()) {
        // As `overdue` of the list: no payment of the company is late.
        warnings.retain(|warning| warning != "PAYMENT_OVERDUE");
    }
    let employee_owes = settlement.and_then(|s| s.owed_by_employee());
    if employee_owes.is_some() && stored.status.is_open() {
        warnings.push("EMPLOYEE_OWES".to_owned());
    }
    let (resignation_request_id, resignation_accepted_on) =
        match crate::resignations::of_exit_case(tx, stored.id).await? {
            Some((id, accepted)) => (Some(id), accepted),
            None => (None, None),
        };
    let changed: Option<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT max(created_at) FROM exit_case_events WHERE tenant_id = $1 AND case_id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(stored.id)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("read when an exit case changed"))?;
    let terms = &stored.terms;
    let resignation = terms
        .resignation_submitted_on
        .filter(|_| terms.legal_reason.is_resignation());
    let date = |d: Option<NaiveDate>| d.map(CivilDate::from_naive);
    Ok(ExitCase {
        id: stored.id,
        employee_id: stored.employee_id,
        initiated_by: terms.initiated_by,
        legal_reason: terms.legal_reason,
        articles: terms.legal_reason.articles().to_owned(),
        settlement_type: terms.legal_reason.settlement_type(),
        internal_reason: stored.internal_reason.filter(|_| with_private),
        rehire_eligible: stored.rehire_eligible,
        notice_date: CivilDate::from_naive(terms.notice_date),
        last_working_day: CivilDate::from_naive(terms.last_working_day),
        notice_days: terms.notice_days,
        notice_required_days: stored.notice_required_days,
        notice_given_days: stored.notice_given_days,
        notice_shortfall_days: (stored.notice_required_days - stored.notice_given_days).max(0),
        notice_owed_by: figures.owed_by,
        due_by: CivilDate::from_naive(exit_rules::due_by(
            terms.initiated_by,
            terms.last_working_day,
        )),
        resignation_submitted_on: date(terms.resignation_submitted_on),
        deemed_accepted_on: date(
            resignation.map(|on| exit_rules::deemed_accepted_on(on, terms.deferred_until)),
        ),
        withdrawal_open_until: date(resignation.map(exit_rules::withdrawal_open_until)),
        deferred_until: date(terms.deferred_until),
        deferral_reason: terms.deferral_reason.clone(),
        objection_heard_on: date(terms.objection_heard_on),
        consent_on: date(terms.consent_on),
        art87_case: terms.art87_case,
        art87_date: date(terms.art87_date),
        takeover_employee_id: stored.takeover_employee_id,
        access_ends: stored.access_ends,
        status: stored.status,
        version: stored.version,
        settlement_id: settlement.map(|s| s.id),
        settlement_status: settlement.map(|s| s.status),
        employee_owes,
        resignation_request_id,
        resignation_accepted_on,
        cancel_reason: stored.cancel_reason,
        cancel_note: stored.cancel_note,
        warnings,
        confirmed_at: stored.confirmed_at.map(Timestamp::from_datetime),
        cancelled_at: stored.cancelled_at.map(Timestamp::from_datetime),
        completed_at: stored.completed_at.map(Timestamp::from_datetime),
        close_reason: stored.close_reason,
        close_note: stored.close_note,
        created_at: Timestamp::from_datetime(stored.created_at),
        updated_at: Timestamp::from_datetime(changed.unwrap_or(stored.created_at)),
        tasks: None,
        overdue: None,
        business_unit: None,
        pay_group: None,
        events,
    })
}

// --- checks --------------------------------------------------------------------------------------

/// A trimmed free text, empty = none, at most `max` characters.
pub(crate) fn text(
    value: Option<&str>,
    field: &str,
    max: usize,
) -> Result<Option<String>, AppError> {
    let value = value.map(str::trim).filter(|v| !v.is_empty());
    if value.is_some_and(|v| v.chars().count() > max) {
        return Err(invalid(field, "TOO_LONG"));
    }
    Ok(value.map(str::to_owned))
}

/// The terms and the person check out (400 with every problem); the takeover person is another
/// employee of the company. Returns the person and his membership.
async fn check(
    tx: &mut TenantTx,
    employee_id: Uuid,
    terms: &ExitTerms,
    takeover: Option<Uuid>,
    today: NaiveDate,
    confirming: bool,
) -> Result<(ExitPerson, Option<Uuid>), AppError> {
    let (person, membership) = person_of(tx, employee_id, terms.last_working_day)
        .await?
        .ok_or_else(|| invalid("employee_id", "NOT_FOUND"))?;
    let mut problems = exit_rules::problems(terms, &person, today);
    if confirming {
        problems.extend(exit_rules::confirm_problems(terms));
    }
    if let Some(takeover) = takeover {
        if takeover == employee_id {
            problems.push(("takeover_employee_id".to_owned(), "SAME_EMPLOYEE"));
        } else if people::directory::employee_facts(tx, takeover)
            .await?
            .is_none()
        {
            problems.push(("takeover_employee_id".to_owned(), "NOT_FOUND"));
        }
    }
    if !problems.is_empty() {
        return Err(AppError::validation(
            problems
                .into_iter()
                .map(|(field, code)| field_error(field, code))
                .collect(),
        ));
    }
    Ok((person, membership))
}

fn stale() -> AppError {
    conflict(
        "The exit case changed since it was read.",
        "version",
        "STALE_VERSION",
    )
}

fn not_open() -> AppError {
    conflict("The exit case is closed.", "status", "NOT_OPEN")
}

/// The case row-locked, at the version read, still open (404 / 409).
pub(crate) async fn lock_open(
    tx: &mut TenantTx,
    id: Uuid,
    version: i32,
) -> Result<Stored, AppError> {
    let stored = load(tx, id, true).await?.ok_or_else(AppError::not_found)?;
    if stored.version != version {
        return Err(stale());
    }
    if !stored.status.is_open() {
        return Err(not_open());
    }
    Ok(stored)
}

/// Dates, codes and status of a case for history and audit (never a free text).
fn snapshot(terms: &ExitTerms, extra: &Stored) -> Map<String, Value> {
    let mut map = Map::new();
    map.insert("initiated_by".into(), json!(terms.initiated_by));
    map.insert("legal_reason".into(), json!(terms.legal_reason));
    map.insert("notice_date".into(), json!(terms.notice_date));
    map.insert("last_working_day".into(), json!(terms.last_working_day));
    map.insert("notice_days".into(), json!(terms.notice_days));
    map.insert(
        "resignation_submitted_on".into(),
        json!(terms.resignation_submitted_on),
    );
    map.insert("deferred_until".into(), json!(terms.deferred_until));
    map.insert("objection_heard_on".into(), json!(terms.objection_heard_on));
    map.insert("consent_on".into(), json!(terms.consent_on));
    map.insert("art87_case".into(), json!(terms.art87_case));
    map.insert("art87_date".into(), json!(terms.art87_date));
    map.insert("rehire_eligible".into(), json!(extra.rehire_eligible));
    map.insert(
        "takeover_employee_id".into(),
        json!(extra.takeover_employee_id),
    );
    map.insert("access_ends".into(), json!(extra.access_ends));
    map.insert("status".into(), json!(extra.status));
    map
}

/// `{field: {from, to}}` of what moved; free texts as `{changed: true}`.
fn diff(before: &Stored, after: &Stored) -> Value {
    let old = snapshot(&before.terms, before);
    let new = snapshot(&after.terms, after);
    let mut changes = Map::new();
    for (field, to) in &new {
        let from = old.get(field).cloned().unwrap_or(Value::Null);
        if &from != to {
            changes.insert(field.clone(), json!({ "from": from, "to": to }));
        }
    }
    for (field, moved) in [
        (
            "internal_reason",
            before.internal_reason != after.internal_reason,
        ),
        (
            "deferral_reason",
            before.terms.deferral_reason != after.terms.deferral_reason,
        ),
    ] {
        if moved {
            changes.insert(field.into(), json!({ "changed": true }));
        }
    }
    Value::Object(changes)
}

// --- the settlement of a case --------------------------------------------------------------------

/// Makes (or recalculates) the settlement DRAFT of a case with the type of its reason and its last
/// day (R13): an open DRAFT of the employee without a case is taken over. 409 when the settlement
/// is already sent (SETTLEMENT_PENDING: take the approval request back first), CONFIRMED
/// (SETTLEMENT_CONFIRMED) or belongs to something else (OPEN_SETTLEMENT). Audited as the
/// settlement's own create / recalculate.
async fn ensure_settlement(
    module: &Eos,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    stored: &Stored,
) -> Result<Uuid, AppError> {
    let termination = stored.terms.legal_reason.settlement_type();
    let last_day = stored.terms.last_working_day;
    let actor = Actor::from_principal(&caller.principal);
    let open = settlements::lock_open_of(tx, stored.employee_id).await?;
    let (id, before, after) = match open {
        Some((id, SettlementStatus::Draft, linked)) if linked.is_none_or(|c| c == stored.id) => {
            // Tied first: the calculation reads the notice of the case it is tied to (S2).
            if linked.is_none() {
                settlements::link_exit_case(tx, id, stored.id).await?;
            }
            let current = settlements::lock_draft(tx, id).await?;
            let mut after =
                settlements::recalculate_in(module, tx, &current, termination, last_day).await?;
            let me = caller.principal.membership_id;
            settlement_sheets::ask_by_system(module, tx, &mut after, Some(me)).await?;
            (id, Some(settlements::amounts(&current)), after)
        }
        Some((_, SettlementStatus::PendingApproval, Some(linked))) if linked == stored.id => {
            return Err(conflict(
                "The settlement of this exit case was sent for approval: take the request back first.",
                "settlement",
                "SETTLEMENT_PENDING",
            ));
        }
        Some((_, SettlementStatus::Confirmed, Some(linked))) if linked == stored.id => {
            return Err(conflict(
                "The settlement of this exit case is confirmed.",
                "settlement",
                "SETTLEMENT_CONFIRMED",
            ));
        }
        Some(_) => {
            return Err(conflict(
                "The employee already has an open end-of-service settlement.",
                "employee_id",
                "OPEN_SETTLEMENT",
            ));
        }
        None => {
            let created = settlements::create_for_case_in(
                module,
                tx,
                stored.employee_id,
                termination,
                last_day,
                Some(caller.principal.membership_id),
                stored.id,
            )
            .await?;
            (created.id, None, created)
        }
    };
    audit::record(
        tx,
        &actor,
        meta,
        AuditEvent {
            action: if before.is_some() {
                settlements::SETTLEMENT_RECALCULATED
            } else {
                settlements::SETTLEMENT_CREATED
            },
            entity_type: "eos_settlement",
            entity_id: Some(id),
            before,
            after: Some(settlements::amounts(&after)),
        },
    )
    .await?;
    Ok(id)
}

// --- opened by a resignation request --------------------------------------------------------------

/// Opens the DRAFT case of a finally approved resignation request (T-0257, the worker): a
/// RESIGNATION by the employee, the request day as notice date and submission day, the last working
/// day he proposed and the notice figures the approver was shown. `None` when the employee already
/// has an open case or left with a completed one (nothing is written). Nobody is the creator: history and audit name the system.
pub(crate) async fn open_for_resignation(
    tx: &mut TenantTx,
    request: &crate::resignations::ResignationRequest,
) -> Result<Option<Uuid>, AppError> {
    if completed_of(tx, request.employee_id).await?.is_some() {
        return Ok(None);
    }
    let id: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO exit_cases (tenant_id, employee_id, initiated_by, legal_reason, notice_date, last_working_day, \
         notice_required_days, notice_given_days, resignation_submitted_on) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $5) \
         ON CONFLICT (tenant_id, employee_id) WHERE status IN ('DRAFT', 'IN_PROGRESS') DO NOTHING RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(request.employee_id)
    .bind(ExitInitiatedBy::Employee.db_value())
    .bind(ExitLegalReason::Resignation.db_value())
    .bind(request.requested_on.as_naive())
    .bind(request.last_working_day.as_naive())
    .bind(request.notice_required_days)
    .bind(request.notice_given_days)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("insert the exit case of a resignation request"))?;
    let Some(id) = id else {
        return Ok(None);
    };
    let stored = load(tx, id, false).await?.ok_or_else(AppError::internal)?;
    let mut snapshot = snapshot(&stored.terms, &stored);
    snapshot.insert("resignation_request_id".into(), json!(request.id));
    let snapshot = Value::Object(snapshot);
    add_event(tx, id, ExitCaseEventKind::Created, snapshot.clone(), None).await?;
    audit::record(
        tx,
        &Actor::System,
        &RequestMeta::default(),
        AuditEvent {
            action: EXIT_CASE_CREATED,
            entity_type: "exit_case",
            entity_id: Some(id),
            before: None,
            after: Some(snapshot),
        },
    )
    .await?;
    Ok(Some(id))
}

// --- services ------------------------------------------------------------------------------------

/// Needs `eos.exit.manage`. 400 every problem of the terms (unknown employee, dates, fields the
/// reason does not take); 409 OPEN_CASE when the employee already has an open case, CASE_COMPLETED
/// when he left with a completed one. The notice figures are computed and stored. History + audit (no free text).
pub async fn create(
    module: &Eos,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &ExitCaseInput,
) -> Result<ExitCase, AppError> {
    let internal_reason = text(
        input.internal_reason.as_deref(),
        "internal_reason",
        MAX_INTERNAL_REASON,
    )?;
    let terms = ExitTerms {
        legal_reason: input.legal_reason,
        initiated_by: input.initiated_by,
        notice_date: input.notice_date.as_naive(),
        last_working_day: input.last_working_day.as_naive(),
        notice_days: input.notice_days,
        resignation_submitted_on: input.resignation_submitted_on.map(|d| d.as_naive()),
        deferred_until: input.deferred_until.map(|d| d.as_naive()),
        deferral_reason: input
            .deferral_reason
            .as_deref()
            .map(str::trim)
            .filter(|r| !r.is_empty())
            .map(str::to_owned),
        objection_heard_on: input.objection_heard_on.map(|d| d.as_naive()),
        consent_on: input.consent_on.map(|d| d.as_naive()),
        art87_case: input.art87_case,
        art87_date: input.art87_date.map(|d| d.as_naive()),
    };
    let today = module.today();
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, EXIT_MANAGE).await?;
    refuse_self(&mut tx, caller, input.employee_id).await?;
    let (person, _) = check(
        &mut tx,
        input.employee_id,
        &terms,
        input.takeover_employee_id,
        today,
        false,
    )
    .await?;
    if completed_of(&mut tx, input.employee_id).await?.is_some() {
        return Err(conflict(
            "The employee has left already: his exit case is completed.",
            "employee_id",
            "CASE_COMPLETED",
        ));
    }
    let figures = exit_rules::notice(&terms, person.fixed_term.unwrap_or(false));
    let access_ends = input.access_ends.unwrap_or_default();
    let id: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO exit_cases (tenant_id, employee_id, initiated_by, legal_reason, internal_reason, rehire_eligible, \
         notice_date, last_working_day, notice_days, notice_required_days, notice_given_days, resignation_submitted_on, \
         deferred_until, deferral_reason, objection_heard_on, consent_on, art87_case, art87_date, takeover_employee_id, \
         access_ends, created_by_membership_id) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19, $20, $21) \
         ON CONFLICT (tenant_id, employee_id) WHERE status IN ('DRAFT', 'IN_PROGRESS') DO NOTHING RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(input.employee_id)
    .bind(terms.initiated_by.db_value())
    .bind(terms.legal_reason.db_value())
    .bind(&internal_reason)
    .bind(input.rehire_eligible)
    .bind(terms.notice_date)
    .bind(terms.last_working_day)
    .bind(terms.notice_days)
    .bind(figures.required)
    .bind(figures.given)
    .bind(terms.resignation_submitted_on)
    .bind(terms.deferred_until)
    .bind(&terms.deferral_reason)
    .bind(terms.objection_heard_on)
    .bind(terms.consent_on)
    .bind(terms.art87_case.map(ExitArt87Case::db_value))
    .bind(terms.art87_date)
    .bind(input.takeover_employee_id)
    .bind(access_ends.db_value())
    .bind(caller.principal.membership_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("insert exit case"))?;
    let id = id.ok_or_else(|| {
        conflict(
            "The employee already has an open exit case.",
            "employee_id",
            "OPEN_CASE",
        )
    })?;
    let stored = load(&mut tx, id, false)
        .await?
        .ok_or_else(AppError::internal)?;
    let snapshot = Value::Object(snapshot(&stored.terms, &stored));
    add_event(
        &mut tx,
        id,
        ExitCaseEventKind::Created,
        snapshot.clone(),
        Some(caller.principal.membership_id),
    )
    .await?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: EXIT_CASE_CREATED,
            entity_type: "exit_case",
            entity_id: Some(id),
            before: None,
            after: Some(snapshot),
        },
    )
    .await?;
    let events = events_of(&mut tx, id).await?;
    let created = view(
        &mut tx,
        stored,
        today,
        Some(caller.principal.membership_id),
        events,
    )
    .await?;
    tx.commit().await?;
    Ok(created)
}

pub(crate) fn decode_cursor(cursor: &str) -> Result<(DateTime<Utc>, Uuid), AppError> {
    let bad = || invalid("cursor", "INVALID_VALUE");
    let (micros, id) = cursor.split_once('_').ok_or_else(bad)?;
    let at = DateTime::from_timestamp_micros(micros.parse().map_err(|_| bad())?).ok_or_else(bad)?;
    Ok((at, Uuid::try_parse(id).map_err(|_| bad())?))
}

/// Needs `eos.exit.read`. 404 unknown (another company's id included). With the history.
pub async fn get(module: &Eos, caller: &Caller<'_>, id: Uuid) -> Result<ExitCase, AppError> {
    let today = module.today();
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, EXIT_READ).await?;
    let stored = load(&mut tx, id, false)
        .await?
        .ok_or_else(AppError::not_found)?;
    let events = events_of(&mut tx, id).await?;
    let found = view(
        &mut tx,
        stored,
        today,
        Some(caller.principal.membership_id),
        events,
    )
    .await?;
    tx.commit().await?;
    Ok(found)
}

/// The COMPLETED case the employee left with: none when he was hired again after it.
pub(crate) async fn completed_of(
    tx: &mut TenantTx,
    employee_id: Uuid,
) -> Result<Option<Uuid>, AppError> {
    let Some(facts) = people::directory::employee_facts(tx, employee_id).await? else {
        return Ok(None);
    };
    sqlx::query_scalar(
        "SELECT id FROM exit_cases WHERE tenant_id = $1 AND employee_id = $2 AND status = 'COMPLETED' \
           AND last_working_day >= $3 ORDER BY completed_at DESC NULLS LAST, id DESC LIMIT 1",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(facts.hire_date)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find the case he left with"))
}

/// The case as it is now, for its reader, with the history.
pub(crate) async fn reread(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    id: Uuid,
    today: NaiveDate,
) -> Result<ExitCase, AppError> {
    let stored = load(tx, id, false).await?.ok_or_else(AppError::internal)?;
    let events = events_of(tx, id).await?;
    let reader = Some(caller.principal.membership_id);
    view(tx, stored, today, reader, events).await
}

/// Needs `eos.exit.read`. The employee's open case (DRAFT / IN_PROGRESS), else the COMPLETED one he left with, with its history; 404
/// when there is none or the employee is not in the company.
pub async fn open_of_employee(
    module: &Eos,
    caller: &Caller<'_>,
    employee_id: Uuid,
) -> Result<ExitCase, AppError> {
    let today = module.today();
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, EXIT_READ).await?;
    let id: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM exit_cases WHERE tenant_id = $1 AND employee_id = $2 AND status IN ('DRAFT', 'IN_PROGRESS')",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("find open exit case"))?;
    let id = match id {
        Some(id) => id,
        None => completed_of(&mut tx, employee_id)
            .await?
            .ok_or_else(AppError::not_found)?,
    };
    let found = reread(&mut tx, caller, id, today).await?;
    tx.commit().await?;
    Ok(found)
}

/// The patch applied to a stored case (pure).
fn patched(before: &Stored, patch: &ExitCasePatch) -> Result<Stored, AppError> {
    let mut after = before.clone();
    let t = &mut after.terms;
    let naive = |d: Option<CivilDate>| d.map(|d| d.as_naive());
    if let Some(v) = patch.initiated_by {
        t.initiated_by = v;
    }
    if let Some(v) = patch.legal_reason {
        t.legal_reason = v;
    }
    if let Some(v) = patch.notice_date {
        t.notice_date = v.as_naive();
    }
    if let Some(v) = patch.last_working_day {
        t.last_working_day = v.as_naive();
    }
    if let Some(v) = patch.notice_days {
        t.notice_days = v;
    }
    if let Some(v) = patch.resignation_submitted_on {
        t.resignation_submitted_on = naive(v);
    }
    if let Some(v) = patch.deferred_until {
        t.deferred_until = naive(v);
    }
    if let Some(v) = &patch.deferral_reason {
        t.deferral_reason = v
            .as_deref()
            .map(str::trim)
            .filter(|r| !r.is_empty())
            .map(str::to_owned);
    }
    if let Some(v) = patch.objection_heard_on {
        t.objection_heard_on = naive(v);
    }
    if let Some(v) = patch.consent_on {
        t.consent_on = naive(v);
    }
    if let Some(v) = patch.art87_case {
        t.art87_case = v;
    }
    if let Some(v) = patch.art87_date {
        t.art87_date = naive(v);
    }
    if let Some(v) = &patch.internal_reason {
        after.internal_reason = text(v.as_deref(), "internal_reason", MAX_INTERNAL_REASON)?;
    }
    if let Some(v) = patch.rehire_eligible {
        after.rehire_eligible = v;
    }
    if let Some(v) = patch.takeover_employee_id {
        after.takeover_employee_id = v;
    }
    if let Some(v) = patch.access_ends {
        after.access_ends = v;
    }
    Ok(after)
}

/// Needs `eos.exit.manage`. 404 unknown; 409 STALE_VERSION, NOT_OPEN; 400 every problem of the
/// new terms (an IN_PROGRESS case also keeps what confirmation needed). R13: a new reason or last
/// day of an IN_PROGRESS case recalculates its settlement DRAFT (409 SETTLEMENT_PENDING when it was
/// sent for approval). History with old and new values; audited.
pub async fn update(
    module: &Eos,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    patch: &ExitCasePatch,
) -> Result<ExitCase, AppError> {
    let today = module.today();
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, EXIT_MANAGE).await?;
    let before = lock_open(&mut tx, id, patch.version).await?;
    refuse_self(&mut tx, caller, before.employee_id).await?;
    let mut after = patched(&before, patch)?;
    let confirmed = before.status == ExitCaseStatus::InProgress;
    let (person, _) = check(
        &mut tx,
        before.employee_id,
        &after.terms,
        after.takeover_employee_id,
        today,
        confirmed,
    )
    .await?;
    let figures = exit_rules::notice(&after.terms, person.fixed_term.unwrap_or(false));
    after.notice_required_days = figures.required;
    after.notice_given_days = figures.given;
    after.version = before.version + 1;
    // Everything the settlement reads from the case: its type, its day and its notice money (S2).
    let (was, now) = (&before.terms, &after.terms);
    let moved = now.legal_reason != was.legal_reason
        || now.last_working_day != was.last_working_day
        || now.initiated_by != was.initiated_by
        || now.consent_on != was.consent_on
        || (after.notice_required_days, after.notice_given_days)
            != (before.notice_required_days, before.notice_given_days);
    let t = &after.terms;
    sqlx::query(
        "UPDATE exit_cases SET initiated_by = $3, legal_reason = $4, internal_reason = $5, rehire_eligible = $6, \
         notice_date = $7, last_working_day = $8, notice_days = $9, notice_required_days = $10, \
         notice_given_days = $11, resignation_submitted_on = $12, deferred_until = $13, deferral_reason = $14, \
         objection_heard_on = $15, consent_on = $16, art87_case = $17, art87_date = $18, \
         takeover_employee_id = $19, access_ends = $20, version = $21 \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(t.initiated_by.db_value())
    .bind(t.legal_reason.db_value())
    .bind(&after.internal_reason)
    .bind(after.rehire_eligible)
    .bind(t.notice_date)
    .bind(t.last_working_day)
    .bind(t.notice_days)
    .bind(after.notice_required_days)
    .bind(after.notice_given_days)
    .bind(t.resignation_submitted_on)
    .bind(t.deferred_until)
    .bind(&t.deferral_reason)
    .bind(t.objection_heard_on)
    .bind(t.consent_on)
    .bind(t.art87_case.map(ExitArt87Case::db_value))
    .bind(t.art87_date)
    .bind(after.takeover_employee_id)
    .bind(after.access_ends.db_value())
    .bind(after.version)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("update exit case"))?;
    // After the row: the settlement reads the notice figures of the stored case.
    if confirmed && moved {
        ensure_settlement(module, &mut tx, caller, meta, &after).await?;
    }
    let changes = diff(&before, &after);
    add_event(
        &mut tx,
        id,
        ExitCaseEventKind::Changed,
        changes.clone(),
        Some(caller.principal.membership_id),
    )
    .await?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: EXIT_CASE_UPDATED,
            entity_type: "exit_case",
            entity_id: Some(id),
            before: Some(Value::Object(snapshot(&before.terms, &before))),
            after: Some(changes),
        },
    )
    .await?;
    let stored = load(&mut tx, id, false)
        .await?
        .ok_or_else(AppError::internal)?;
    let events = events_of(&mut tx, id).await?;
    let updated = view(
        &mut tx,
        stored,
        today,
        Some(caller.principal.membership_id),
        events,
    )
    .await?;
    tx.commit().await?;
    Ok(updated)
}

/// Tells the task engine that the exit case was confirmed (the exit plan that fits the leaver opens its
/// tasks, once per case) or, with `cancelled`, that it was cancelled (its open tasks end). The tasks hang on
/// the settlement and name the case as their source (`tasks::engine::EXIT_CONFIRMED`, T-0258). Ids and
/// codes only; published in the transaction of the change, so the two never part.
async fn announce(
    tx: &mut TenantTx,
    case_id: Uuid,
    employee_id: Uuid,
    settlement_id: Uuid,
    cancelled: bool,
) -> Result<(), AppError> {
    let state = if cancelled {
        "EXIT_CANCELLED"
    } else {
        "EXIT_CONFIRMED"
    };
    let payload = json!({
        "record_type": "EOS_SETTLEMENT", "record_id": settlement_id, "state": state,
        "cancelled": cancelled, "source_ref": case_id, "employee_id": employee_id,
    });
    jobs::publish(tx, DomainEvent::new(RECORD_STATE_CHANGED, payload))
        .await
        .map_err(|_| AppError::internal())?;
    Ok(())
}

/// Needs `eos.exit.manage`. DRAFT → IN_PROGRESS. 404; 409 STALE_VERSION, NOT_DRAFT; 400 the dates
/// the reason needs (R8 Art. 80 objection date, mutual consent, Art. 87 case); 409 `employee_id`
/// LAST_ADMIN when he is the company's only active owner (R11: another member must hold it first);
/// then the settlement DRAFT is made (or an open draft of his taken over and recalculated) with the
/// settlement type of the reason and the case's id. One transaction; history + audit.
pub async fn confirm(
    module: &Eos,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &ExitConfirmInput,
) -> Result<ExitCase, AppError> {
    let today = module.today();
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, EXIT_MANAGE).await?;
    let stored = lock_open(&mut tx, id, input.version).await?;
    refuse_self(&mut tx, caller, stored.employee_id).await?;
    if stored.status != ExitCaseStatus::Draft {
        return Err(conflict(
            "Only a draft exit case can be confirmed.",
            "status",
            "NOT_DRAFT",
        ));
    }
    let (_, membership) = check(
        &mut tx,
        stored.employee_id,
        &stored.terms,
        stored.takeover_employee_id,
        today,
        true,
    )
    .await?;
    if let Some(membership) = membership {
        // Serialized with every removal of an owner: both cannot see "another owner is left".
        access::roles::lock_owner_set(&mut tx).await?;
        if access::roles::is_only_active_owner(&mut tx, membership).await? {
            return Err(conflict(
                "The employee is the company's only owner: give another member the owner role first.",
                "employee_id",
                "LAST_ADMIN",
            ));
        }
    }
    // No run pays him a loan from now on (T-0279 S5). The settlement is locked before his loans, as where it is decided.
    settlements::lock_open_of(&mut tx, stored.employee_id).await?;
    loans::run_payout::leaves(
        &mut tx,
        &payroll::time_locks::LockedMonths,
        (&Actor::from_principal(&caller.principal), meta),
        stored.employee_id,
    )
    .await?;
    let settlement_id = ensure_settlement(module, &mut tx, caller, meta, &stored).await?;
    sqlx::query(
        "UPDATE exit_cases SET status = 'IN_PROGRESS', confirmed_at = now(), version = version + 1 \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("confirm exit case"))?;
    announce(&mut tx, id, stored.employee_id, settlement_id, false).await?;
    let changes = json!({
        "status": {"from": ExitCaseStatus::Draft, "to": ExitCaseStatus::InProgress},
        "settlement_id": {"from": null, "to": settlement_id},
    });
    add_event(
        &mut tx,
        id,
        ExitCaseEventKind::Confirmed,
        changes.clone(),
        Some(caller.principal.membership_id),
    )
    .await?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: EXIT_CASE_CONFIRMED,
            entity_type: "exit_case",
            entity_id: Some(id),
            before: Some(json!({ "status": ExitCaseStatus::Draft })),
            after: Some(changes),
        },
    )
    .await?;
    let stored = load(&mut tx, id, false)
        .await?
        .ok_or_else(AppError::internal)?;
    let events = events_of(&mut tx, id).await?;
    let confirmed = view(
        &mut tx,
        stored,
        today,
        Some(caller.principal.membership_id),
        events,
    )
    .await?;
    tx.commit().await?;
    Ok(confirmed)
}

/// Needs `eos.exit.manage`. 404; 409 STALE_VERSION, NOT_OPEN; R12: an IN_PROGRESS case only up to
/// and including its last working day (409 AFTER_LAST_DAY); WITHDRAWN (R7) only for a resignation
/// still DRAFT (409 ALREADY_ACCEPTED) within 7 days of its submission (409 WITHDRAWAL_CLOSED;
/// 400 NOT_FOR_REASON otherwise). The case of an approved resignation request (T-0257) is cancelled only
/// as WITHDRAWN with a `note` (400 REQUIRED): the recorded, agreed withdrawal, without the 7 days; any
/// other reason is 409 `reason` RESIGNATION_APPROVED_NEEDS_CASE. The settlement DRAFT of the case is cancelled with it; a sent or
/// confirmed settlement blocks (409 SETTLEMENT_PENDING / SETTLEMENT_CONFIRMED). History + audit.
pub async fn cancel(
    module: &Eos,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &ExitCancelInput,
) -> Result<ExitCase, AppError> {
    let note = text(input.note.as_deref(), "note", MAX_CANCEL_NOTE)?;
    let today = module.today();
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, EXIT_MANAGE).await?;
    let stored = lock_open(&mut tx, id, input.version).await?;
    refuse_self(&mut tx, caller, stored.employee_id).await?;
    let terms = &stored.terms;
    if stored.status == ExitCaseStatus::InProgress && today > terms.last_working_day {
        return Err(conflict(
            "The last working day has passed: the exit case can no longer be cancelled.",
            "status",
            "AFTER_LAST_DAY",
        ));
    }
    // The case of an approved resignation (d876-2): the company accepted it, so the case goes only with a
    // recorded withdrawal: WITHDRAWN and why; the history says who and when.
    let resignation = crate::resignations::approved_on_case(&mut tx, id).await?;
    if resignation.is_some() {
        if input.reason != ExitCancelReason::Withdrawn {
            return Err(conflict(
                "The employee's resignation is approved: its exit case can be cancelled only by recording that the \
                 resignation was withdrawn, with the reason.",
                "reason",
                "RESIGNATION_APPROVED_NEEDS_CASE",
            ));
        }
        if note.is_none() {
            return Err(invalid("note", "REQUIRED"));
        }
    } else if input.reason == ExitCancelReason::Withdrawn {
        let Some(submitted) = terms
            .resignation_submitted_on
            .filter(|_| terms.legal_reason.is_resignation())
        else {
            return Err(invalid("reason", "NOT_FOR_REASON"));
        };
        if stored.status != ExitCaseStatus::Draft {
            return Err(conflict(
                "The resignation was accepted: it can no longer be withdrawn.",
                "status",
                "ALREADY_ACCEPTED",
            ));
        }
        if today > exit_rules::withdrawal_open_until(submitted) {
            return Err(conflict(
                "A resignation can be withdrawn only within 7 days of its submission.",
                "reason",
                "WITHDRAWAL_CLOSED",
            ));
        }
    }
    let settlement = settlements::of_exit_case(&mut tx, id).await?;
    // A confirmed case told the task engine to open its exit plan: tell it that the case is off.
    let announced = settlement
        .as_ref()
        .map(|s| s.id)
        .filter(|_| stored.status == ExitCaseStatus::InProgress);
    if let Some(settlement) = settlement {
        let settlement_id = settlement.id;
        match settlement.status {
            SettlementStatus::Draft => {
                settlements::cancel_draft_in(&mut tx, settlement_id).await?;
                earlier_months::released(&mut tx, caller, meta, (settlement_id, None)).await?;
                audit::record(
                    &mut tx,
                    &Actor::from_principal(&caller.principal),
                    meta,
                    AuditEvent {
                        action: SETTLEMENT_CANCELLED,
                        entity_type: "eos_settlement",
                        entity_id: Some(settlement_id),
                        before: Some(json!({ "status": SettlementStatus::Draft })),
                        after: Some(json!({ "status": SettlementStatus::Cancelled })),
                    },
                )
                .await?;
            }
            SettlementStatus::PendingApproval => {
                return Err(conflict(
                    "The settlement of this exit case was sent for approval: take the request back first.",
                    "settlement",
                    "SETTLEMENT_PENDING",
                ));
            }
            SettlementStatus::Confirmed => {
                return Err(conflict(
                    "The settlement of this exit case is confirmed.",
                    "settlement",
                    "SETTLEMENT_CONFIRMED",
                ));
            }
            SettlementStatus::Cancelled => {}
        }
    }
    sqlx::query(
        "UPDATE exit_cases SET status = 'CANCELLED', cancel_reason = $3, cancel_note = $4, cancelled_at = now(), \
         version = version + 1 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(input.reason.db_value())
    .bind(&note)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("cancel exit case"))?;
    if let Some(settlement_id) = announced {
        announce(&mut tx, id, stored.employee_id, settlement_id, true).await?;
    }
    let mut changes = json!({
        "status": {"from": stored.status, "to": ExitCaseStatus::Cancelled},
        "cancel_reason": {"from": null, "to": input.reason},
    });
    if note.is_some()
        && let Some(map) = changes.as_object_mut()
    {
        map.insert("cancel_note".into(), json!({ "changed": true }));
    }
    add_event(
        &mut tx,
        id,
        ExitCaseEventKind::Cancelled,
        changes.clone(),
        Some(caller.principal.membership_id),
    )
    .await?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: EXIT_CASE_CANCELLED,
            entity_type: "exit_case",
            entity_id: Some(id),
            before: Some(json!({ "status": stored.status, "resignation_request_id": resignation })),
            after: Some(changes),
        },
    )
    .await?;
    let stored = load(&mut tx, id, false)
        .await?
        .ok_or_else(AppError::internal)?;
    let events = events_of(&mut tx, id).await?;
    let cancelled = view(
        &mut tx,
        stored,
        today,
        Some(caller.principal.membership_id),
        events,
    )
    .await?;
    tx.commit().await?;
    Ok(cancelled)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_patch_tells_null_from_absent() {
        let patch: ExitCasePatch = serde_json::from_value(json!({
            "version": 3, "internal_reason": null, "notice_days": 45
        }))
        .unwrap();
        assert_eq!(patch.internal_reason, Some(None));
        assert_eq!(patch.notice_days, Some(Some(45)));
        assert_eq!(patch.takeover_employee_id, None);
        assert!(serde_json::from_value::<ExitCasePatch>(json!({"version": 1, "x": 1})).is_err());
    }

    #[test]
    fn codes_round_trip() {
        for s in [
            ExitCaseStatus::Draft,
            ExitCaseStatus::InProgress,
            ExitCaseStatus::Completed,
            ExitCaseStatus::Cancelled,
        ] {
            assert_eq!(ExitCaseStatus::from_db(s.db_value()), Some(s));
            assert_eq!(json!(s), json!(s.db_value()));
        }
        for r in [
            ExitCancelReason::Withdrawn,
            ExitCancelReason::DecidedOtherwise,
            ExitCancelReason::EnteredInError,
        ] {
            assert_eq!(ExitCancelReason::from_db(r.db_value()), Some(r));
            assert_eq!(json!(r), json!(r.db_value()));
        }
        for a in [ExitAccessEnds::EndOfLastDay, ExitAccessEnds::OnConfirm] {
            assert_eq!(json!(a), json!(a.db_value()));
        }
        for reason in ExitLegalReason::ALL {
            assert_eq!(json!(reason), json!(reason.db_value()));
        }
        for by in [
            ExitInitiatedBy::Employee,
            ExitInitiatedBy::Employer,
            ExitInitiatedBy::Both,
            ExitInitiatedBy::None,
        ] {
            assert_eq!(json!(by), json!(by.db_value()));
        }
    }
}
