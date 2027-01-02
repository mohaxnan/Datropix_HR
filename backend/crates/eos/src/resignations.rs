//! The employee's own resignation request (card T-0257 slice 1, migration 0115).
//!
//! - He asks with a proposed last working day and a reason ([`create`]); the request goes through the
//!   approvals engine as built-in type [`RESIGNATION_TYPE_CODE`]. The notice the law requires of him
//!   (by his contract), the days he gives and the shortfall are computed here, stored and sent as
//!   facts: the approver reads them, nothing is blocked by them.
//! - **No approver is named here.** The type is created switched off and without a chain
//!   ([`resignation_type`], [`ensure_type`]); a company takes resignation requests once it switches
//!   the type on and gives it a chain in its approvals settings ([`settings`] shows where it stands).
//! - Finally approved (job [`crate::resignation_decision`]): one exit case is opened, DRAFT, with the
//!   request day as its notice date, tied to the request both ways. Rejected or cancelled: nothing
//!   else changes.
//! - He may take it back until the final approval ([`withdraw`]), whatever the type's own cancel
//!   setting says.
//!
//! The note is his own words: it is stored under RLS and shown to him and to HR on the one request;
//! it never enters a list, an approval fact, the audit, a log or a history row. The reason code stays
//! on the request too and is NOT an approval fact: a chain condition cannot ask about it, so no path
//! is chosen by it and nobody learns the reason from the path a request took.
//!
//! Not in this slice: a request sent by HR for somebody else, papers, a company list of reasons.

use std::sync::Arc;

use access::{Caller, Target};
use approvals::config::BuiltinType;
use approvals::requests::{Decision, SubmitInput};
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Days, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, Clock, PageInfo, PageRequest, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use sqlx::postgres::PgRow;
use uuid::Uuid;

use crate::exit_rules::{self, ExitInitiatedBy, ExitLegalReason, ExitTerms, NoticeFigures};
use crate::{EXIT_READ, Eos, conflict, field_error, invalid, query_failed};

/// The approvals request type of a resignation.
pub const RESIGNATION_TYPE_CODE: &str = "resignation";
/// The module name of the type in the approvals events (not `eos`: a resignation moves no money).
pub const RESIGNATION_MODULE: &str = "exit";

pub const RESIGNATION_REQUESTED: Action = Action::new("eos.resignation.request");
pub const RESIGNATION_WITHDRAWN: Action = Action::new("eos.resignation.withdraw");
/// The job applied a decision.
pub const RESIGNATION_DECIDED: Action = Action::new("eos.resignation.decide");
const ENTITY_TYPE: &str = "resignation_request";

/// The note of a request.
pub const MAX_REASON_NOTE: usize = 500;
/// The last working day lies at most this far ahead.
pub const MAX_AHEAD_DAYS: u64 = 366;
/// His own requests shown to him.
const MINE_LIMIT: i64 = 20;

/// The built-in type: no default chain and switched off (see the module docs).
pub fn resignation_type() -> BuiltinType {
    BuiltinType {
        code: RESIGNATION_TYPE_CODE,
        module: RESIGNATION_MODULE,
        name_ar: "طلب استقالة",
        name_en: "Resignation request",
        default_steps: Vec::new(),
    }
}

/// Writes the type row (off, no chain) the first time anybody needs it.
pub async fn ensure_type(tx: &mut TenantTx) -> Result<(), AppError> {
    approvals::config::ensure_optional_builtin_type(tx, &resignation_type()).await
}

/// Why he resigns. The list is the api's (the database keeps a code): a company list can replace it
/// without a new table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ResignationReason {
    BetterOpportunity,
    Personal,
    Family,
    Relocation,
    Study,
    WorkConditions,
    /// Needs the note.
    Other,
}

impl ResignationReason {
    pub const ALL: [ResignationReason; 7] = [
        ResignationReason::BetterOpportunity,
        ResignationReason::Personal,
        ResignationReason::Family,
        ResignationReason::Relocation,
        ResignationReason::Study,
        ResignationReason::WorkConditions,
        ResignationReason::Other,
    ];

    pub const fn db_value(self) -> &'static str {
        match self {
            ResignationReason::BetterOpportunity => "BETTER_OPPORTUNITY",
            ResignationReason::Personal => "PERSONAL",
            ResignationReason::Family => "FAMILY",
            ResignationReason::Relocation => "RELOCATION",
            ResignationReason::Study => "STUDY",
            ResignationReason::WorkConditions => "WORK_CONDITIONS",
            ResignationReason::Other => "OTHER",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|v| v.db_value() == value)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ResignationStatus {
    /// Waits for the approvers.
    Pending,
    /// Finally approved: the exit case was opened (or `case_problem` says why not).
    Approved,
    Rejected,
    /// Taken back by the employee.
    Withdrawn,
    /// Its approval request was cancelled by somebody else.
    Cancelled,
}

impl ResignationStatus {
    pub const ALL: [ResignationStatus; 5] = [
        ResignationStatus::Pending,
        ResignationStatus::Approved,
        ResignationStatus::Rejected,
        ResignationStatus::Withdrawn,
        ResignationStatus::Cancelled,
    ];

