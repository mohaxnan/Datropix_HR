//! Business trips (T-0270 slice 1, migration 0173): an employee, or HR for him, asks for a trip to one city. Asking writes the trip
//! and its approvals request (type [`APPROVAL_TYPE_CODE`]) in one transaction; who decides is the approval chain of the company, and
//! the decision comes back through [`crate::decision`].
//!
//! - **What it pays** comes from his trip policy ([`crate::trip_policies`], [`crate::trip_amount`]) and is written into the trip once,
//!   when the approval is applied. The last approval is refused while there is no amount ([`AmountGuard`]): no policy, no such city in
//!   it, or a rule that is not settled. Earlier steps, a refusal and a return are never stopped. Should the policy change between the
//!   approval and the job that applies it, the trip is approved without an amount and says why; nothing is paid for it.
//! - **How it is paid**: [`crate::trip_pay`]. The next calculation of an open run takes it.
//! - **Its days** need no attendance from the approval on ([`attendance::trips`]).
//! - **Cancelled** ([`withdraw`]): an approved trip comes off an open run, and its days need attendance again. A run that was sent,
//!   approved or locked keeps what it carries, so the trip is refused then. One that waits is cancelled in its approval request.
//! - Purpose and reason are free text under RLS: never logged, in a notice, in the audit log or in the request.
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
    Offer, TripAllowance, TripAllowances, TripDays, TripProblem, TripTerms, offer, open_allowances,
};
use crate::trip_pay::BUSINESS_TRIP;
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
pub const DECIDED: Action = Action::new("payroll.trip.decide");
pub const WITHDRAWN: Action = Action::new("payroll.trip.withdraw");

/// 409 `status`: a run that was sent, approved or locked carries the amount.
pub const IN_PAYROLL: &str = "IN_PAYROLL";

const ENTITY_TYPE: &str = "payroll_trip";
/// Most days of one trip (migration 0173 CHECK), and how far from today it can start.
const MAX_DAYS: i64 = 366;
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
    /// From the first day to the last, both counted. For reading only: no amount is worked out from it here.
    pub calendar_days: i32,
    pub purpose: String,
    pub allowances: TripAllowances,
    pub status: TripStatus,
    /// PENDING: why it cannot be approved now. APPROVED or WITHDRAWN: his policy changed at the moment of the approval, so there is no
    /// amount and nothing is paid. Null: nothing stops it.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub problem: Option<TripProblem>,
    /// With `problem` TRIP_AMOUNT_RULE_OPEN of a waiting trip the allowances that stop the approval; otherwise empty.
    pub open_allowances: Vec<TripAllowance>,
    /// false: `terms`, `amount` and `payment` are null because the caller is neither the employee nor a step of its approval chain nor holds
    /// `payroll.run.read` on him. A list shows a step nothing more than his rights.
    pub amounts_shown: bool,
    /// Null also while the trip waits and `problem` is NO_TRIP_POLICY or CITY_NOT_IN_POLICY, and for a trip that was never approved.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub terms: Option<TripTerms>,
    /// While it waits: what it pays if it is approved now, null while `problem` says why not. Frozen at the approval.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub amount: Option<Money>,
    /// Null while no run carries it: an approved trip with an amount above 0 enters the next calculation of an open run of its first
    /// month or a later one, unless a settlement pays it (`in_settlement`).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub payment: Option<TripPayment>,
    /// A settlement of his that is not cancelled has the item of business trips, so no payroll run takes this trip while `payment` is null:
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
    /// What the policy pays there; null for a caller who may not see it.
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
    /// Null: no trip policy has him, so no trip can be asked for (409 NO_TRIP_POLICY).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub policy: Option<TripPolicyRef>,
    /// Of the policy.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub stay_basis: Option<TripStayBasis>,
    /// The cities of his policy, in the order of the policy.
    pub destinations: Vec<TripChoice>,
    /// The allowances whose amount for several days is not settled yet: a trip that has one of them, where the policy pays more than 0
    /// for it, can be asked for but not approved (TRIP_AMOUNT_RULE_OPEN).
    pub open_allowances: Vec<TripAllowance>,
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
    /// A city of his trip policy.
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

