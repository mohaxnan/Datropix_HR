//! Business trips (T-0270 slice 1, migration 0173): an employee, or HR for him, asks for a trip to one city. Asking writes the trip
//! and its approvals request (type [`APPROVAL_TYPE_CODE`]) in one transaction; who decides is the approval chain of the company, and
//! the decision comes back through [`crate::decision`].
//!
//! - **What it pays** is the amount of his trip policy for the days of the trip ([`crate::trip_policies`], [`crate::trip_amount`]), or what
//!   HR typed in its place ([`set_amount`]). It is worked out at each reading until the approval, which keeps the amount the approver saw
//!   ([`crate::agreed`]); the job that applies the approval writes it into the trip. A trip without a policy is approved too; HR types its
//!   amount before or after. Whoever changed an amount does not give the last approval ([`AmountGuard`]).
//! - **Paid outside payroll**, when HR says so: no run pays it.
//! - **How it is paid**: [`crate::trip_pay`]. The next calculation of an open run takes it.
//! - **Its days** need no attendance from the approval on ([`attendance::trips`]).
//! - **Cancelled** ([`withdraw`]): an approved trip comes off an open run, and its days need attendance again. A run that was sent,
//!   approved or locked keeps what it carries, so the trip is refused then. One that waits is cancelled in its approval request.
//! - Purpose, note and reason are free text under RLS: never logged, in a notice, in the audit log or in the request.
//!
//! Lock order: the open runs, then the trip, then the people and sheets of its days; a calculation has its run, then the trips.

use std::collections::{HashMap, HashSet};

use access::{Caller, DefaultRole, Grants, Permission, Subject, Target};
use approvals::chain::{OnTimeout, StepActor, StepSpec};
use approvals::config::BuiltinType;
use approvals::requests::SubmitInput;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Duration, NaiveDate, Utc};
use db::TenantTx;
use jobs::{DomainEvent, EventType};
use kernel::{
    AppError, CivilDate, EmployeeRef, ErrorCode, Money, PageInfo, PageRequest, Timestamp,
};
use people::directory::EmployeeFacts;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use crate::company_names::lock_open_runs;
use crate::entry_ways::EntryPaymentWay;
use crate::open_payments::needle;
use crate::payments::month_of;
use crate::trip_amount::{
    TripAllowances, TripDays, TripProblem, TripTerms, TripWorking, terms_of, working,
};
use crate::trip_pay::{BUSINESS_TRIP, refuse_in_settlement, settled};
use crate::trip_policies::{
    TripCity, TripDestination, TripPolicyRef, TripPolicySummary, TripStayBasis, of_employees,
};
use crate::trip_switch;
use crate::{
    MODULE, Payroll, RUN_READ, TRIP_MANAGE, TRIP_READ, TRIP_REQUEST, TRIP_REQUEST_ON_BEHALF,
    conflict, ensure_setup, field_error, invalid, query_failed,
};

/// The approvals request type of business trips.
pub const APPROVAL_TYPE_CODE: &str = "business_trip";
pub const SUBMITTED: Action = Action::new("payroll.trip.submit");
/// HR typed an amount, marked the trip as paid outside payroll, or took that back.
pub const AMOUNT_SET: Action = Action::new("payroll.trip.amount");
pub const DECIDED: Action = Action::new("payroll.trip.decide");
pub const WITHDRAWN: Action = Action::new("payroll.trip.withdraw");

/// 409 `status`: a run that was sent, approved or locked carries the amount.
pub const IN_PAYROLL: &str = "IN_PAYROLL";

const ENTITY_TYPE: &str = "payroll_trip";
/// Most days of one trip (migration 0173 CHECK), and how far from today it can start.
const MAX_DAYS: i64 = 366;
/// Highest amount that is typed, in halalas (migration 0180 CHECK).
const MAX_AMOUNT: i64 = 1_000_000_000;
const RECORD_STATE_CHANGED: EventType = EventType::from_static("record.state_changed");

/// The built-in type with its default chain: HR. Who decides is the company's own setting.
pub fn approval_type() -> BuiltinType {
    BuiltinType {
        code: APPROVAL_TYPE_CODE,
        module: MODULE,
        name_ar: "رحلة عمل",
        name_en: "Business trip",
        default_steps: vec![StepSpec {
            actor: StepActor::Role,
            membership_id: None,
            role_code: Some(DefaultRole::HrAdmin.code().to_owned()),
            manager_level: None,
            sla_days: 3,
            on_timeout: OnTimeout::Escalate,
            if_no_actor: None,
            reassign_to_membership_id: None,
        }],
    }
}

// --- shapes --------------------------------------------------------------------------------------------------------------

/// PENDING = in approval; CANCELLED = cancelled before it was decided; WITHDRAWN = approved, then cancelled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "openapi", schema(as = PayrollTripStatus))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TripStatus {
    Pending,
    Approved,
    Rejected,
    Cancelled,
    Withdrawn,
}

impl TripStatus {
    pub const ALL: [TripStatus; 5] = [
        TripStatus::Pending,
        TripStatus::Approved,
        TripStatus::Rejected,
        TripStatus::Cancelled,
        TripStatus::Withdrawn,
    ];

    pub const fn db_value(self) -> &'static str {
        match self {
            TripStatus::Pending => "PENDING",
            TripStatus::Approved => "APPROVED",
            TripStatus::Rejected => "REJECTED",
            TripStatus::Cancelled => "CANCELLED",
            TripStatus::Withdrawn => "WITHDRAWN",
        }
    }

    pub(crate) fn from_db(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|one| one.db_value() == value)
    }
}

/// The run that carries the amount of a business trip or a ticket request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "openapi", schema(as = PayrollTripPayment))]
pub struct TripPayment {
    pub run_id: Uuid,
    /// `YYYY-MM`.
    pub month: String,
    /// As the pay item said when the run was calculated.
    pub way: EntryPaymentWay,
}

/// Who cancelled an approved business trip or ticket request, when and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "openapi", schema(as = PayrollTripWithdrawal))]
pub struct TripWithdrawal {
    pub at: Timestamp,
    /// Null: a user without an employee file.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub by: Option<EmployeeRef>,
    pub by_membership_id: Uuid,
    pub reason: String,
}

/// What HR said about the amount of a trip, when and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "openapi", schema(as = PayrollTripAmountChange))]
pub struct TripAmountChange {
    /// Typed in place of the policy's amount; null: the amount was left as it is.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub amount: Option<Money>,
    /// He got the amount outside payroll, so no run pays it and no settlement names it.
    pub paid_outside_run: bool,
    pub note: String,
    pub at: Timestamp,
    /// Null: a user without an employee file.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub by: Option<EmployeeRef>,
    pub by_membership_id: Uuid,
}