    pub const fn db_value(self) -> &'static str {
        match self {
            ResignationStatus::Pending => "PENDING",
            ResignationStatus::Approved => "APPROVED",
            ResignationStatus::Rejected => "REJECTED",
            ResignationStatus::Withdrawn => "WITHDRAWN",
            ResignationStatus::Cancelled => "CANCELLED",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|v| v.db_value() == value)
    }
}

/// Why an approved request opened no exit case.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ResignationCaseProblem {
    /// The employee already had an open exit case when the request was approved.
    OpenCase,
}

impl ResignationCaseProblem {
    pub const fn db_value(self) -> &'static str {
        match self {
            ResignationCaseProblem::OpenCase => "OPEN_CASE",
        }
    }
}

/// A resignation request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ResignationRequest {
    pub id: Uuid,
    pub employee_id: Uuid,
    /// The day it was sent (Asia/Riyadh): the notice date of the exit case.
    pub requested_on: CivilDate,
    pub last_working_day: CivilDate,
    pub reason_code: ResignationReason,
    /// His own words; null in lists.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub reason_note: Option<String>,
    /// The notice the law requires of him: 30 days under an indefinite contract, none under a fixed
    /// term (Art. 75).
    pub notice_required_days: i32,
    /// `last_working_day − requested_on`: the day the request is sent is not a day of notice (0 = leaving today).
    pub notice_given_days: i32,
    /// `notice_required_days − notice_given_days`, at least 0. Information for the approver.
    pub notice_shortfall_days: i32,
    pub status: ResignationStatus,
    /// The approval request that decides it.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub approval_request_id: Option<Uuid>,
    /// The exit case the approval opened.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub exit_case_id: Option<Uuid>,
    /// Approved without a new exit case: why.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub case_problem: Option<ResignationCaseProblem>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub decided_at: Option<Timestamp>,
    /// The day the company accepted the resignation: the Saudi day of the final approval. Null unless
    /// APPROVED; nothing is ever accepted by the passing of days.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub accepted_on: Option<CivilDate>,
    /// Days since it was sent, while it waits for a decision (0 = sent today); null once decided.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub open_days: Option<i32>,
    /// APPROVED, then taken back with the company's agreement: the day HR recorded it by cancelling the
    /// exit case as WITHDRAWN (who and why are on the case).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub withdrawal_recorded_on: Option<CivilDate>,
    pub created_at: Timestamp,
}

impl ResignationRequest {
    /// With the days it has waited on `today`.
    fn on(mut self, today: NaiveDate) -> Self {
        self.open_days = (self.status == ResignationStatus::Pending).then(|| {
            let days = (today - self.requested_on.as_naive()).num_days().max(0);
            i32::try_from(days).unwrap_or(i32::MAX)
        });
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ResignationRequestPage {
    pub items: Vec<ResignationRequest>,
    pub page: PageInfo,
}

/// The caller's own resignation requests.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct MyResignationRequests {
    /// The company takes resignation requests (switched on, with a chain) and the caller has an
    /// employee file.
    pub available: bool,
    /// Newest first, at most 20.
    pub items: Vec<ResignationRequest>,
}

/// Where the company stands with resignation requests.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ResignationSettings {
    /// The approvals request type: switch it on and give it a chain there.
    pub request_type_id: Uuid,
    pub enabled: bool,
    /// Active chains of the type.
    pub active_chains: i32,
    /// Switched on and given a chain: employees can send a request.
    pub available: bool,
}

/// A new resignation request (for oneself).
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct ResignationRequestInput {
    /// Today or later, at most 366 days ahead.
    pub last_working_day: CivilDate,
    pub reason_code: ResignationReason,
    /// Up to 500 characters; required with OTHER.
    pub reason_note: Option<String>,
}

/// The list filter.
#[derive(Debug, Clone, Copy, Default)]
pub struct ResignationFilter {
    pub status: Option<ResignationStatus>,
    pub employee_id: Option<Uuid>,
}