#[derive(Debug, Clone, Default)]
pub struct TripFilter {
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
             t.withdraw_reason, t.created_at \
             FROM payroll_trips t \
             JOIN payroll_trip_cities c ON c.tenant_id = t.tenant_id AND c.id = t.city_id \
             LEFT JOIN payroll_runs r ON r.tenant_id = t.tenant_id AND r.id = t.pay_run_id "
    };
}

/// Which trips a list shows: $2 one employee, $3 a status, $4 the employees a search found.
macro_rules! listed {
    () => {
        "WHERE t.tenant_id = $1 AND ($2::uuid IS NULL OR t.employee_id = $2) AND ($3::text IS NULL OR t.status = $3) \
         AND ($4::uuid[] IS NULL OR t.employee_id = ANY($4)) "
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
    fn offer(&self, policy: Option<&TripPolicySummary>) -> Offer {
        offer(policy, self.city.id, self.allowances, self.days)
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
    /// Approved with an amount, and no run carries it.
    fn waits_for_a_run(&self) -> bool {
        self.status == TripStatus::Approved
            && self.payment.is_none()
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

/// Up to which day a settlement of each of `people` pays the item `code` by hand.
pub(crate) async fn settled_of(
    module: &Payroll,
    tx: &mut TenantTx,
    people: &[Uuid],
    code: &str,
) -> Result<HashMap<Uuid, NaiveDate>, AppError> {
    match &module.leavers {
        Some(leavers) if !people.is_empty() => leavers.settled_by_hand(tx, people, code).await,
        _ => Ok(HashMap::new()),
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
        ]
    });
    let named: HashSet<Uuid> = people.iter().copied().chain(members.flatten()).collect();
    let named: Vec<Uuid> = named.into_iter().collect();
    let refs = people::insights::refs_by_employee_or_membership(tx, &named).await?;
    let subjects = people::directory::subjects_of(tx, &people).await?;
    let policies = of_employees(tx, &waiting).await?;
    let viewer = Viewer::of(tx, caller, RIGHTS).await?;
    let today = module.today();
    let free: Vec<Uuid> = trips
        .iter()
        .filter(|trip| trip.waits_for_a_run())
        .map(|trip| trip.employee_id)
        .collect();
    let settled = settled_of(module, tx, &free, BUSINESS_TRIP).await?;
    trips
        .into_iter()
        .map(|trip| {
            let subject = subjects.get(&trip.employee_id);
            let amounts_shown = decides || viewer.sees_amounts(caller, trip.employee_id, subject);
            let may_withdraw = viewer.may_withdraw(caller, &trip, subject, today);
            let in_settlement = trip.waits_for_a_run()
                && viewer.reads_settlement(caller, trip.employee_id, subject)
                && settled
                    .get(&trip.employee_id)
                    .is_some_and(|to| trip.days.first.as_naive() <= *to);
            let (problem, open_allowances, terms, amount) = match trip.status {
                TripStatus::Pending => {
                    let offer = trip.offer(policies.get(&trip.employee_id));
                    let (amount, refusal) = match offer.amount {
                        Ok(amount) => (Some(amount), None),
                        Err(refusal) => (None, Some(refusal)),
                    };
                    (
                        refusal.as_ref().map(|refusal| refusal.problem),
                        refusal.map(|refusal| refusal.open).unwrap_or_default(),
                        offer.terms,
                        amount,
                    )
                }
                _ => (trip.problem, Vec::new(), trip.terms, trip.amount),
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
                open_allowances,
                amounts_shown,
                terms: terms.filter(|_| amounts_shown),
                amount: amount.filter(|_| amounts_shown).map(Money::from_halalas),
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
    tx.commit().await?;
    Ok(TripForm {
        employee,
        stopped,
        open_allowances: policy.as_ref().map(open_allowances).unwrap_or_default(),
        stay_basis: policy.as_ref().map(|policy| policy.stay_basis),
        policy: policy.as_ref().map(|policy| TripPolicyRef {
            id: policy.id,
            name: policy.name.clone(),
        }),
        destinations: policy
            .map(|policy| policy.destinations)
            .unwrap_or_default()
            .into_iter()
            .map(|place| TripChoice {
                city: TripCity {
                    id: place.city_id,
                    name: place.city_name.clone(),
                },
                destination: sees.then_some(place),
            })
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
/// `purpose` INVALID_LENGTH; 409 `employee_id` TRIPS_STOPPED (the item is off for him) / NO_TRIP_POLICY, `city_id` CITY_NOT_IN_POLICY, `first_day` TRIP_OVERLAPS / NOT_EMPLOYED.
/// An amount rule that is open refuses nothing here. Audited.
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
    let policy = of_employees(&mut tx, &[employee.id])
        .await?
        .remove(&employee.id);
    let days = TripDays {
        first: input.first_day,
        last: input.last_day,
    };
    let offer = offer(policy.as_ref(), input.city_id, input.allowances, days);
    let problem = offer.amount.err().map(|refusal| refusal.problem);
    let Some(terms) = offer.terms else {
        return Err(match problem {
            Some(TripProblem::CityNotInPolicy) => conflict(
                "The business trip policy of this employee does not have this city.",
                "city_id",
                TripProblem::CityNotInPolicy.code(),
            ),
            _ => conflict(
                "No business trip policy has this employee, so nobody knows what the trip pays. Put him into a policy first.",
                "employee_id",
                TripProblem::NoTripPolicy.code(),
            ),
        });
    };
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
        "city": terms.destination.city_name, "first_day": input.first_day.to_string(),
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
        .fetch_one(&mut *tx)
        .await
        .map_err(query_failed("count business trips"))?;
    let (after_day, after_id) = after.unzip();
    let rows = sqlx::query(concat!(
        select_trips!(),
        listed!(),
        "AND ($5::date IS NULL OR (t.first_day, t.id) < ($5, $6)) ORDER BY t.first_day DESC, t.id DESC LIMIT $7"
    ))
    .bind(tenant)
    .bind(employee)
    .bind(status)
    .bind(&found)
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
/// BANK_FILE_EXPORTED. Audited; he is told when it was not he.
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
    if trip.amount.is_some_and(|amount| amount > 0) {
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

// --- the approval --------------------------------------------------------------------------------------------------------

/// The decide guard of trips: the LAST approval is refused while the trip has no amount.
#[derive(Debug, Clone, Copy, Default)]
pub struct AmountGuard;

impl approvals::DecideGuard for AmountGuard {
    fn check<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        attempt: approvals::DecideAttempt<'a>,
    ) -> approvals::GuardFuture<'a> {
        Box::pin(async move {
            let (APPROVAL_TYPE_CODE, approvals::requests::Decision::Approve, true, Some(id)) = (
                attempt.request_type_code,
                attempt.decision,
                attempt.last_step,
                attempt.entity_ref,
            ) else {
                return Ok(());
            };
            let Some(trip) = load(tx, id).await? else {
                return Ok(());
            };
            let policies = of_employees(tx, &[trip.employee_id]).await?;
            trip.offer(policies.get(&trip.employee_id))
                .amount
                .map(|_| ())
                .map_err(|refusal| refusal.as_error())
        })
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

/// Applies the decision of `approval` (job [`crate::decision`]). On an approval the policy's words and the amount are written down,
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
        let policies = of_employees(tx, &[trip.employee_id]).await?;
        let offer = trip.offer(policies.get(&trip.employee_id));
        match offer.amount {
            Ok(amount) => (offer.terms, Some(amount), None),
            Err(refusal) => (None, None, Some(refusal.problem)),
        }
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
        if amount.is_some_and(|amount| amount > 0) {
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
        for allowance in TripAllowance::ALL {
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