/// A business trip of one employee to one city (T-0270).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "openapi", schema(as = PayrollTrip))]
pub struct Trip {
    pub id: Uuid,
    pub employee: EmployeeRef,
    pub city: TripCity,
    pub first_day: CivilDate,
    pub last_day: CivilDate,
    /// From the first day to the last, both counted. How many are paid: `working`.
    pub calendar_days: i32,
    pub purpose: String,
    pub allowances: TripAllowances,
    pub status: TripStatus,
    /// Why there is no amount: the policy gives none and nobody typed one. It stops no approval; nothing is paid until somebody types it.
    /// Null: there is an amount, or the trip was never approved.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub problem: Option<TripProblem>,
    /// false: `terms`, `working`, `amount`, `amount_change` and `payment` are null because the caller is neither the employee nor a step of its approval chain nor holds
    /// `payroll.run.read` on him. A list shows a step nothing more than his rights.
    pub amounts_shown: bool,
    /// Null also when no trip policy has him or it does not have the city, and for a trip that was never approved.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub terms: Option<TripTerms>,
    /// How the policy's amount is worked out from `terms`; `working.total` is the proposal. Null with `terms`.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub working: Option<TripWorking>,
    /// What it pays: the amount HR typed, otherwise `working.total`. While it waits: as of now; the decision sends it as `seen_amount`.
    /// From the approval on it stays. Null while `problem` says why.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub amount: Option<Money>,
    /// Null: nobody changed anything.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub amount_change: Option<TripAmountChange>,
    /// The caller has the right to use `setPayrollTripAmount` on this trip as it is now.
    pub may_change_amount: bool,
    /// Null while no run carries it: an approved trip with an amount above 0 that was not paid outside payroll enters the next
    /// calculation of an open run of its first month or a later one, unless a settlement pays it (`in_settlement`).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub payment: Option<TripPayment>,
    /// A settlement of his that is not cancelled pays it, by an addition for this trip or by the item typed by hand, so no payroll run takes this trip while `payment` is null:
    /// it is paid there. Said only to who holds `payroll.run.read` on him and is not he himself: a settlement can be prepared before he
    /// knows. Otherwise false.
    pub in_settlement: bool,
    /// APPROVED and the caller has the right to cancel it today. The run that carries its amount can still refuse it.
    pub may_withdraw: bool,
    /// The approvals request (decide / cancel / history at `/v1/approvals/requests/{id}`).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub approval_request_id: Option<Uuid>,
    /// Null: a user without an employee file.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub requested_by: Option<EmployeeRef>,
    pub requested_by_membership_id: Uuid,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub decided_at: Option<Timestamp>,
    /// WITHDRAWN only.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub withdrawal: Option<TripWithdrawal>,
    pub created_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "openapi", schema(as = PayrollTripPage))]
pub struct TripPage {
    pub items: Vec<Trip>,
    /// How many match, on all pages.
    pub total: i64,
    pub page: PageInfo,
    /// The caller may ask for a trip of his own.
    pub may_request: bool,
    /// The caller may ask for a trip of somebody else; of whom, the server checks.
    pub may_request_for_others: bool,
}

/// A city a trip can go to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "openapi", schema(as = PayrollTripChoice))]
pub struct TripChoice {
    pub city: TripCity,
    /// His policy has it. false: the trip can be asked for, and HR types what it pays.
    pub in_policy: bool,
    /// What the policy pays there for a day; null for a caller who may not see it, and for a city his policy does not have.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub destination: Option<TripDestination>,
}

/// What a new trip of one employee can be.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "openapi", schema(as = PayrollTripForm))]
pub struct TripForm {
    pub employee: EmployeeRef,
    /// Business trips are switched off in the pay items, for the company or his pay group of this month: no trip can be asked for
    /// (409 TRIPS_STOPPED).
    pub stopped: bool,
    /// Null: no trip policy has him. He can ask for a trip, and HR types what it pays.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub policy: Option<TripPolicyRef>,
    /// Of the policy.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub stay_basis: Option<TripStayBasis>,
    /// The cities of his policy, in the order of the policy, then the other trip cities of the company by name.
    pub destinations: Vec<TripChoice>,
}

/// A new business trip.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "openapi", schema(as = PayrollTripInput))]
#[serde(deny_unknown_fields)]
pub struct TripInput {
    /// Omit for yourself (your user must be linked to an employee).
    #[serde(default)]
    pub employee_id: Option<Uuid>,
    /// A trip city of the company.
    pub city_id: Uuid,
    pub first_day: CivilDate,
    /// May be the first day.
    pub last_day: CivilDate,
    /// 3–300 characters.
    pub purpose: String,
    pub allowances: TripAllowances,
}

/// Cancel an approved business trip or ticket request.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "openapi", schema(as = PayrollTripWithdrawInput))]
#[serde(deny_unknown_fields)]
pub struct TripWithdrawInput {
    /// 3–300 characters; the employee can read it.
    pub reason: String,
}

/// What HR says about the amount of a trip; it replaces what was said before.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "openapi", schema(as = PayrollTripAmountInput))]
#[serde(deny_unknown_fields)]
pub struct TripAmountInput {
    /// What the trip pays, 0 to 10,000,000 SAR. Null or omitted: what the policy gives. Send the amount of `amount_change` again when only
    /// `paid_outside_run` changes: another one after the approval is ALREADY_APPROVED.
    #[serde(default)]
    pub amount: Option<Money>,
    /// He got it outside payroll: no run pays it.
    pub paid_outside_run: bool,
    /// 3–300 characters; who may see the amount reads it. Required with an amount or `paid_outside_run`, otherwise ignored.
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct TripFilter {
    /// Only approved trips without an amount that were not paid outside payroll: somebody has to type it.
    pub needs_amount: bool,
    pub employee_id: Option<Uuid>,
    pub status: Option<TripStatus>,
    /// Part of the name or the employee number.
    pub q: Option<String>,
}

// --- the stored trip -----------------------------------------------------------------------------------------------------

/// A trip with its city and its run.
macro_rules! select_trips {
    () => {
        "SELECT t.id, t.employee_id, t.city_id, c.name AS city_name, t.first_day, t.last_day, t.purpose, t.accommodation, \
             t.transport, t.food, t.status, t.approval_request_id, t.requested_by_membership_id, t.decided_at, t.terms, t.amount, \
             t.amount_problem, t.pay_run_id, t.pay_way, r.period_start AS pay_month, t.withdrawn_at, t.withdrawn_by_membership_id, \
             t.withdraw_reason, t.created_at, t.typed_amount, t.paid_outside_run, t.amount_note, t.amount_set_at, \
             t.amount_set_by_membership_id, t.agreed \
             FROM payroll_trips t \
             JOIN payroll_trip_cities c ON c.tenant_id = t.tenant_id AND c.id = t.city_id \
             LEFT JOIN payroll_runs r ON r.tenant_id = t.tenant_id AND r.id = t.pay_run_id "
    };
}

/// Which trips a list shows: $2 one employee, $3 a status, $4 the employees a search found, $5 only those that need an amount.
macro_rules! listed {
    () => {
        "WHERE t.tenant_id = $1 AND ($2::uuid IS NULL OR t.employee_id = $2) AND ($3::text IS NULL OR t.status = $3) \
         AND ($4::uuid[] IS NULL OR t.employee_id = ANY($4)) \
         AND (NOT $5 OR (t.status = 'APPROVED' AND t.amount IS NULL AND NOT t.paid_outside_run)) "
    };
}

#[derive(Debug, Clone)]
struct Stored {
    id: Uuid,
    employee_id: Uuid,
    city: TripCity,
    days: TripDays,
    purpose: String,
    allowances: TripAllowances,
    status: TripStatus,
    approval_request_id: Option<Uuid>,
    requested_by: Uuid,
    decided_at: Option<DateTime<Utc>>,
    terms: Option<TripTerms>,
    amount: Option<i64>,
    problem: Option<TripProblem>,
    payment: Option<TripPayment>,
    withdrawn: Option<(DateTime<Utc>, Uuid, String)>,
    created_at: DateTime<Utc>,
    change: Option<Change>,
    /// What the last approval saw.
    agreed: Option<Figure>,
}

/// [`TripAmountChange`] as it is stored.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Change {
    typed: Option<i64>,
    outside: bool,
    note: String,
    at: DateTime<Utc>,
    by: Uuid,
}

/// What a trip pays, or why there is no amount.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Figure {
    /// Of the policy; `None`: it has nothing to say.
    terms: Option<TripTerms>,
    /// Halalas.
    amount: Option<i64>,
    problem: Option<TripProblem>,
}