// `updated_at` of a decided request is the moment its decision was applied: it never changes again. The exit
// case that was open then is the one an approval with OPEN_CASE found.
macro_rules! request_columns {
    () => {
        "id, employee_id, requested_on, last_working_day, reason_code, reason_note, notice_required_days, \
         notice_given_days, notice_shortfall_days, status, approval_request_id, exit_case_id, case_problem, \
         decided_at, created_at, \
         (SELECT c.cancelled_at FROM exit_cases c WHERE c.tenant_id = resignation_requests.tenant_id \
            AND resignation_requests.status = 'APPROVED' AND c.cancel_reason = 'WITHDRAWN' \
            AND (c.id = resignation_requests.exit_case_id \
                 OR (resignation_requests.case_problem = 'OPEN_CASE' \
                     AND c.employee_id = resignation_requests.employee_id \
                     AND c.created_at <= resignation_requests.updated_at \
                     AND c.cancelled_at >= resignation_requests.updated_at)) \
          ORDER BY c.cancelled_at LIMIT 1) AS withdrawal_recorded_at"
    };
}

fn to_request(row: &PgRow) -> Result<ResignationRequest, sqlx::Error> {
    let unknown = || sqlx::Error::Decode("unknown resignation request code".into());
    let requested: NaiveDate = row.try_get("requested_on")?;
    let last: NaiveDate = row.try_get("last_working_day")?;
    let reason: String = row.try_get("reason_code")?;
    let status: String = row.try_get("status")?;
    let problem: Option<String> = row.try_get("case_problem")?;
    let decided: Option<DateTime<Utc>> = row.try_get("decided_at")?;
    let created: DateTime<Utc> = row.try_get("created_at")?;
    let withdrawn: Option<DateTime<Utc>> = row.try_get("withdrawal_recorded_at")?;
    let civil = |at: DateTime<Utc>| CivilDate::from_naive(approvals::saudi_date(at));
    let status = ResignationStatus::from_db(&status).ok_or_else(unknown)?;
    Ok(ResignationRequest {
        id: row.try_get("id")?,
        employee_id: row.try_get("employee_id")?,
        requested_on: CivilDate::from_naive(requested),
        last_working_day: CivilDate::from_naive(last),
        reason_code: ResignationReason::from_db(&reason).ok_or_else(unknown)?,
        reason_note: row.try_get("reason_note")?,
        notice_required_days: row.try_get("notice_required_days")?,
        notice_given_days: row.try_get("notice_given_days")?,
        notice_shortfall_days: row.try_get("notice_shortfall_days")?,
        status,
        approval_request_id: row.try_get("approval_request_id")?,
        exit_case_id: row.try_get("exit_case_id")?,
        case_problem: problem.map(|_| ResignationCaseProblem::OpenCase),
        decided_at: decided.map(Timestamp::from_datetime),
        accepted_on: decided
            .filter(|_| status == ResignationStatus::Approved)
            .map(civil),
        open_days: None,
        withdrawal_recorded_on: withdrawn.map(civil),
        created_at: Timestamp::from_datetime(created),
    })
}

async fn load(
    tx: &mut TenantTx,
    id: Uuid,
    lock: bool,
) -> Result<Option<ResignationRequest>, AppError> {
    const LOAD_LOCKED: &str = concat!(
        "SELECT ",
        request_columns!(),
        " FROM resignation_requests WHERE tenant_id = $1 AND id = $2 FOR UPDATE"
    );
    const LOAD: &str = concat!(
        "SELECT ",
        request_columns!(),
        " FROM resignation_requests WHERE tenant_id = $1 AND id = $2"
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
        .map_err(query_failed("read resignation request"))?;
    row.as_ref()
        .map(to_request)
        .transpose()
        .map_err(query_failed("decode resignation request"))
}

/// The request that opened exit case `case_id`, if one did, and the day the company accepted it.
pub(crate) async fn of_exit_case(
    tx: &mut TenantTx,
    case_id: Uuid,
) -> Result<Option<(Uuid, Option<CivilDate>)>, AppError> {
    let found: Option<(Uuid, Option<DateTime<Utc>>)> = sqlx::query_as(
        "SELECT id, decided_at FROM resignation_requests WHERE tenant_id = $1 AND exit_case_id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(case_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find the resignation request of an exit case"))?;
    Ok(found.map(|(id, decided)| {
        let accepted = decided.map(|at| CivilDate::from_naive(approvals::saudi_date(at)));
        (id, accepted)
    }))
}