fn stored(row: &sqlx::postgres::PgRow) -> Result<Stored, sqlx::Error> {
    let unknown = |what: &'static str| sqlx::Error::Decode(what.into());
    let status: String = row.try_get("status")?;
    let terms: Option<Value> = row.try_get("terms")?;
    let problem: Option<String> = row.try_get("amount_problem")?;
    let run: Option<Uuid> = row.try_get("pay_run_id")?;
    let month: Option<NaiveDate> = row.try_get("pay_month")?;
    let way: Option<String> = row.try_get("pay_way")?;
    let withdrawn: (Option<DateTime<Utc>>, Option<Uuid>, Option<String>) = (
        row.try_get("withdrawn_at")?,
        row.try_get("withdrawn_by_membership_id")?,
        row.try_get("withdraw_reason")?,
    );
    Ok(Stored {
        id: row.try_get("id")?,
        employee_id: row.try_get("employee_id")?,
        city: TripCity {
            id: row.try_get("city_id")?,
            name: row.try_get("city_name")?,
        },
        days: TripDays {
            first: CivilDate::from_naive(row.try_get("first_day")?),
            last: CivilDate::from_naive(row.try_get("last_day")?),
        },
        purpose: row.try_get("purpose")?,
        allowances: TripAllowances {
            accommodation: row.try_get("accommodation")?,
            transport: row.try_get("transport")?,
            food: row.try_get("food")?,
        },
        status: TripStatus::from_db(&status).ok_or_else(|| unknown("unknown trip status"))?,
        approval_request_id: row.try_get("approval_request_id")?,
        requested_by: row.try_get("requested_by_membership_id")?,
        decided_at: row.try_get("decided_at")?,
        terms: terms
            .map(serde_json::from_value)
            .transpose()
            .map_err(|_| unknown("unreadable trip terms"))?,
        amount: row.try_get("amount")?,
        problem: problem
            .map(|code| {
                TripProblem::from_code(&code).ok_or_else(|| unknown("unknown trip problem"))
            })
            .transpose()?,
        payment: match (run, month, way) {
            (Some(run_id), Some(month), Some(way)) => Some(TripPayment {
                run_id,
                month: month_of(month),
                way: EntryPaymentWay::from_db(&way)
                    .ok_or_else(|| unknown("unknown payment way"))?,
            }),
            _ => None,
        },
        withdrawn: match withdrawn {
            (Some(at), Some(by), Some(reason)) => Some((at, by, reason)),
            _ => None,
        },
        created_at: row.try_get("created_at")?,
        change: match (
            row.try_get::<Option<String>, _>("amount_note")?,
            row.try_get::<Option<DateTime<Utc>>, _>("amount_set_at")?,
            row.try_get::<Option<Uuid>, _>("amount_set_by_membership_id")?,
        ) {
            (Some(note), Some(at), Some(by)) => Some(Change {
                typed: row.try_get("typed_amount")?,
                outside: row.try_get("paid_outside_run")?,
                note,
                at,
                by,
            }),
            _ => None,
        },
        agreed: row
            .try_get::<Option<Value>, _>("agreed")?
            .map(serde_json::from_value)
            .transpose()
            .map_err(|_| unknown("unreadable agreed trip amount"))?,
    })
}