/// The APPROVED request that stands on the open exit case `case_id` (d876-2): it opened the case, or its
/// approval found the case already open (OPEN_CASE).
pub(crate) async fn approved_on_case(
    tx: &mut TenantTx,
    case_id: Uuid,
) -> Result<Option<Uuid>, AppError> {
    sqlx::query_scalar(
        "SELECT r.id FROM resignation_requests r JOIN exit_cases c ON c.tenant_id = r.tenant_id AND c.id = $2 \
         WHERE r.tenant_id = $1 AND r.status = 'APPROVED' \
           AND (r.exit_case_id = c.id OR (r.case_problem = 'OPEN_CASE' AND r.employee_id = c.employee_id \
                AND c.created_at <= r.updated_at)) \
         ORDER BY r.updated_at DESC LIMIT 1",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(case_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find the approved resignation of an exit case"))
}

/// Whether the employee of a request is still active, and its last working day. `None` = unknown request.
async fn standing(tx: &mut TenantTx, id: Uuid) -> Result<Option<(bool, NaiveDate)>, AppError> {
    let Some(request) = load(tx, id, false).await? else {
        return Ok(None);
    };
    let active = people::directory::employee_facts(tx, request.employee_id)
        .await?
        .is_some_and(|facts| facts.active);
    Ok(Some((active, request.last_working_day.as_naive())))
}

fn no_longer_active() -> AppError {
    conflict(
        "The employee is no longer active.",
        "employee_id",
        "INACTIVE",
    )
}

/// The decide guard of resignation requests (s938-3, s876-6), for every engine that decides or resubmits:
/// - the final approval is refused (409 `employee_id` INACTIVE) once the employee is no longer active.
///   Rejecting, returning and withdrawing stay possible;
/// - a returned request is not sent again by an inactive employee (the same 409), nor after its last
///   working day has passed (409 `last_working_day` IN_THE_PAST: he withdraws it and asks again).
struct ResignationGuard {
    clock: Arc<dyn Clock>,
}

/// The guard of resignation requests (wired by the composition root with the other modules' guards).
pub fn decide_guard(clock: Arc<dyn Clock>) -> Arc<dyn approvals::DecideGuard> {
    Arc::new(ResignationGuard { clock })
}

impl approvals::DecideGuard for ResignationGuard {
    fn check<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        attempt: approvals::DecideAttempt<'a>,
    ) -> approvals::GuardFuture<'a> {
        Box::pin(async move {
            let (Some(RESIGNATION_MODULE), Decision::Approve, true, Some(id)) = (
                attempt.module,
                attempt.decision,
                attempt.last_step,
                attempt.entity_ref,
            ) else {
                return Ok(());
            };
            match standing(tx, id).await? {
                Some((false, _)) => Err(no_longer_active()),
                _ => Ok(()),
            }
        })
    }

    fn check_resubmit<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        attempt: approvals::ResubmitAttempt<'a>,
    ) -> approvals::GuardFuture<'a> {
        Box::pin(async move {
            let (Some(RESIGNATION_MODULE), Some(id)) = (attempt.module, attempt.entity_ref) else {
                return Ok(());
            };
            match standing(tx, id).await? {
                Some((false, _)) => Err(no_longer_active()),
                Some((true, last)) if last < approvals::saudi_date(self.clock.now()) => {
                    Err(conflict(
                        "The last working day of this request has passed. Withdraw it and send a new one.",
                        "last_working_day",
                        "IN_THE_PAST",
                    ))
                }
                _ => Ok(()),
            }
        })
    }
}

// --- rules (pure) --------------------------------------------------------------------------------

/// The input checks out (400 with every problem). Returns the cleaned note.
fn check_input(
    input: &ResignationRequestInput,
    today: NaiveDate,
) -> Result<Option<String>, AppError> {
    let mut problems = Vec::new();
    let last = input.last_working_day.as_naive();
    let latest = today
        .checked_add_days(Days::new(MAX_AHEAD_DAYS))
        .unwrap_or(today);
    if last < today {
        problems.push(field_error("last_working_day", "IN_THE_PAST"));
    } else if last > latest {
        problems.push(field_error("last_working_day", "TOO_FAR_AHEAD"));
    }
    let note = input
        .reason_note
        .as_deref()
        .map(str::trim)
        .filter(|note| !note.is_empty());
    match note {
        None if input.reason_code == ResignationReason::Other => {
            problems.push(field_error("reason_note", "REQUIRED"));
        }
        Some(note) if note.chars().count() > MAX_REASON_NOTE => {
            problems.push(field_error("reason_note", "TOO_LONG"));
        }
        _ => {}
    }
    if problems.is_empty() {
        Ok(note.map(str::to_owned))
    } else {
        Err(AppError::validation(problems))
    }
}

/// The notice of a resignation sent on `requested_on` with this last working day (Art. 75: the rules
/// of the exit case, so the case opened later says the same).
pub fn notice_of(
    requested_on: NaiveDate,
    last_working_day: NaiveDate,
    fixed_term: bool,
) -> NoticeFigures {
    let terms = ExitTerms {
        legal_reason: ExitLegalReason::Resignation,
        initiated_by: ExitInitiatedBy::Employee,
        notice_date: requested_on,
        last_working_day,
        notice_days: None,
        resignation_submitted_on: Some(requested_on),
        deferred_until: None,
        deferral_reason: None,
        objection_heard_on: None,
        consent_on: None,
        art87_case: None,
        art87_date: None,
    };
    exit_rules::notice(&terms, fixed_term)
}