async fn load(tx: &mut TenantTx, id: Uuid) -> Result<Option<Stored>, AppError> {
    sqlx::query(concat!(
        select_trips!(),
        "WHERE t.tenant_id = $1 AND t.id = $2"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read a business trip"))?
    .as_ref()
    .map(stored)
    .transpose()
    .map_err(query_failed("decode a business trip"))
}

/// The trip, locked until the transaction ends.
async fn hold(tx: &mut TenantTx, id: Uuid) -> Result<Option<Stored>, AppError> {
    sqlx::query("SELECT id FROM payroll_trips WHERE tenant_id = $1 AND id = $2 FOR UPDATE")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("lock a business trip"))?;
    load(tx, id).await
}

impl Stored {
    /// What it would pay if it were approved now, by `policy`, the one he has today.
    fn figure(&self, policy: Option<&TripPolicySummary>) -> Result<Figure, AppError> {
        let typed = self.change.as_ref().and_then(|change| change.typed);
        let (terms, problem) = match terms_of(policy, self.city.id) {
            Ok(terms) => (Some(terms), None),
            Err(problem) => (None, Some(problem)),
        };
        let amount = match (typed, &terms) {
            (Some(typed), _) => Some(typed),
            (None, Some(terms)) => Some(self.working(terms)?.total.halalas()),
            (None, None) => None,
        };
        Ok(Figure {
            terms,
            amount,
            problem: problem.filter(|_| amount.is_none()),
        })
    }

    fn working(&self, terms: &TripTerms) -> Result<TripWorking, AppError> {
        working(terms, self.allowances, self.days)
    }

    fn outside(&self) -> bool {
        self.change.as_ref().is_some_and(|change| change.outside)
    }

    fn fact_days(&self) -> attendance::sheet::FactDays {
        attendance::sheet::FactDays {
            employee_id: self.employee_id,
            from: self.days.first.as_naive(),
            to: self.days.last.as_naive(),
        }
    }
}

impl Stored {
    /// Approved with an amount, not paid outside payroll, and no run carries it.
    fn waits_for_a_run(&self) -> bool {
        self.status == TripStatus::Approved
            && self.payment.is_none()
            && !self.outside()
            && self.amount.is_some_and(|amount| amount > 0)
    }
}

// --- who sees and may do what ---------------------------------------------------------------------------------------------

/// Needs `permission` on the employee. 404 for an unknown one.
pub(crate) async fn require_on_employee(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    permission: Permission,
    employee_id: Uuid,
) -> Result<EmployeeFacts, AppError> {
    caller.grants(tx, permission).await?;
    let facts = people::directory::employee_facts(tx, employee_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    let subject = people::directory::subject_of_employee(tx, employee_id)
        .await?
        .ok_or_else(AppError::internal)?;
    caller
        .require_for(tx, permission, &Target::Subject(subject))
        .await?;
    Ok(facts)
}

/// The rights on one kind of request that payroll pays: business trips, flight tickets ([`crate::tickets`]).
#[derive(Debug, Clone, Copy)]
pub(crate) struct RequestRights {
    pub request: Permission,
    pub on_behalf: Permission,
    pub manage: Permission,
}

const RIGHTS: RequestRights = RequestRights {
    request: TRIP_REQUEST,
    on_behalf: TRIP_REQUEST_ON_BEHALF,
    manage: TRIP_MANAGE,
};

/// Who the request is for: himself with `rights.request`, another employee with `rights.on_behalf` on him.
pub(crate) async fn resolve_employee(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    rights: RequestRights,
    employee_id: Option<Uuid>,
) -> Result<EmployeeFacts, AppError> {
    let own = people::directory::employee_of_membership(tx, caller.principal.membership_id).await?;
    match employee_id {
        Some(id) if Some(id) != own => require_on_employee(tx, caller, rights.on_behalf, id).await,
        _ => {
            caller.grants(tx, rights.request).await?;
            let own = own.ok_or_else(|| invalid("employee_id", "NOT_LINKED"))?;
            people::directory::employee_facts(tx, own)
                .await?
                .ok_or_else(AppError::internal)
        }
    }
}

/// What the caller holds, once for all requests of an answer.
pub(crate) struct Viewer {
    pub own: Option<Uuid>,
    payroll: Grants,
    pub requests: bool,
    manage: Grants,
}

impl Viewer {
    pub(crate) async fn of(
        tx: &mut TenantTx,
        caller: &Caller<'_>,
        rights: RequestRights,
    ) -> Result<Self, AppError> {
        let me = &caller.principal;
        // Not `Caller::grants`: holding a right nowhere is an answer here, not a 403.
        Ok(Viewer {
            own: people::directory::employee_of_membership(tx, me.membership_id).await?,
            payroll: caller.access.grants(tx, me, RUN_READ).await?,
            requests: !caller
                .access
                .grants(tx, me, rights.request)
                .await?
                .is_empty(),
            manage: caller.access.grants(tx, me, rights.manage).await?,
        })
    }

    fn covers(grants: &Grants, caller: &Caller<'_>, subject: Option<&Subject>) -> bool {
        grants.has_all()
            || subject.is_some_and(|subject| {
                grants.covers(&caller.principal, &Target::Subject(subject.clone()))
            })
    }

    pub(crate) fn manages(&self, caller: &Caller<'_>, of: Option<&Subject>) -> bool {
        Self::covers(&self.manage, caller, of)
    }

    pub(crate) fn sees_amounts(
        &self,
        caller: &Caller<'_>,
        employee: Uuid,
        of: Option<&Subject>,
    ) -> bool {
        self.own == Some(employee) || Self::covers(&self.payroll, caller, of)
    }

    /// May he know that a settlement pays it? Never the employee himself: a draft says that he leaves.
    pub(crate) fn reads_settlement(
        &self,
        caller: &Caller<'_>,
        employee: Uuid,
        of: Option<&Subject>,
    ) -> bool {
        self.own != Some(employee) && Self::covers(&self.payroll, caller, of)
    }

    fn may_withdraw(
        &self,
        caller: &Caller<'_>,
        trip: &Stored,
        of: Option<&Subject>,
        today: NaiveDate,
    ) -> bool {
        trip.status == TripStatus::Approved
            && if self.own == Some(trip.employee_id) {
                self.requests && trip.days.first.as_naive() > today
            } else {
                self.manages(caller, of)
            }
    }
}

/// The trips as the caller may see them, in the order given. `decides`: he is a step of their approval chain.
async fn shown(
    module: &Payroll,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    trips: Vec<Stored>,
    decides: bool,
) -> Result<Vec<Trip>, AppError> {
    if trips.is_empty() {
        return Ok(Vec::new());
    }
    let people: Vec<Uuid> = trips.iter().map(|trip| trip.employee_id).collect();
    let waiting: Vec<Uuid> = trips
        .iter()
        .filter(|trip| trip.status == TripStatus::Pending)
        .map(|trip| trip.employee_id)
        .collect();
    let members = trips.iter().flat_map(|trip| {
        [
            Some(trip.requested_by),
            trip.withdrawn.as_ref().map(|(_, by, _)| *by),
            trip.change.as_ref().map(|change| change.by),
        ]
    });
    let named: HashSet<Uuid> = people.iter().copied().chain(members.flatten()).collect();
    let named: Vec<Uuid> = named.into_iter().collect();
    let refs = people::insights::refs_by_employee_or_membership(tx, &named).await?;
    let subjects = people::directory::subjects_of(tx, &people).await?;
    let policies = of_employees(tx, &waiting).await?;
    let viewer = Viewer::of(tx, caller, RIGHTS).await?;
    let today = module.today();
    let free: Vec<(Uuid, Uuid, NaiveDate)> = trips
        .iter()
        .filter(|trip| trip.waits_for_a_run())
        .map(|trip| (trip.id, trip.employee_id, trip.days.first.as_naive()))
        .collect();
    let settled = settled(tx, module.leavers.as_deref(), BUSINESS_TRIP, &free).await?;
    trips
        .into_iter()
        .map(|trip| {
            let subject = subjects.get(&trip.employee_id);
            let amounts_shown = decides || viewer.sees_amounts(caller, trip.employee_id, subject);
            let may_withdraw = viewer.may_withdraw(caller, &trip, subject, today);
            let in_settlement = settled.contains(&trip.id)
                && viewer.reads_settlement(caller, trip.employee_id, subject);
            let (problem, terms, amount) = match (trip.status, &trip.agreed) {
                // Approved a moment ago; the job has not applied it yet.
                (TripStatus::Pending, Some(agreed)) => {
                    (agreed.problem, agreed.terms.clone(), agreed.amount)
                }
                (TripStatus::Pending, None) => {
                    let figure = trip.figure(policies.get(&trip.employee_id))?;
                    (figure.problem, figure.terms, figure.amount)
                }
                _ => (trip.problem, trip.terms.clone(), trip.amount),
            };
            let working = terms
                .as_ref()
                .map(|terms| trip.working(terms))
                .transpose()?;
            let may_change_amount = viewer.sees_amounts(caller, trip.employee_id, subject)
                && viewer.own != Some(trip.employee_id)
                && viewer.manages(caller, subject)
                && match trip.status {
                    TripStatus::Pending => trip.agreed.is_none(),
                    status => status == TripStatus::Approved,
                };
            Ok(Trip {
                id: trip.id,
                employee: refs
                    .get(&trip.employee_id)
                    .cloned()
                    .ok_or_else(AppError::internal)?,
                city: trip.city,
                first_day: trip.days.first,
                last_day: trip.days.last,
                calendar_days: i32::try_from(trip.days.calendar())
                    .map_err(|_| AppError::internal())?,
                purpose: trip.purpose,
                allowances: trip.allowances,
                status: trip.status,
                problem,
                amounts_shown,
                terms: terms.filter(|_| amounts_shown),
                working: working.filter(|_| amounts_shown),
                amount: amount.filter(|_| amounts_shown).map(Money::from_halalas),
                amount_change: trip.change.filter(|_| amounts_shown).map(|change| {
                    TripAmountChange {
                        amount: change.typed.map(Money::from_halalas),
                        paid_outside_run: change.outside,
                        note: change.note,
                        at: Timestamp::from_datetime(change.at),
                        by: refs.get(&change.by).cloned(),
                        by_membership_id: change.by,
                    }
                }),
                may_change_amount,
                payment: trip.payment.filter(|_| amounts_shown),
                in_settlement,
                may_withdraw,
                approval_request_id: trip.approval_request_id,
                requested_by: refs.get(&trip.requested_by).cloned(),
                requested_by_membership_id: trip.requested_by,
                decided_at: trip.decided_at.map(Timestamp::from_datetime),
                withdrawal: trip.withdrawn.map(|(at, by, reason)| TripWithdrawal {
                    at: Timestamp::from_datetime(at),
                    by: refs.get(&by).cloned(),
                    by_membership_id: by,
                    reason,
                }),
                created_at: Timestamp::from_datetime(trip.created_at),
            })
        })
        .collect()
}

async fn show_one(
    module: &Payroll,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    id: Uuid,
) -> Result<Trip, AppError> {
    let trip = load(tx, id).await?.ok_or_else(AppError::internal)?;
    let mut shown = shown(module, tx, caller, vec![trip], false).await?;
    shown.pop().ok_or_else(AppError::internal)
}

/// The trip cities of the company, by name.
async fn all_cities(tx: &mut TenantTx) -> Result<Vec<TripCity>, AppError> {
    let rows: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT id, name FROM payroll_trip_cities WHERE tenant_id = $1 ORDER BY name_key, id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the trip cities"))?;
    Ok(rows
        .into_iter()
        .map(|(id, name)| TripCity { id, name })
        .collect())
}

// --- services ------------------------------------------------------------------------------------------------------------

/// What a new trip can be, by the trip policy he has today. The rights of [`submit`]. 400 `employee_id` NOT_LINKED.
pub async fn form(
    module: &Payroll,
    caller: &Caller<'_>,
    employee_id: Option<Uuid>,
) -> Result<TripForm, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let employee = resolve_employee(&mut tx, caller, RIGHTS, employee_id).await?;
    let today = module.today();
    let stopped = trip_switch::is_off(&mut tx, BUSINESS_TRIP, &employee, today, today).await?;
    let policy = of_employees(&mut tx, &[employee.id])
        .await?
        .remove(&employee.id);
    let subject = people::directory::subject_of_employee(&mut tx, employee.id).await?;
    let viewer = Viewer::of(&mut tx, caller, RIGHTS).await?;
    let sees = viewer.sees_amounts(caller, employee.id, subject.as_ref());
    let employee = people::insights::employee_refs(&mut tx, &[employee.id])
        .await?
        .pop()
        .ok_or_else(AppError::internal)?;
    let cities = all_cities(&mut tx).await?;
    tx.commit().await?;
    let of_policy = policy
        .as_ref()
        .map(|policy| policy.destinations.clone())
        .unwrap_or_default();
    let others: Vec<TripChoice> = cities
        .into_iter()
        .filter(|city| of_policy.iter().all(|place| place.city_id != city.id))
        .map(|city| TripChoice {
            city,
            in_policy: false,
            destination: None,
        })
        .collect();
    Ok(TripForm {
        employee,
        stopped,
        stay_basis: policy.as_ref().map(|policy| policy.stay_basis),
        policy: policy.as_ref().map(|policy| TripPolicyRef {
            id: policy.id,
            name: policy.name.clone(),
        }),
        destinations: of_policy
            .into_iter()
            .map(|place| TripChoice {
                city: TripCity {
                    id: place.city_id,
                    name: place.city_name.clone(),
                },
                in_policy: true,
                destination: sees.then_some(place),
            })
            .chain(others)
            .collect(),
    })
}

/// What is wrong with the request itself.
fn format_errors(input: &TripInput, today: NaiveDate) -> Vec<kernel::FieldError> {
    let mut problems = Vec::new();
    let (first, last) = (input.first_day.as_naive(), input.last_day.as_naive());
    if (first - today).num_days().abs() > MAX_DAYS {
        problems.push(field_error("first_day", "OUT_OF_RANGE"));
    }
    if last < first {
        problems.push(field_error("last_day", "BEFORE_FIRST_DAY"));
    } else if last - first >= Duration::days(MAX_DAYS) {
        problems.push(field_error("last_day", "TOO_LONG"));
    }
    if !(3..=300).contains(&input.purpose.trim().chars().count()) {
        problems.push(field_error("purpose", "INVALID_LENGTH"));
    }
    problems
}

/// Asks for a trip: for oneself with `payroll.trip.request`, for another employee with `payroll.trip.request_on_behalf` on him. The
/// approvals permissions apply as well. 400 `employee_id` NOT_LINKED, `first_day` OUT_OF_RANGE, `last_day` BEFORE_FIRST_DAY / TOO_LONG,
/// `purpose` INVALID_LENGTH, `city_id` NOT_FOUND; 409 `employee_id` TRIPS_STOPPED (the item is off for him), `first_day` TRIP_OVERLAPS /
/// NOT_EMPLOYED. Without a policy, or its city, the trip has no amount until HR types it. Audited.
pub async fn submit(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &TripInput,
) -> Result<Trip, AppError> {
    let problems = format_errors(input, module.today());
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }
    let (first, last) = (input.first_day.as_naive(), input.last_day.as_naive());
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let employee = resolve_employee(&mut tx, caller, RIGHTS, input.employee_id).await?;
    trip_switch::hold_on(&mut tx).await?;
    if trip_switch::is_off(&mut tx, BUSINESS_TRIP, &employee, first, module.today()).await? {
        return Err(trip_switch::stopped(BUSINESS_TRIP));
    }
    ensure_setup(&mut tx).await?;
    // Two requests about one employee are checked one after the other.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('payroll.trip:' || $1::text, 0))")
        .bind(employee.id)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("lock the business trips of an employee"))?;
    if first < employee.hire_date || employee.end_date.is_some_and(|end| last > end) {
        return Err(conflict(
            "The employee is not employed on every day of this trip.",
            "first_day",
            "NOT_EMPLOYED",
        ));
    }
    let days = TripDays {
        first: input.first_day,
        last: input.last_day,
    };
    let city = all_cities(&mut tx)
        .await?
        .into_iter()
        .find(|city| city.id == input.city_id)
        .ok_or_else(|| invalid("city_id", "NOT_FOUND"))?;
    let overlaps: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM payroll_trips WHERE tenant_id = $1 AND employee_id = $2 \
         AND status IN ('PENDING', 'APPROVED') AND first_day <= $4 AND last_day >= $3)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee.id)
    .bind(first)
    .bind(last)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("find a business trip on the same days"))?;
    if overlaps {
        return Err(conflict(
            "Another trip of this employee that waits or is approved has one of these days.",
            "first_day",
            "TRIP_OVERLAPS",
        ));
    }
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO payroll_trips (tenant_id, employee_id, city_id, first_day, last_day, purpose, accommodation, transport, food, \
         requested_by_membership_id) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee.id)
    .bind(input.city_id)
    .bind(first)
    .bind(last)
    .bind(input.purpose.trim())
    .bind(input.allowances.accommodation)
    .bind(input.allowances.transport)
    .bind(input.allowances.food)
    .bind(caller.principal.membership_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("insert a business trip"))?;
    let mut facts = json!({
        "city": city.name, "first_day": input.first_day.to_string(),
        "last_day": input.last_day.to_string(), "days": days.calendar(),
    });
    if let Some(codes) = input.allowances.codes() {
        facts["allowances"] = json!(codes);
    }
    let approval = approvals::requests::submit_in(
        &module.attendance.approvals,
        &mut tx,
        caller,
        meta,
        &SubmitInput {
            request_type_code: APPROVAL_TYPE_CODE.to_owned(),
            subject_ref: Some(employee.id),
            entity_ref: Some(id),
            facts: Some(facts),
        },
    )
    .await?;
    sqlx::query(
        "UPDATE payroll_trips SET approval_request_id = $3 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(approval.id)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("link the approval request of a business trip"))?;
    let after = json!({
        "employee_id": employee.id, "city_id": input.city_id, "first_day": input.first_day, "last_day": input.last_day,
        "allowances": input.allowances, "approval_request_id": approval.id,
    });
    let actor = Actor::from_principal(&caller.principal);
    record(&mut tx, &actor, meta, SUBMITTED, id, (None, after)).await?;
    let created = show_one(module, &mut tx, caller, id).await?;
    tx.commit().await?;
    Ok(created)
}