fn not_available() -> AppError {
    conflict(
        "The company does not take resignation requests here yet.",
        "request_type_code",
        "NOT_AVAILABLE",
    )
}

// --- services ------------------------------------------------------------------------------------

/// The caller's own employee: 403 without `approvals.request.submit`, `None` when no file is linked.
async fn own_employee(tx: &mut TenantTx, caller: &Caller<'_>) -> Result<Option<Uuid>, AppError> {
    caller.grants(tx, approvals::REQUEST_SUBMIT).await?;
    people::directory::employee_of_membership(tx, caller.principal.membership_id).await
}

async fn takes_requests(tx: &mut TenantTx) -> Result<bool, AppError> {
    ensure_type(tx).await?;
    Ok(approvals::config::switch_of(tx, RESIGNATION_TYPE_CODE)
        .await?
        .is_some_and(|switch| switch.takes_requests()))
}

/// `GET /v1/me/resignation-requests`. Needs `approvals.request.submit`. A member without an employee
/// file gets `available = false` and no item.
pub async fn mine(module: &Eos, caller: &Caller<'_>) -> Result<MyResignationRequests, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let Some(employee) = own_employee(&mut tx, caller).await? else {
        tx.commit().await?;
        return Ok(MyResignationRequests {
            available: false,
            items: Vec::new(),
        });
    };
    let available = takes_requests(&mut tx).await?;
    let rows = sqlx::query(concat!(
        "SELECT ",
        request_columns!(),
        " FROM resignation_requests WHERE tenant_id = $1 AND employee_id = $2 \
         ORDER BY created_at DESC, id DESC LIMIT $3"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee)
    .bind(MINE_LIMIT)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list own resignation requests"))?;
    let items = rows
        .iter()
        .map(to_request)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode resignation request"))?;
    tx.commit().await?;
    let today = module.today();
    let items = items.into_iter().map(|item| item.on(today)).collect();
    Ok(MyResignationRequests { available, items })
}

/// `POST /v1/me/resignation-requests`. Needs `approvals.request.submit` and an employee file of one's
/// own (400 `employee_id` NOT_LINKED), of an active employee (INACTIVE). 400 a bad day or note; 409
/// `request_type_code` NOT_AVAILABLE (the company has not switched the kind on, gave it no chain, or
/// made its own type with this code before that was refused), `status` REQUEST_OPEN (one waits
/// already), `employee_id` OPEN_CASE (he has an open exit case). The approvals engine may still refuse
/// (who may submit, no matching chain). Audited without the note.
pub async fn create(
    module: &Eos,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &ResignationRequestInput,
) -> Result<ResignationRequest, AppError> {
    let today = module.today();
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let employee = own_employee(&mut tx, caller)
        .await?
        .ok_or_else(|| invalid("employee_id", "NOT_LINKED"))?;
    // His login may still work after he left (s876-2): refused as leave, letters and loans refuse him.
    let active = people::directory::employee_facts(&mut tx, employee)
        .await?
        .is_some_and(|facts| facts.active);
    if !active {
        return Err(invalid("employee_id", "INACTIVE"));
    }
    let note = check_input(input, today)?;
    if !takes_requests(&mut tx).await? {
        return Err(not_available());
    }
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let open_case: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM exit_cases WHERE tenant_id = $1 AND employee_id = $2 \
         AND status IN ('DRAFT', 'IN_PROGRESS'))",
    )
    .bind(tenant)
    .bind(employee)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("check open exit case"))?;
    if open_case
        || crate::exit_cases::completed_of(&mut tx, employee)
            .await?
            .is_some()
    {
        return Err(conflict(
            "You already have an exit case.",
            "employee_id",
            "OPEN_CASE",
        ));
    }
    let last = input.last_working_day.as_naive();
    // The contract that covers the last working day, the one the exit case opened on approval reads.
    let fixed_term = crate::exit_lines::contract_on(&mut tx, employee, last)
        .await?
        .is_some_and(|contract| contract.fixed_term);
    let figures = notice_of(today, last, fixed_term);
    let id: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO resignation_requests (tenant_id, employee_id, requested_on, last_working_day, reason_code, \
         reason_note, notice_required_days, notice_given_days, notice_shortfall_days, requested_by_membership_id) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) \
         ON CONFLICT (tenant_id, employee_id) WHERE status = 'PENDING' DO NOTHING RETURNING id",
    )
    .bind(tenant)
    .bind(employee)
    .bind(today)
    .bind(last)
    .bind(input.reason_code.db_value())
    .bind(&note)
    .bind(figures.required)
    .bind(figures.given)
    .bind(figures.shortfall)
    .bind(caller.principal.membership_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("insert resignation request"))?;
    let id = id.ok_or_else(|| {
        conflict(
            "A resignation request is already waiting. Withdraw it first.",
            "status",
            "REQUEST_OPEN",
        )
    })?;
    let approval = approvals::requests::submit_in(
        &module.approvals,
        &mut tx,
        caller,
        meta,
        &SubmitInput {
            request_type_code: RESIGNATION_TYPE_CODE.to_owned(),
            subject_ref: Some(employee),
            entity_ref: Some(id),
            facts: Some(json!({
                "last_working_day": last.to_string(),
                "notice_required_days": figures.required,
                "notice_given_days": figures.given,
                "notice_shortfall_days": figures.shortfall,
            })),
        },
    )
    .await?;
    sqlx::query(
        "UPDATE resignation_requests SET approval_request_id = $3 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tenant)
    .bind(id)
    .bind(approval.id)
    .execute(&mut *tx)
    .await
    .map_err(query_failed(
        "link a resignation request to its approval request",
    ))?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: RESIGNATION_REQUESTED,
            entity_type: ENTITY_TYPE,
            entity_id: Some(id),
            before: None,
            after: Some(json!({
                "employee_id": employee, "requested_on": today, "last_working_day": last,
                "reason_code": input.reason_code.db_value(), "with_note": note.is_some(),
                "notice_required_days": figures.required, "notice_given_days": figures.given,
                "approval_request_id": approval.id,
            })),
        },
    )
    .await?;
    let created = load(&mut tx, id, false)
        .await?
        .ok_or_else(AppError::internal)?;
    tx.commit().await?;
    Ok(created.on(today))
}