/// Needs `payroll.trip.read` covering the employee, or the caller is a step of the trip's approval chain: he sees what it pays
/// without any right on runs, since nobody approves an amount he cannot see (q1128-5). 404 for an unknown id.
pub async fn get(module: &Payroll, caller: &Caller<'_>, id: Uuid) -> Result<Trip, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let Some(trip) = load(&mut tx, id).await? else {
        // Who may read no trip at all does not learn which ids exist.
        caller.grants(&mut tx, TRIP_READ).await?;
        return Err(AppError::not_found());
    };
    let decides = match trip.approval_request_id {
        Some(request) => {
            let engine = &module.attendance.approvals;
            approvals::requests::is_in_path(engine, &mut tx, &caller.principal, request).await?
        }
        None => false,
    };
    if !decides {
        require_on_employee(&mut tx, caller, TRIP_READ, trip.employee_id).await?;
    }
    let mut shown = shown(module, &mut tx, caller, vec![trip], decides).await?;
    tx.commit().await?;
    shown.pop().ok_or_else(AppError::internal)
}

/// Needs `payroll.trip.read`: on the employee when filtered; company-wide for the whole company; otherwise the caller's own. Latest
/// first day first.
pub async fn list(
    module: &Payroll,
    caller: &Caller<'_>,
    filter: &TripFilter,
    page: &PageRequest,
) -> Result<TripPage, AppError> {
    let after = page.cursor.as_deref().map(decode_cursor).transpose()?;
    let text = needle(filter.q.as_deref())?;
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let grants = caller.grants(&mut tx, TRIP_READ).await?;
    let others = caller
        .access
        .grants(&mut tx, &caller.principal, TRIP_REQUEST_ON_BEHALF)
        .await?;
    let viewer = Viewer::of(&mut tx, caller, RIGHTS).await?;
    let mut answer = TripPage {
        items: Vec::new(),
        total: 0,
        page: PageInfo::last(),
        may_request: viewer.requests && viewer.own.is_some(),
        may_request_for_others: !others.is_empty(),
    };
    let employee = match filter.employee_id {
        Some(id) => {
            require_on_employee(&mut tx, caller, TRIP_READ, id).await?;
            Some(id)
        }
        None if grants.has_all() => None,
        None if viewer.own.is_none() => {
            tx.commit().await?;
            return Ok(answer);
        }
        None => viewer.own,
    };
    let found = match &text {
        Some(text) => {
            Some(people::insights::ids_matching_name(&mut tx, text, i64::from(i32::MAX)).await?)
        }
        None => None,
    };
    let status = filter.status.map(TripStatus::db_value);
    let tenant = *tx.tenant().tenant_id.as_uuid();
    answer.total = sqlx::query_scalar(concat!("SELECT count(*) FROM payroll_trips t ", listed!()))
        .bind(tenant)
        .bind(employee)
        .bind(status)
        .bind(&found)
        .bind(filter.needs_amount)
        .fetch_one(&mut *tx)
        .await
        .map_err(query_failed("count business trips"))?;
    let (after_day, after_id) = after.unzip();
    let rows = sqlx::query(concat!(
        select_trips!(),
        listed!(),
        "AND ($6::date IS NULL OR (t.first_day, t.id) < ($6, $7)) ORDER BY t.first_day DESC, t.id DESC LIMIT $8"
    ))
    .bind(tenant)
    .bind(employee)
    .bind(status)
    .bind(&found)
    .bind(filter.needs_amount)
    .bind(after_day)
    .bind(after_id)
    .bind(i64::from(page.limit) + 1)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list business trips"))?;
    let mut trips = rows
        .iter()
        .map(stored)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode a business trip"))?;
    let limit = usize::try_from(page.limit).unwrap_or(usize::MAX);
    let more = trips.len() > limit;
    trips.truncate(limit);
    if let Some(last) = trips.last().filter(|_| more) {
        answer.page = PageInfo::more(format!("{}_{}", last.days.first, last.id.simple()))
            .map_err(|_| AppError::internal())?;
    }
    answer.items = shown(module, &mut tx, caller, trips, false).await?;
    tx.commit().await?;
    Ok(answer)
}

fn decode_cursor(cursor: &str) -> Result<(NaiveDate, Uuid), AppError> {
    let bad = || invalid("cursor", "INVALID_VALUE");
    let (day, id) = cursor.split_once('_').ok_or_else(bad)?;
    let day: CivilDate = day.parse().map_err(|_| bad())?;
    Ok((day.as_naive(), Uuid::try_parse(id).map_err(|_| bad())?))
}

/// Cancels an APPROVED trip. His own, before its first day: `payroll.trip.request`; anybody else's, at any time: `payroll.trip.manage`
/// on him. Its amount comes off an open run, which then asks for a new calculation. Sent again: the same answer, nothing happens
/// twice. 400 `reason` INVALID_LENGTH; 403 `trip_id` OWN_RECORD from the first day on; 409 `status` NOT_APPROVED, [`IN_PAYROLL`],
/// BANK_FILE_EXPORTED, IN_SETTLEMENT (to himself 403 OWN_RECORD). Audited; he is told when it was not he.
pub async fn withdraw(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &TripWithdrawInput,
) -> Result<Trip, AppError> {
    let reason = input.reason.trim();
    if !(3..=300).contains(&reason.chars().count()) {
        return Err(invalid("reason", "INVALID_LENGTH"));
    }
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, TRIP_READ).await?;
    let trip = load(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    let employee = require_on_employee(&mut tx, caller, TRIP_READ, trip.employee_id).await?;
    let own = employee.membership_id == Some(caller.principal.membership_id);
    if own {
        caller.grants(&mut tx, TRIP_REQUEST).await?;
    } else {
        require_on_employee(&mut tx, caller, TRIP_MANAGE, trip.employee_id).await?;
    }
    // The runs before the trip, as a calculation takes them. Only who may cancel it waits for them or holds them.
    lock_open_runs(&mut tx).await?;
    let trip = hold(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    if trip.status == TripStatus::Withdrawn {
        let answer = show_one(module, &mut tx, caller, id).await?;
        tx.commit().await?;
        return Ok(answer);
    }
    if trip.status != TripStatus::Approved {
        return Err(conflict(
            "Only an approved trip is cancelled here. Cancel one that waits in its approval request.",
            "status",
            "NOT_APPROVED",
        ));
    }
    if own && trip.days.first.as_naive() <= module.today() {
        return Err(AppError {
            code: ErrorCode::Forbidden,
            message: "The trip has begun. Ask HR to cancel it.".to_owned(),
            details: vec![field_error("trip_id", "OWN_RECORD")],
        });
    }
    let settlements = module.leavers.as_deref();
    refuse_in_settlement(&mut tx, settlements, (BUSINESS_TRIP, id), (own, "trip_id")).await?;
    let run = trip.payment.as_ref().map(|payment| payment.run_id);
    if let Some(run) = run {
        crate::trip_pay::may_let_go(&mut tx, run).await?;
    }
    sqlx::query(
        "UPDATE payroll_trips SET status = 'WITHDRAWN', pay_run_id = NULL, pay_way = NULL, withdrawn_at = now(), \
         withdrawn_by_membership_id = $3, withdraw_reason = $4 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(caller.principal.membership_id)
    .bind(reason)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("cancel a business trip"))?;
    if trip.amount.is_some_and(|amount| amount > 0) && !trip.outside() {
        let on = crate::trip_pay::Stale::Withdrawn(run);
        crate::trip_pay::ask_for_calculation(&mut tx, trip.employee_id, trip.days.first, on)
            .await?;
    }
    let days = trip.fact_days();
    attendance::trips::remove(module.attendance.ports(), &mut tx, id, days).await?;
    attendance_moved(&mut tx, &trip).await?;
    if let Some(approval) = trip.approval_request_id {
        // Nobody has to finish what a task rule opened for it.
        let payload = json!({
            "record_type": "REQUEST", "record_id": approval, "state": "CANCELLED", "cancelled": true,
        });
        jobs::publish(&mut tx, DomainEvent::new(RECORD_STATE_CHANGED, payload))
            .await
            .map_err(|_| AppError::internal())?;
        if let Some(member) = employee.membership_id.filter(|_| !own) {
            let notice = alerts::Notice::new(
                alerts::NotificationKind::BusinessTripWithdrawn,
                alerts::EntityType::ApprovalRequest,
                approval,
            )
            .about(Some(employee.id))
            .with(alerts::NotificationParams {
                due_date: Some(trip.days.first),
                ..alerts::NotificationParams::default()
            });
            alerts::notify(&mut tx, &notice, &[member]).await?;
        }
    }
    let before = json!({ "status": trip.status, "payroll_run_id": run });
    let after = json!({
        "status": TripStatus::Withdrawn, "employee_id": trip.employee_id, "first_day": trip.days.first,
        "last_day": trip.days.last,
    });
    let actor = Actor::from_principal(&caller.principal);
    record(&mut tx, &actor, meta, WITHDRAWN, id, (Some(before), after)).await?;
    let answer = show_one(module, &mut tx, caller, id).await?;
    tx.commit().await?;
    Ok(answer)
}

/// Says what a trip pays: an amount in place of the policy's, and whether he got it outside payroll. Needs `payroll.trip.manage` and
/// `payroll.run.read` on him.
///
/// - While it waits: any time before the last approval. Whoever did it does not give the last approval, the account owner excepted.
/// - Approved without an amount: the amount once, by somebody who neither asked for the trip nor decided it, the account owner excepted:
///   no approver sees it any more, only who approves the run.
/// - Approved: that it was paid outside payroll, or not after all. It comes off an open run, which then asks for a new calculation.
///
/// 400 `amount` OUT_OF_RANGE, `note` INVALID_LENGTH; 403 `trip_id` OWN_RECORD; 409 `status` NOT_OPEN (refused, cancelled) / BEING_APPROVED
/// (the last approval was given a moment ago: read it again), `amount` ALREADY_APPROVED, `member` PARTY_TO_THE_TRIP, `status`
/// [`IN_PAYROLL`] / BANK_FILE_EXPORTED / IN_SETTLEMENT (a settlement took the approved trip). The same again changes nothing. Audited with the amounts, without the note.
pub async fn set_amount(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &TripAmountInput,
) -> Result<Trip, AppError> {
    let (typed, note) = checked_amount(input)?;
    let me = caller.principal.membership_id;
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, TRIP_MANAGE).await?;
    let trip = load(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    let employee = require_on_employee(&mut tx, caller, TRIP_MANAGE, trip.employee_id).await?;
    require_on_employee(&mut tx, caller, RUN_READ, trip.employee_id).await?;
    if employee.membership_id == Some(me) {
        return Err(AppError {
            code: ErrorCode::Forbidden,
            message: "Nobody sets the amount of his own trip.".to_owned(),
            details: vec![field_error("trip_id", "OWN_RECORD")],
        });
    }
    // The runs before the trip, as a calculation takes them.
    lock_open_runs(&mut tx).await?;
    let trip = hold(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    let before = (
        trip.change.as_ref().and_then(|change| change.typed),
        trip.outside(),
    );
    let after = (typed, input.paid_outside_run);
    let same_note = note.as_deref() == trip.change.as_ref().map(|change| change.note.as_str());
    if before == after && same_note {
        let answer = show_one(module, &mut tx, caller, id).await?;
        tx.commit().await?;
        return Ok(answer);
    }
    let types_it = before.0 != after.0;
    if trip.status == TripStatus::Approved {
        // A settlement pays the amount it took, and it is paid once.
        let settlements = module.leavers.as_deref();
        let answer = (false, "trip_id");
        refuse_in_settlement(&mut tx, settlements, (BUSINESS_TRIP, id), answer).await?;
    }
    match trip.status {
        TripStatus::Pending => {
            // The approval of a moment ago: its job has not run yet.
            let waits = match trip.approval_request_id {
                Some(request) => matches!(
                    approvals::requests::status_of(&mut tx, request).await?,
                    Some(
                        approvals::requests::RequestStatus::InApproval
                            | approvals::requests::RequestStatus::Returned
                    )
                ),
                None => true,
            };
            if trip.agreed.is_some() || !waits {
                return Err(conflict(
                    "This trip was decided a moment ago. Read it again.",
                    "status",
                    "BEING_APPROVED",
                ));
            }
        }
        TripStatus::Approved if types_it => may_type_late(&mut tx, &trip, typed, me).await?,
        TripStatus::Approved => {}
        _ => {
            return Err(conflict(
                "This trip was refused or cancelled, so it pays nothing.",
                "status",
                "NOT_OPEN",
            ));
        }
    }
    let run = trip.payment.as_ref().map(|payment| payment.run_id);
    let comes_off = run.filter(|_| input.paid_outside_run);
    if let Some(run) = comes_off {
        crate::trip_pay::may_let_go(&mut tx, run).await?;
    }
    let approved = trip.status == TripStatus::Approved;
    sqlx::query(
        "UPDATE payroll_trips SET typed_amount = $3, paid_outside_run = $4, amount_note = $5, \
           amount_set_at = CASE WHEN $5::text IS NOT NULL THEN now() END, \
           amount_set_by_membership_id = CASE WHEN $5::text IS NOT NULL THEN $6::uuid END, \
           amount = CASE WHEN $7 THEN $3 ELSE amount END, amount_problem = CASE WHEN $7 THEN NULL ELSE amount_problem END, \
           pay_run_id = CASE WHEN $4 THEN NULL ELSE pay_run_id END, pay_way = CASE WHEN $4 THEN NULL ELSE pay_way END \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(typed)
    .bind(input.paid_outside_run)
    .bind(&note)
    .bind(me)
    .bind(approved && types_it)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("store the amount of a business trip"))?;
    let pays = typed.or(trip.amount).is_some_and(|amount| amount > 0);
    if approved && pays && before != after {
        let why = if input.paid_outside_run {
            crate::trip_pay::Stale::Withdrawn(run)
        } else {
            crate::trip_pay::Stale::Approved
        };
        crate::trip_pay::ask_for_calculation(&mut tx, trip.employee_id, trip.days.first, why)
            .await?;
    }
    let said = |(amount, outside): (Option<i64>, bool)| json!({ "typed_amount": amount, "paid_outside_run": outside });
    let actor = Actor::from_principal(&caller.principal);
    let values = (Some(said(before)), said(after));
    record(&mut tx, &actor, meta, AMOUNT_SET, id, values).await?;
    let answer = show_one(module, &mut tx, caller, id).await?;
    tx.commit().await?;
    Ok(answer)
}

/// The amount in halalas and the note; no note when nothing is changed by hand.
fn checked_amount(input: &TripAmountInput) -> Result<(Option<i64>, Option<String>), AppError> {
    let typed = input.amount.map(Money::halalas);
    if typed.is_some_and(|amount| !(0..=MAX_AMOUNT).contains(&amount)) {
        return Err(invalid("amount", "OUT_OF_RANGE"));
    }
    if typed.is_none() && !input.paid_outside_run {
        return Ok((None, None));
    }
    let note = input.note.as_deref().unwrap_or_default().trim();
    if !(3..=300).contains(&note.chars().count()) {
        return Err(invalid("note", "INVALID_LENGTH"));
    }
    Ok((typed, Some(note.to_owned())))
}

/// May `me` type the amount of a trip that was approved without one?
async fn may_type_late(
    tx: &mut TenantTx,
    trip: &Stored,
    typed: Option<i64>,
    me: Uuid,
) -> Result<(), AppError> {
    if trip.amount.is_some() || typed.is_none() {
        return Err(conflict(
            "The amount of this trip was approved and stays. Cancel the trip and ask for it again, or mark it as paid outside payroll.",
            "amount",
            "ALREADY_APPROVED",
        ));
    }
    let party = match trip.approval_request_id {
        Some(request) => approvals::requests::is_party(tx, request, me)
            .await?
            .unwrap_or_default(),
        None => trip.requested_by == me,
    };
    if party && !crate::stand_in::is_account_owner(tx, me).await? {
        return Err(conflict(
            "This trip was approved without an amount. Somebody who neither asked for it nor decided it types the amount, or the account owner.",
            "member",
            "PARTY_TO_THE_TRIP",
        ));
    }
    Ok(())
}

// --- the approval --------------------------------------------------------------------------------------------------------

/// 409 `member`: he changed what this trip pays, so somebody else gives the last approval.
pub const CHANGED_THE_AMOUNT: &str = "CHANGED_THE_AMOUNT";

/// The decide guard of trips: whoever changed the amount by hand, or took that back, does not give the LAST approval, the account owner
/// excepted. A trip without an amount is approved.
#[derive(Debug, Clone, Copy, Default)]
pub struct AmountGuard;

async fn refuse_changer(tx: &mut TenantTx, id: Uuid, member: Uuid) -> Result<(), AppError> {
    let changed = audit::actors::of(tx, ENTITY_TYPE, &[id], &[AMOUNT_SET]).await?;
    if !changed.contains(&member) || crate::stand_in::is_account_owner(tx, member).await? {
        return Ok(());
    }
    Err(conflict(
        "Whoever changed the amount of a trip does not give its last approval. Another approver of this step decides it, or it is handed to \
         another person.",
        "member",
        CHANGED_THE_AMOUNT,
    ))
}

/// The approval of `decider` approved the trip: he saw `seen`, and that is what it pays ([`crate::agreed`]).
pub(crate) async fn agree(
    tx: &mut TenantTx,
    id: Uuid,
    decider: Uuid,
    seen: Option<i64>,
) -> Result<(), AppError> {
    let Some(trip) = hold(tx, id)
        .await?
        .filter(|trip| trip.status == TripStatus::Pending)
    else {
        return Ok(());
    };
    // Asked again here: an approval of an earlier step is the last one when the steps after it are passed.
    refuse_changer(tx, id, decider).await?;
    let policies = of_employees(tx, &[trip.employee_id]).await?;
    let figure = trip.figure(policies.get(&trip.employee_id))?;
    crate::agreed::as_seen(figure.amount, seen)?;
    sqlx::query("UPDATE payroll_trips SET agreed = $3 WHERE tenant_id = $1 AND id = $2")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .bind(serde_json::to_value(&figure).map_err(|_| AppError::internal())?)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("write what was approved of a business trip"))?;
    Ok(())
}

impl approvals::DecideGuard for AmountGuard {
    fn check<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        attempt: approvals::DecideAttempt<'a>,
    ) -> approvals::GuardFuture<'a> {
        Box::pin(async move {
            let (APPROVAL_TYPE_CODE, approvals::requests::Decision::Approve, true) = (
                attempt.request_type_code,
                attempt.decision,
                attempt.last_step,
            ) else {
                return Ok(());
            };
            match (attempt.entity_ref, attempt.decider) {
                (Some(id), Some(member)) => refuse_changer(tx, id, member).await,
                _ => Ok(()),
            }
        })
    }

    fn judges_people(&self) -> bool {
        true
    }
}