/// `POST /v1/me/resignation-requests/{request_id}/withdraw`: the employee takes his PENDING request
/// back; its approval request is cancelled in the same transaction and nothing else changes.
/// Somebody else's or unknown: 404; no longer pending (finally approved, rejected, withdrawn): 409
/// `status` NOT_PENDING. Audited.
pub async fn withdraw(
    module: &Eos,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
) -> Result<ResignationRequest, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let employee = own_employee(&mut tx, caller)
        .await?
        .ok_or_else(AppError::not_found)?;
    let current = load(&mut tx, id, true)
        .await?
        .filter(|request| request.employee_id == employee)
        .ok_or_else(AppError::not_found)?;
    let not_pending = || {
        conflict(
            "This resignation request is no longer waiting.",
            "status",
            "NOT_PENDING",
        )
    };
    let approval = match (current.status, current.approval_request_id) {
        (ResignationStatus::Pending, Some(approval)) => approval,
        _ => return Err(not_pending()),
    };
    // Decided meanwhile (the job has not moved the row yet): the approvals engine refuses with 409.
    approvals::requests::withdraw_in(&module.approvals, &mut tx, caller, meta, approval)
        .await
        .map_err(|error| match error.code {
            kernel::ErrorCode::Conflict => not_pending(),
            _ => error,
        })?;
    sqlx::query(
        "UPDATE resignation_requests SET status = 'WITHDRAWN', decided_at = now() \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("withdraw resignation request"))?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: RESIGNATION_WITHDRAWN,
            entity_type: ENTITY_TYPE,
            entity_id: Some(id),
            before: Some(json!({ "status": current.status })),
            after: Some(json!({ "status": ResignationStatus::Withdrawn, "employee_id": employee })),
        },
    )
    .await?;
    let after = load(&mut tx, id, false)
        .await?
        .ok_or_else(AppError::internal)?;
    tx.commit().await?;
    Ok(after)
}

/// `GET /v1/eos/resignation-settings`. Needs `eos.exit.read` (company-wide). Writes the type row
/// (off, no chain) when the company has none yet, so the approvals settings can show it.
pub async fn settings(module: &Eos, caller: &Caller<'_>) -> Result<ResignationSettings, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, EXIT_READ).await?;
    ensure_type(&mut tx).await?;
    let switch = approvals::config::switch_of(&mut tx, RESIGNATION_TYPE_CODE)
        .await?
        .ok_or_else(AppError::internal)?;
    tx.commit().await?;
    Ok(ResignationSettings {
        request_type_id: switch.id,
        enabled: switch.enabled,
        active_chains: switch.active_chains,
        available: switch.takes_requests(),
    })
}

/// `GET /v1/eos/resignation-requests`. Needs `eos.exit.read` (company-wide). Newest first; no note.
pub async fn list(
    module: &Eos,
    caller: &Caller<'_>,
    filter: ResignationFilter,
    page: &PageRequest,
) -> Result<ResignationRequestPage, AppError> {
    let after = page
        .cursor
        .as_deref()
        .map(crate::exit_cases::decode_cursor)
        .transpose()?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, EXIT_READ).await?;
    let (after_at, after_id) = after.unzip();
    let rows = sqlx::query(concat!(
        "SELECT ",
        request_columns!(),
        " FROM resignation_requests WHERE tenant_id = $1 \
           AND ($2::uuid IS NULL OR employee_id = $2) AND ($3::text IS NULL OR status = $3) \
           AND ($4::timestamptz IS NULL OR (created_at, id) < ($4, $5)) \
         ORDER BY created_at DESC, id DESC LIMIT $6"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(filter.employee_id)
    .bind(filter.status.map(ResignationStatus::db_value))
    .bind(after_at)
    .bind(after_id)
    .bind(i64::from(page.limit) + 1)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list resignation requests"))?;
    let mut items = rows
        .iter()
        .map(to_request)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode resignation request"))?;
    tx.commit().await?;
    let limit = usize::try_from(page.limit).unwrap_or(usize::MAX);
    let more = items.len() > limit;
    items.truncate(limit);
    let today = module.today();
    let mut items: Vec<ResignationRequest> = items.into_iter().map(|item| item.on(today)).collect();
    for item in &mut items {
        item.reason_note = None;
    }
    let page = match items.last().filter(|_| more) {
        Some(last) => PageInfo::more(format!(
            "{}_{}",
            last.created_at.as_datetime().timestamp_micros(),
            last.id.simple()
        ))
        .map_err(|_| AppError::internal())?,
        None => PageInfo::last(),
    };
    Ok(ResignationRequestPage { items, page })
}

/// `GET /v1/eos/resignation-requests/{request_id}`. For who holds `eos.exit.read` (company-wide) and for
/// whoever is a step of the request's own approval path (s876-8): this is where an approver reads the reason
/// and the note, which are never approval facts. Anyone else: 403, the employee himself included (he reads
/// his own under `/v1/me`). 404 unknown (another company's id included) for a holder of the right.
pub async fn get(
    module: &Eos,
    caller: &Caller<'_>,
    id: Uuid,
) -> Result<ResignationRequest, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let found = load(&mut tx, id, false).await?;
    let reads_exits = caller
        .access
        .grants(&mut tx, &caller.principal, EXIT_READ)
        .await?
        .covers(&caller.principal, &Target::Tenant);
    if !reads_exits {
        let approval = found
            .as_ref()
            .and_then(|request| request.approval_request_id);
        let in_path = match approval {
            Some(approval) => {
                let engine = &module.approvals;
                approvals::requests::is_in_path(engine, &mut tx, &caller.principal, approval)
                    .await?
            }
            None => false,
        };
        if !in_path {
            return Err(access::AccessDenied.into());
        }
    }
    let found = found.ok_or_else(AppError::not_found)?;
    tx.commit().await?;
    Ok(found.on(module.today()))
}

// --- the decision (worker) -----------------------------------------------------------------------

/// The decision the approvals engine reached.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResignationDecision {
    Approved,
    Rejected,
    Cancelled,
}