/// [`approvals::TakenBack`]: the trips among these requests that were cancelled after their approval.
#[derive(Debug, Clone, Copy, Default)]
pub struct TakenBackTrips;

impl approvals::TakenBack for TakenBackTrips {
    fn request_type_code(&self) -> &'static str {
        APPROVAL_TYPE_CODE
    }

    fn taken_back<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        request_ids: &'a [Uuid],
    ) -> approvals::org::OrgFuture<'a, HashMap<Uuid, DateTime<Utc>>> {
        Box::pin(async move {
            let rows: Vec<(Uuid, DateTime<Utc>)> = sqlx::query_as(
                "SELECT approval_request_id, withdrawn_at FROM payroll_trips \
                 WHERE tenant_id = $1 AND approval_request_id = ANY($2) AND withdrawn_at IS NOT NULL",
            )
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(request_ids)
            .fetch_all(&mut **tx)
            .await
            .map_err(query_failed("read business trips that were cancelled"))?;
            Ok(rows.into_iter().collect())
        })
    }
}

/// Applies the decision of `approval` (job [`crate::decision`]). On an approval the policy's words and the amount the approver saw are
/// written down,
/// its days leave attendance, and a calculated run that could carry it asks for a new calculation. False: no waiting trip of this
/// approval, so an event that comes twice does nothing.
pub(crate) async fn decide(
    calendar: &dyn attendance::AbsenceCalendar,
    tx: &mut TenantTx,
    (id, approval): (Uuid, Uuid),
    status: TripStatus,
) -> Result<bool, AppError> {
    let waits = |trip: &Stored| {
        trip.status == TripStatus::Pending && trip.approval_request_id == Some(approval)
    };
    if !load(tx, id).await?.as_ref().is_some_and(waits) {
        return Ok(false);
    }
    lock_open_runs(tx).await?;
    let Some(trip) = hold(tx, id).await?.filter(waits) else {
        return Ok(false);
    };
    let approved = status == TripStatus::Approved;
    let (terms, amount, problem) = if approved {
        let figure = match &trip.agreed {
            Some(agreed) => agreed.clone(),
            None => {
                let policies = of_employees(tx, &[trip.employee_id]).await?;
                trip.figure(policies.get(&trip.employee_id))?
            }
        };
        (figure.terms, figure.amount, figure.problem)
    } else {
        (None, None, None)
    };
    sqlx::query(
        "UPDATE payroll_trips SET status = $3, decided_at = now(), terms = $4, amount = $5, amount_problem = $6 \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(status.db_value())
    .bind(
        terms
            .map(serde_json::to_value)
            .transpose()
            .map_err(|_| AppError::internal())?,
    )
    .bind(amount)
    .bind(problem.map(TripProblem::code))
    .execute(&mut **tx)
    .await
    .map_err(query_failed("decide a business trip"))?;
    if approved {
        if amount.is_some_and(|amount| amount > 0) && !trip.outside() {
            let on = crate::trip_pay::Stale::Approved;
            crate::trip_pay::ask_for_calculation(tx, trip.employee_id, trip.days.first, on).await?;
        }
        let ports: attendance::SheetPorts<'_> = (calendar, &crate::time_locks::LockedMonths);
        attendance::trips::add(ports, tx, id, trip.fact_days()).await?;
        attendance_moved(tx, &trip).await?;
    }
    let before = json!({ "status": TripStatus::Pending });
    let after = json!({ "status": status, "problem": problem });
    let meta = RequestMeta::default();
    record(
        tx,
        &Actor::System,
        &meta,
        DECIDED,
        id,
        (Some(before), after),
    )
    .await?;
    Ok(true)
}

/// The calculated runs that read attendance on these days have another day now, also when the trip pays nothing. The caller holds the
/// open runs.
async fn attendance_moved(tx: &mut TenantTx, trip: &Stored) -> Result<(), AppError> {
    let (first, last) = (trip.days.first.as_naive(), trip.days.last.as_naive());
    crate::time_locks::mark_recalculation(tx, trip.employee_id, first, Some(last)).await
}

async fn record(
    tx: &mut TenantTx,
    actor: &Actor,
    meta: &RequestMeta,
    action: Action,
    id: Uuid,
    (before, after): (Option<Value>, Value),
) -> Result<(), AppError> {
    let event = AuditEvent {
        action,
        entity_type: ENTITY_TYPE,
        entity_id: Some(id),
        before,
        after: Some(after),
    };
    audit::record(tx, actor, meta, event).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(month: u32, day: u32) -> CivilDate {
        CivilDate::from_ymd(2027, month, day).unwrap()
    }

    fn input(first: CivilDate, last: CivilDate, purpose: &str) -> TripInput {
        TripInput {
            employee_id: None,
            city_id: Uuid::nil(),
            first_day: first,
            last_day: last,
            purpose: purpose.to_owned(),
            allowances: TripAllowances {
                accommodation: true,
                transport: false,
                food: false,
            },
        }
    }

    #[test]
    fn every_problem_of_a_request_is_named() {
        let today = day(1, 10).as_naive();
        let codes = |input: &TripInput| {
            format_errors(input, today)
                .into_iter()
                .map(|one| (one.field, one.code))
                .collect::<Vec<_>>()
        };
        let named = |pairs: &[(&str, &str)]| {
            pairs
                .iter()
                .map(|(field, code)| ((*field).to_owned(), (*code).to_owned()))
                .collect::<Vec<_>>()
        };
        assert_eq!(codes(&input(day(1, 10), day(1, 10), "abc")), named(&[]));
        assert_eq!(
            codes(&input(day(1, 10), day(1, 9), " ab ")),
            named(&[
                ("last_day", "BEFORE_FIRST_DAY"),
                ("purpose", "INVALID_LENGTH")
            ])
        );
        let year = CivilDate::from_ymd(2028, 1, 10).unwrap();
        let after = CivilDate::from_ymd(2028, 1, 11).unwrap();
        assert_eq!(codes(&input(day(1, 10), year, "abc")), named(&[]));
        assert_eq!(
            codes(&input(day(1, 10), after, "abc")),
            named(&[("last_day", "TOO_LONG")])
        );
        let far = CivilDate::from_ymd(2028, 1, 12).unwrap();
        assert_eq!(
            codes(&input(far, far, "abc")),
            named(&[("first_day", "OUT_OF_RANGE")])
        );
    }

    #[test]
    fn the_codes_match_their_wire_text_and_the_default_chain_is_valid() {
        for status in TripStatus::ALL {
            assert_eq!(
                serde_json::to_value(status).unwrap(),
                json!(status.db_value())
            );
            assert_eq!(TripStatus::from_db(status.db_value()), Some(status));
        }
        for problem in TripProblem::ALL {
            assert_eq!(
                serde_json::to_value(problem).unwrap(),
                json!(problem.code())
            );
        }
        for allowance in crate::trip_amount::TripAllowance::ALL {
            assert_eq!(
                serde_json::to_value(allowance).unwrap(),
                json!(allowance.code())
            );
        }
        let kind = approval_type();
        assert!(
            approvals::money::check_steps(kind.code, Some(kind.module), &kind.default_steps)
                .is_ok()
        );
    }
}