/// Applies the decision of approval request `approval` on resignation request `id`. `None`: no
/// PENDING request of that approval request (another record, withdrawn, or applied before).
/// APPROVED opens the exit case in the same transaction: exactly one, because the row is locked and
/// leaves PENDING with it. When the employee already has an open case none is opened and the request
/// says so (`case_problem`). Audited as the system.
pub(crate) async fn decide(
    tx: &mut TenantTx,
    (id, approval): (Uuid, Uuid),
    decision: ResignationDecision,
) -> Result<Option<ResignationStatus>, AppError> {
    let Some(current) = load(tx, id, true).await?.filter(|request| {
        request.status == ResignationStatus::Pending
            && request.approval_request_id == Some(approval)
    }) else {
        return Ok(None);
    };
    let status = match decision {
        ResignationDecision::Approved => ResignationStatus::Approved,
        ResignationDecision::Rejected => ResignationStatus::Rejected,
        ResignationDecision::Cancelled => ResignationStatus::Cancelled,
    };
    let exit_case = if status == ResignationStatus::Approved {
        crate::exit_cases::open_for_resignation(tx, &current).await?
    } else {
        None
    };
    // The moment of the decision itself, not of this job: its day is the day of acceptance (d876-1).
    let decided_at = approvals::requests::decided_at(tx, approval)
        .await?
        .unwrap_or_else(Utc::now);
    let accepted_on =
        (status == ResignationStatus::Approved).then(|| approvals::saudi_date(decided_at));
    let problem = (status == ResignationStatus::Approved && exit_case.is_none())
        .then_some(ResignationCaseProblem::OpenCase);
    sqlx::query(
        "UPDATE resignation_requests SET status = $3, exit_case_id = $4, case_problem = $5, decided_at = $6 \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(status.db_value())
    .bind(exit_case)
    .bind(problem.map(ResignationCaseProblem::db_value))
    .bind(decided_at)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("decide resignation request"))?;
    audit::record(
        tx,
        &Actor::System,
        &RequestMeta::default(),
        AuditEvent {
            action: RESIGNATION_DECIDED,
            entity_type: ENTITY_TYPE,
            entity_id: Some(id),
            before: Some(json!({ "status": current.status })),
            after: Some(json!({
                "status": status, "employee_id": current.employee_id, "exit_case_id": exit_case,
                "case_problem": problem, "accepted_on": accepted_on,
            })),
        },
    )
    .await?;
    Ok(Some(status))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, m, d).unwrap()
    }

    fn input(
        last: NaiveDate,
        reason: ResignationReason,
        note: Option<&str>,
    ) -> ResignationRequestInput {
        ResignationRequestInput {
            last_working_day: CivilDate::from_naive(last),
            reason_code: reason,
            reason_note: note.map(str::to_owned),
        }
    }

    fn codes(input: &ResignationRequestInput) -> Vec<(String, String)> {
        check_input(input, day(12, 11))
            .err()
            .map(|e| e.details.into_iter().map(|d| (d.field, d.code)).collect())
            .unwrap_or_default()
    }

    fn one(field: &str, code: &str) -> Vec<(String, String)> {
        vec![(field.to_owned(), code.to_owned())]
    }

    #[test]
    fn the_last_day_is_today_or_later_and_the_note_goes_with_other() {
        let fine = input(day(12, 11), ResignationReason::Personal, Some("  "));
        assert_eq!(check_input(&fine, day(12, 11)).unwrap(), None);
        let noted = input(day(12, 31), ResignationReason::Other, Some(" سبب خاص "));
        assert_eq!(
            check_input(&noted, day(12, 11)).unwrap().as_deref(),
            Some("سبب خاص")
        );
        let past = input(day(12, 10), ResignationReason::Personal, None);
        assert_eq!(codes(&past), one("last_working_day", "IN_THE_PAST"));
        let far = input(
            NaiveDate::from_ymd_opt(2027, 12, 13).unwrap(),
            ResignationReason::Personal,
            None,
        );
        assert_eq!(codes(&far), one("last_working_day", "TOO_FAR_AHEAD"));
        let silent = input(day(12, 31), ResignationReason::Other, None);
        assert_eq!(codes(&silent), one("reason_note", "REQUIRED"));
        let long = "ن".repeat(MAX_REASON_NOTE + 1);
        let wordy = input(day(12, 31), ResignationReason::Study, Some(long.as_str()));
        assert_eq!(codes(&wordy), one("reason_note", "TOO_LONG"));
    }

    /// Art. 75: 30 days from the employee under an indefinite contract, none under a fixed term; the
    /// day the request is sent is not a day of notice.
    #[test]
    fn the_notice_follows_the_contract() {
        let short = notice_of(day(12, 11), day(12, 31), false);
        assert_eq!((short.required, short.given, short.shortfall), (30, 20, 10));
        let exact = notice_of(day(12, 1), day(12, 31), false);
        assert_eq!((exact.required, exact.given, exact.shortfall), (30, 30, 0));
        let fixed = notice_of(day(12, 11), day(12, 31), true);
        assert_eq!((fixed.required, fixed.given, fixed.shortfall), (0, 20, 0));
        let same_day = notice_of(day(12, 11), day(12, 11), false);
        assert_eq!((same_day.given, same_day.shortfall), (0, 30));
        let one_short = notice_of(day(12, 2), day(12, 31), false);
        assert_eq!((one_short.given, one_short.shortfall), (29, 1));
    }

    #[test]
    fn codes_round_trip_and_fit_the_database_check() {
        for reason in ResignationReason::ALL {
            assert_eq!(ResignationReason::from_db(reason.db_value()), Some(reason));
            assert_eq!(
                serde_json::to_value(reason).unwrap(),
                json!(reason.db_value())
            );
            let code = reason.db_value();
            assert!(code.len() <= 40 && code.starts_with(|c: char| c.is_ascii_uppercase()));
            assert!(
                code.chars()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
            );
        }
        for status in ResignationStatus::ALL {
            assert_eq!(ResignationStatus::from_db(status.db_value()), Some(status));
            assert_eq!(
                serde_json::to_value(status).unwrap(),
                json!(status.db_value())
            );
        }
        assert_eq!(
            serde_json::to_value(ResignationCaseProblem::OpenCase).unwrap(),
            json!(ResignationCaseProblem::OpenCase.db_value())
        );
    }

    #[test]
    fn the_type_names_no_approver_and_is_not_the_money_module() {
        let builtin = resignation_type();
        assert!(builtin.default_steps.is_empty());
        assert_eq!(builtin.code, RESIGNATION_TYPE_CODE);
        assert_ne!(builtin.module, crate::MODULE);
        let kind = approvals::kinds::kind(builtin.code).unwrap();
        assert_eq!(kind.module, builtin.module);
        assert!(!kind.money);
        assert_eq!(
            kind.decision.job,
            crate::resignation_decision::DECISION_JOB.as_str()
        );
    }
}
