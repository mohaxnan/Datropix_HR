//! Flight tickets (T-0297, migration 0175): an employee, or HR for him, asks for the tickets of a calendar year: his own and
//! those of some of his family. Asking writes the request and its approvals request (type [`APPROVAL_TYPE_CODE`]) in one transaction;
//! who decides is the approval chain of the company, and the decision comes back through [`crate::decision`].
//!
//! - **What it pays**: the cost of one ticket for his nationality times the number of tickets ([`crate::ticket_policy`]), written into the
//!   request once, when the approval is applied. The last approval is refused while there is no amount ([`AmountGuard`]); earlier steps,
//!   a refusal and a return are never stopped. The approval keeps the amount the approver saw ([`crate::agreed`]),
//!   whatever changes before the job applies it.
//! - **Which family members**: their number only. It is at most what the policy allows and what his file has for travel tickets
//!   ([`DependantPurpose::TravelTicket`]).
//! - **Which year**: the calendar year of today, and one request of an employee for it. A policy "by the contract" is refused: no
//!   contract says how many tickets it gives and how often.
//! - **No waiting time** for a new employee: who approves sees the hire date, the months of service and whether a ticket of this year was
//!   paid ([`paid_months`]), without a right on the employee's file. A company that wants one puts it into its chain
//!   (`employee.service_months`).
//! - Our choices until we know better (T-0297), each in one place: the year ([`year_of`]), the full cost for every family member
//!   ([`TicketTerms::amount`]), the missing waiting time, and that the run pays the amount.
//! - **How it is paid**: [`crate::trip_pay`], as a business trip. The next calculation of an open run takes it.
//! - **Cancelled** ([`withdraw`]): an approved request comes off an open run. A run that was sent, approved or locked keeps what it
//!   carries, so it is refused then. One that waits is cancelled in its approval request.
//! - The reason of a cancelling is free text under RLS: never logged, in a notice or in the audit log.
//!
//! Lock order: the open runs, then the request; a calculation has its run, then the requests.

use std::collections::{HashMap, HashSet};

use access::{Caller, DefaultRole};
use approvals::chain::{OnTimeout, StepActor, StepSpec};
use approvals::config::BuiltinType;
use approvals::requests::SubmitInput;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Datelike, NaiveDate, Utc};
use db::TenantTx;
use jobs::{DomainEvent, EventType};
use kernel::{AppError, CivilDate, EmployeeRef, Money, PageInfo, PageRequest, Timestamp};
use people::dependants::DependantPurpose;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use crate::company_names::lock_open_runs;
use crate::entry_ways::EntryPaymentWay;
use crate::open_payments::needle;
use crate::payments::month_of;
use crate::ticket_policy::{self, TicketPayment, TicketRule};
use crate::trip_pay::{
    FLIGHT_TICKET, Stale, ask_for_calculation, may_let_go, refuse_in_settlement, settled,
    ticket_began,
};
use crate::trip_switch;
use crate::trips::{
    RequestRights, TripPayment, TripStatus, TripWithdrawInput, TripWithdrawal, Viewer,
    require_on_employee, resolve_employee,
};
use crate::{
    MODULE, Payroll, TICKET_MANAGE, TICKET_READ, TICKET_REQUEST, TICKET_REQUEST_ON_BEHALF,
    conflict, ensure_setup, field_error, invalid, query_failed,
};

/// The approvals request type of ticket requests.
pub const APPROVAL_TYPE_CODE: &str = "flight_ticket";
pub const SUBMITTED: Action = Action::new("payroll.ticket.submit");
pub const DECIDED: Action = Action::new("payroll.ticket.decide");
pub const WITHDRAWN: Action = Action::new("payroll.ticket.withdraw");

const ENTITY_TYPE: &str = "payroll_ticket_request";
const RECORD_STATE_CHANGED: EventType = EventType::from_static("record.state_changed");
const RIGHTS: RequestRights = RequestRights {
    request: TICKET_REQUEST,
    on_behalf: TICKET_REQUEST_ON_BEHALF,
    manage: TICKET_MANAGE,
};

/// The built-in type with its default chain: HR. Who decides is the company's own setting.
pub fn approval_type() -> BuiltinType {
    BuiltinType {
        code: APPROVAL_TYPE_CODE,
        module: MODULE,
        name_ar: "تذكرة طيران",
        name_en: "Flight ticket",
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

/// Why a ticket request cannot be approved now (409 on the last approval, field `ticket`, with this code).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "openapi", schema(as = PayrollTicketProblem))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TicketProblem {
    /// The company has not chosen when a ticket is paid.
    NoTicketPolicy,
    /// The policy says "by the contract", and no contract says yet how many tickets it gives and how often.
    TicketByContractOpen,
    /// More than the policy allows, or than his file has for travel tickets.
    TooManyFamilyMembers,
    /// No cost is written for his nationality. The only one that does not refuse the request itself.
    NoTicketCost,
}

impl TicketProblem {
    pub const ALL: [TicketProblem; 4] = [
        TicketProblem::NoTicketPolicy,
        TicketProblem::TicketByContractOpen,
        TicketProblem::TooManyFamilyMembers,
        TicketProblem::NoTicketCost,
    ];

    pub const fn code(self) -> &'static str {
        match self {
            TicketProblem::NoTicketPolicy => "NO_TICKET_POLICY",
            TicketProblem::TicketByContractOpen => "TICKET_BY_CONTRACT_OPEN",
            TicketProblem::TooManyFamilyMembers => "TOO_MANY_FAMILY_MEMBERS",
            TicketProblem::NoTicketCost => "NO_TICKET_COST",
        }
    }

    fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|one| one.code() == code)
    }

    /// What is wrong, and who can change it.
    const fn words(self) -> &'static str {
        match self {
            TicketProblem::NoTicketPolicy => {
                "The company has no ticket policy yet, so nobody knows what a ticket pays. Whoever manages the pay items saves one first."
            }
            TicketProblem::TicketByContractOpen => {
                "The ticket policy pays by the contract, and the contracts do not say yet how many tickets they give and how often. Until \
                 they do, tickets can only be asked for with a policy that pays every year."
            }
            TicketProblem::TooManyFamilyMembers => {
                "These are more family members than the ticket policy allows, or than the employee's file has for travel tickets."
            }
            TicketProblem::NoTicketCost => {
                "No ticket cost is written for the nationality of this employee, so the request has no amount. Whoever manages the pay \
                 items writes it in the ticket policy; the request can stay as it is meanwhile."
            }
        }
    }

    /// The refusal of a new request.
    fn refuses(self) -> AppError {
        let field = match self {
            TicketProblem::TooManyFamilyMembers => "family_members",
            _ => "employee_id",
        };
        conflict(self.words(), field, self.code())
    }
}

/// What the amount comes from: as it is today while the request waits, as it was from the approval on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "openapi", schema(as = PayrollTicketTerms))]
pub struct TicketTerms {
    /// The employee's, ISO 3166-1 alpha-3 code.
    pub nationality: String,
    /// Of one ticket for this nationality. A family member costs the same.
    pub cost: Money,
    /// His own and those of his family.
    pub tickets: i32,
    /// The `version` of the ticket policy.
    pub policy_version: i32,
}

impl TicketTerms {
    /// Every ticket at the full cost, a family member's too.
    fn amount(&self) -> i64 {
        self.cost.halalas() * i64::from(self.tickets)
    }
}

/// The flight tickets of one employee for one calendar year (T-0297).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "openapi", schema(as = PayrollTicket))]
pub struct Ticket {
    pub id: Uuid,
    pub employee: EmployeeRef,
    /// The calendar year.
    pub year: i32,
    /// Tickets besides his own.
    pub family_members: i32,
    /// `family_members` and his own.
    pub tickets: i32,
    pub hire_date: CivilDate,
    /// Full months from the hire date to the day of the request. No waiting time is checked: who approves decides.
    pub service_months: i32,
    /// `YYYY-MM`: the month of the locked run that paid a ticket of his for this year. Null: none did, or `amounts_shown` is false.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub paid_in_month: Option<String>,
    pub status: TripStatus,
    /// PENDING: why it cannot be approved now. APPROVED or WITHDRAWN: the policy changed at the moment of the approval, so there is no
    /// amount and nothing is paid. Null: nothing stops it.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub problem: Option<TicketProblem>,
    /// false: `paid_in_month`, `terms`, `amount` and `payment` are null because the caller is neither the employee nor a step of its approval chain nor holds
    /// `payroll.run.read` on him. A list shows a step nothing more than his rights.
    pub amounts_shown: bool,
    /// Null also while there is a `problem`, and for a request that was never approved.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub terms: Option<TicketTerms>,
    /// While it waits: what it pays if it is approved now, null while `problem` says why not. Frozen at the approval.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub amount: Option<Money>,
    /// Null while no run carries it: an approved request with an amount above 0 enters the next calculation of an open run that does not
    /// end before its year begins, unless a settlement pays it (`in_settlement`).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub payment: Option<TripPayment>,
    /// A settlement of his that is not cancelled pays it, by an addition for this request or by the item typed by hand, so no payroll run takes this request while `payment` is null:
    /// it is paid there. Said only to who holds `payroll.run.read` on him and is not he himself: a settlement can be prepared before he
    /// knows. Otherwise false.
    pub in_settlement: bool,
    /// APPROVED and the caller has the right to cancel it. The run that carries its amount can still refuse it.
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
#[cfg_attr(feature = "openapi", schema(as = PayrollTicketPage))]
pub struct TicketPage {
    pub items: Vec<Ticket>,
    /// How many match, on all pages.
    pub total: i64,
    pub page: PageInfo,
    /// The caller may ask for tickets of his own.
    pub may_request: bool,
    /// The caller may ask for tickets of somebody else; of whom, the server checks.
    pub may_request_for_others: bool,
}

/// What a new ticket request of one employee can be.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "openapi", schema(as = PayrollTicketForm))]
pub struct TicketForm {
    pub employee: EmployeeRef,
    /// The year to ask for: the calendar year of today.
    pub year: i32,
    /// Flight tickets are switched off in the pay items, for the company or his pay group of this month: none can be asked for
    /// (409 TICKETS_STOPPED).
    pub stopped: bool,
    /// A request of his for this year waits or is approved (409 ONE_A_YEAR).
    pub already_requested: bool,
    pub hire_date: CivilDate,
    /// Full months from the hire date to today. No waiting time is checked.
    pub service_months: i32,
    /// As in the request. It refuses nothing: who approves sees it.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub paid_in_month: Option<String>,
    /// NO_TICKET_POLICY and TICKET_BY_CONTRACT_OPEN refuse the request; with NO_TICKET_COST it can be sent, and waits until a cost is
    /// written. Null: nothing.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub problem: Option<TicketProblem>,
    /// Most `family_members` he can ask for: the family members his file has for travel tickets, up to the number of the policy; 0 when
    /// the policy has no family.
    pub max_family_members: i32,
    /// false: `cost` and `paid_in_month` are null because the caller may not see it.
    pub amounts_shown: bool,
    /// Of one ticket for his nationality; null also when none is written.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub cost: Option<Money>,
}

/// A new request for the flight tickets of a year.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "openapi", schema(as = PayrollTicketInput))]
#[serde(deny_unknown_fields)]
pub struct TicketInput {
    /// Omit for yourself (your user must be linked to an employee).
    #[serde(default)]
    pub employee_id: Option<Uuid>,
    /// The `year` of the form.
    pub year: i32,
    /// Tickets besides his own: 0 to `max_family_members`.
    pub family_members: i32,
}

#[derive(Debug, Clone, Default)]
pub struct TicketFilter {
    pub employee_id: Option<Uuid>,
    pub status: Option<TripStatus>,
    /// Part of the name or the employee number.
    pub q: Option<String>,
}

// --- the year and the service --------------------------------------------------------------------------------------------

/// The year of a ticket asked for on this day: the calendar year.
fn year_of(day: NaiveDate) -> i32 {
    day.year()
}

fn service_months(hire_date: NaiveDate, day: NaiveDate) -> Result<i32, AppError> {
    let months = approvals::audience::full_months(hire_date, day);
    i32::try_from(months).map_err(|_| AppError::internal())
}

/// For each year a flight ticket of these employees was paid for: the month of the locked run that paid it, the last one if several
/// did. A request is paid for its own year, also by a run of a later one; an item typed by hand names no year, so it counts for the
/// year of its run.
async fn paid_months(
    tx: &mut TenantTx,
    employees: &[Uuid],
) -> Result<HashMap<(Uuid, i32), String>, AppError> {
    let rows: Vec<(Uuid, i32, NaiveDate)> = sqlx::query_as(
        "SELECT paid.employee_id, coalesce(paid.year, date_part('year', r.period_start)::int) AS paid_year, max(r.period_start) FROM ( \
             SELECT run_id, employee_id, NULL::int AS year FROM payroll_run_entries \
             WHERE tenant_id = $1 AND employee_id = ANY($2) AND kind = 'ADDITION' AND code = $3 \
             UNION ALL SELECT pay_run_id, employee_id, year::int FROM payroll_ticket_requests \
             WHERE tenant_id = $1 AND employee_id = ANY($2) AND pay_run_id IS NOT NULL) AS paid \
         JOIN payroll_runs r ON r.tenant_id = $1 AND r.id = paid.run_id \
         WHERE r.status = 'LOCKED' AND NOT r.is_trial \
         GROUP BY paid.employee_id, paid_year",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .bind(FLIGHT_TICKET)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the paid flight tickets of a year"))?;
    Ok(rows
        .into_iter()
        .map(|(employee, year, month)| ((employee, year), month_of(month)))
        .collect())
}

// --- what the policy says of these people --------------------------------------------------------------------------------

/// The policy as it is now, with what it needs to know of some employees.
struct Today {
    rule: TicketRule,
    nationalities: HashMap<Uuid, String>,
    /// Family members kept for travel tickets; nobody with none.
    family: HashMap<Uuid, i64>,
}

impl Today {
    async fn of(tx: &mut TenantTx, employees: &[Uuid]) -> Result<Self, AppError> {
        Ok(Today {
            rule: ticket_policy::rule(tx).await?,
            nationalities: people::directory::nationalities_of(tx, employees).await?,
            family: people::dependants::count_for(tx, employees, DependantPurpose::TravelTicket)
                .await?,
        })
    }

    fn max_family_members(&self, employee: Uuid) -> i32 {
        let kept = self.family.get(&employee).copied().unwrap_or_default();
        i32::try_from(kept)
            .unwrap_or(i32::MAX)
            .min(self.rule.max_family_members)
    }

    /// The tickets of this employee with so many of his family, or the first thing that stands in the way.
    fn terms(&self, employee: Uuid, family_members: i32) -> Result<TicketTerms, TicketProblem> {
        match self.rule.pays {
            None => return Err(TicketProblem::NoTicketPolicy),
            Some(TicketPayment::ByContract) => return Err(TicketProblem::TicketByContractOpen),
            Some(TicketPayment::Yearly) => {}
        }
        if family_members > self.max_family_members(employee) {
            return Err(TicketProblem::TooManyFamilyMembers);
        }
        let nationality = self
            .nationalities
            .get(&employee)
            .ok_or(TicketProblem::NoTicketCost)?;
        let cost = self
            .rule
            .costs
            .get(nationality)
            .ok_or(TicketProblem::NoTicketCost)?;
        Ok(TicketTerms {
            nationality: nationality.clone(),
            cost: Money::from_halalas(*cost),
            tickets: family_members + 1,
            policy_version: self.rule.version,
        })
    }
}

// --- the stored request --------------------------------------------------------------------------------------------------

/// A request with its run.
macro_rules! select_tickets {
    () => {
        "SELECT t.id, t.employee_id, t.year, t.family_members, t.status, t.approval_request_id, t.requested_by_membership_id, \
             t.decided_at, t.terms, t.amount, t.amount_problem, t.pay_run_id, t.pay_way, r.period_start AS pay_month, \
             t.withdrawn_at, t.withdrawn_by_membership_id, t.withdraw_reason, t.created_at, t.agreed \
             FROM payroll_ticket_requests t \
             LEFT JOIN payroll_runs r ON r.tenant_id = t.tenant_id AND r.id = t.pay_run_id "
    };
}

/// Which requests a list shows: $2 one employee, $3 a status, $4 the employees a search found.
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
    year: i32,
    family_members: i32,
    status: TripStatus,
    approval_request_id: Option<Uuid>,
    requested_by: Uuid,
    decided_at: Option<DateTime<Utc>>,
    terms: Option<TicketTerms>,
    amount: Option<i64>,
    problem: Option<TicketProblem>,
    payment: Option<TripPayment>,
    withdrawn: Option<(DateTime<Utc>, Uuid, String)>,
    created_at: DateTime<Utc>,
    /// What the last approval saw.
    agreed: Option<TicketTerms>,
}

impl Stored {
    /// The first day a run has to reach.
    fn first_day(&self) -> Result<CivilDate, AppError> {
        NaiveDate::from_ymd_opt(self.year, 1, 1)
            .map(CivilDate::from_naive)
            .ok_or_else(AppError::internal)
    }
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
        year: i32::from(row.try_get::<i16, _>("year")?),
        family_members: i32::from(row.try_get::<i16, _>("family_members")?),
        status: TripStatus::from_db(&status).ok_or_else(|| unknown("unknown ticket status"))?,
        approval_request_id: row.try_get("approval_request_id")?,
        requested_by: row.try_get("requested_by_membership_id")?,
        decided_at: row.try_get("decided_at")?,
        terms: terms
            .map(serde_json::from_value)
            .transpose()
            .map_err(|_| unknown("unreadable ticket terms"))?,
        amount: row.try_get("amount")?,
        problem: problem
            .map(|code| {
                TicketProblem::from_code(&code).ok_or_else(|| unknown("unknown ticket problem"))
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
        agreed: row
            .try_get::<Option<Value>, _>("agreed")?
            .map(serde_json::from_value)
            .transpose()
            .map_err(|_| unknown("unreadable agreed ticket terms"))?,
    })
}

async fn load(tx: &mut TenantTx, id: Uuid) -> Result<Option<Stored>, AppError> {
    sqlx::query(concat!(
        select_tickets!(),
        "WHERE t.tenant_id = $1 AND t.id = $2"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read a ticket request"))?
    .as_ref()
    .map(stored)
    .transpose()
    .map_err(query_failed("decode a ticket request"))
}

/// The request, locked until the transaction ends.
async fn hold(tx: &mut TenantTx, id: Uuid) -> Result<Option<Stored>, AppError> {
    sqlx::query(
        "SELECT id FROM payroll_ticket_requests WHERE tenant_id = $1 AND id = $2 FOR UPDATE",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("lock a ticket request"))?;
    load(tx, id).await
}

/// A request of his for this year waits or is approved.
async fn has_one(tx: &mut TenantTx, employee: Uuid, year: i32) -> Result<bool, AppError> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM payroll_ticket_requests WHERE tenant_id = $1 AND employee_id = $2 AND year = $3 \
         AND status IN ('PENDING', 'APPROVED'))",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee)
    .bind(year)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("find the ticket request of a year"))
}

/// The requests as the caller may see them, in the order given. `decides`: he is a step of their approval chain.
async fn shown(
    module: &Payroll,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    tickets: Vec<Stored>,
    decides: bool,
) -> Result<Vec<Ticket>, AppError> {
    if tickets.is_empty() {
        return Ok(Vec::new());
    }
    let people: Vec<Uuid> = tickets.iter().map(|ticket| ticket.employee_id).collect();
    let members = tickets.iter().flat_map(|ticket| {
        [
            Some(ticket.requested_by),
            ticket.withdrawn.as_ref().map(|(_, by, _)| *by),
        ]
    });
    let named: HashSet<Uuid> = people.iter().copied().chain(members.flatten()).collect();
    let named: Vec<Uuid> = named.into_iter().collect();
    let refs = people::insights::refs_by_employee_or_membership(tx, &named).await?;
    let subjects = people::directory::subjects_of(tx, &people).await?;
    let facts: HashMap<Uuid, NaiveDate> = people::directory::employee_facts_of(tx, &people)
        .await?
        .into_iter()
        .map(|person| (person.id, person.hire_date))
        .collect();
    let paid = paid_months(tx, &people).await?;
    let today = Today::of(tx, &people).await?;
    let viewer = Viewer::of(tx, caller, RIGHTS).await?;
    let waits_for_a_run = |ticket: &Stored| {
        ticket.status == TripStatus::Approved
            && ticket.payment.is_none()
            && ticket.amount.is_some_and(|amount| amount > 0)
    };
    let free: Vec<(Uuid, Uuid, NaiveDate)> = tickets
        .iter()
        .filter(|ticket| waits_for_a_run(ticket))
        .filter_map(|ticket| {
            let began = ticket_began(ticket.year, ticket.created_at)?;
            Some((ticket.id, ticket.employee_id, began))
        })
        .collect();
    let settled = settled(tx, module.leavers.as_deref(), FLIGHT_TICKET, &free).await?;
    tickets
        .into_iter()
        .map(|ticket| {
            let subject = subjects.get(&ticket.employee_id);
            let amounts_shown = decides || viewer.sees_amounts(caller, ticket.employee_id, subject);
            let may_withdraw = ticket.status == TripStatus::Approved
                && if viewer.own == Some(ticket.employee_id) {
                    viewer.requests
                } else {
                    viewer.manages(caller, subject)
                };
            let in_settlement = settled.contains(&ticket.id)
                && viewer.reads_settlement(caller, ticket.employee_id, subject);
            let (problem, terms, amount) = match (ticket.status, ticket.agreed) {
                // Approved a moment ago; the job has not applied it yet.
                (TripStatus::Pending, Some(agreed)) => {
                    let amount = agreed.amount();
                    (None, Some(agreed), Some(amount))
                }
                (TripStatus::Pending, None) => {
                    match today.terms(ticket.employee_id, ticket.family_members) {
                        Ok(terms) => {
                            let amount = terms.amount();
                            (None, Some(terms), Some(amount))
                        }
                        Err(problem) => (Some(problem), None, None),
                    }
                }
                _ => (ticket.problem, ticket.terms, ticket.amount),
            };
            let hire_date = *facts
                .get(&ticket.employee_id)
                .ok_or_else(AppError::internal)?;
            Ok(Ticket {
                id: ticket.id,
                employee: refs
                    .get(&ticket.employee_id)
                    .cloned()
                    .ok_or_else(AppError::internal)?,
                year: ticket.year,
                family_members: ticket.family_members,
                tickets: ticket.family_members + 1,
                hire_date: CivilDate::from_naive(hire_date),
                service_months: service_months(
                    hire_date,
                    approvals::saudi_date(ticket.created_at),
                )?,
                paid_in_month: paid
                    .get(&(ticket.employee_id, ticket.year))
                    .filter(|_| amounts_shown)
                    .cloned(),
                status: ticket.status,
                problem,
                amounts_shown,
                terms: terms.filter(|_| amounts_shown),
                amount: amount.filter(|_| amounts_shown).map(Money::from_halalas),
                payment: ticket.payment.filter(|_| amounts_shown),
                in_settlement,
                may_withdraw,
                approval_request_id: ticket.approval_request_id,
                requested_by: refs.get(&ticket.requested_by).cloned(),
                requested_by_membership_id: ticket.requested_by,
                decided_at: ticket.decided_at.map(Timestamp::from_datetime),
                withdrawal: ticket.withdrawn.map(|(at, by, reason)| TripWithdrawal {
                    at: Timestamp::from_datetime(at),
                    by: refs.get(&by).cloned(),
                    by_membership_id: by,
                    reason,
                }),
                created_at: Timestamp::from_datetime(ticket.created_at),
            })
        })
        .collect()
}

async fn show_one(
    module: &Payroll,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    id: Uuid,
) -> Result<Ticket, AppError> {
    let ticket = load(tx, id).await?.ok_or_else(AppError::internal)?;
    let mut shown = shown(module, tx, caller, vec![ticket], false).await?;
    shown.pop().ok_or_else(AppError::internal)
}

// --- services ------------------------------------------------------------------------------------------------------------

/// What a new request can be today. The rights of [`submit`]. 400 `employee_id` NOT_LINKED.
pub async fn form(
    module: &Payroll,
    caller: &Caller<'_>,
    employee_id: Option<Uuid>,
) -> Result<TicketForm, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let employee = resolve_employee(&mut tx, caller, RIGHTS, employee_id).await?;
    let day = module.today();
    let stopped = trip_switch::is_off(&mut tx, FLIGHT_TICKET, &employee, day, day).await?;
    let year = year_of(day);
    let already_requested = has_one(&mut tx, employee.id, year).await?;
    let paid_in_month = paid_months(&mut tx, &[employee.id])
        .await?
        .remove(&(employee.id, year));
    let hire_date = employee.hire_date;
    let today = Today::of(&mut tx, &[employee.id]).await?;
    let terms = today.terms(employee.id, 0);
    let subject = people::directory::subject_of_employee(&mut tx, employee.id).await?;
    let viewer = Viewer::of(&mut tx, caller, RIGHTS).await?;
    let amounts_shown = viewer.sees_amounts(caller, employee.id, subject.as_ref());
    let max_family_members = today.max_family_members(employee.id);
    let employee = people::insights::employee_refs(&mut tx, &[employee.id])
        .await?
        .pop()
        .ok_or_else(AppError::internal)?;
    tx.commit().await?;
    Ok(TicketForm {
        employee,
        year,
        stopped,
        already_requested,
        hire_date: CivilDate::from_naive(hire_date),
        service_months: service_months(hire_date, day)?,
        paid_in_month: paid_in_month.filter(|_| amounts_shown),
        problem: terms.as_ref().err().copied(),
        max_family_members,
        amounts_shown,
        cost: terms.ok().filter(|_| amounts_shown).map(|terms| terms.cost),
    })
}

/// Asks for the tickets of this year: for oneself with `payroll.ticket.request`, for another employee with
/// `payroll.ticket.request_on_behalf` on him. The approvals permissions apply as well. 400 `employee_id` NOT_LINKED, `year`
/// NOT_THIS_YEAR, `family_members` OUT_OF_RANGE; 409 `employee_id` TICKETS_STOPPED (the item is off for him) / NOT_EMPLOYED /
/// NO_TICKET_POLICY / TICKET_BY_CONTRACT_OPEN, `family_members` TOO_MANY_FAMILY_MEMBERS, `year` ONE_A_YEAR. A missing cost refuses
/// nothing here. Audited.
pub async fn submit(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &TicketInput,
) -> Result<Ticket, AppError> {
    let day = module.today();
    let mut problems = Vec::new();
    if input.year != year_of(day) {
        problems.push(field_error("year", "NOT_THIS_YEAR"));
    }
    if !(0..=ticket_policy::MAX_FAMILY_MEMBERS).contains(&input.family_members) {
        problems.push(field_error("family_members", "OUT_OF_RANGE"));
    }
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let employee = resolve_employee(&mut tx, caller, RIGHTS, input.employee_id).await?;
    trip_switch::hold_on(&mut tx).await?;
    if trip_switch::is_off(&mut tx, FLIGHT_TICKET, &employee, day, day).await? {
        return Err(trip_switch::stopped(FLIGHT_TICKET));
    }
    ensure_setup(&mut tx).await?;
    // Two requests about one employee are checked one after the other.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('payroll.ticket:' || $1::text, 0))")
        .bind(employee.id)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("lock the ticket requests of an employee"))?;
    if day < employee.hire_date || employee.end_date.is_some_and(|end| day > end) {
        return Err(conflict(
            "The employee is not employed today.",
            "employee_id",
            "NOT_EMPLOYED",
        ));
    }
    let today = Today::of(&mut tx, &[employee.id]).await?;
    match today.terms(employee.id, input.family_members) {
        Ok(_) | Err(TicketProblem::NoTicketCost) => {}
        Err(problem) => return Err(problem.refuses()),
    }
    if has_one(&mut tx, employee.id, input.year).await? {
        return Err(conflict(
            "A ticket request of this employee for this year waits or is approved.",
            "year",
            "ONE_A_YEAR",
        ));
    }
    let paid = paid_months(&mut tx, &[employee.id]).await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO payroll_ticket_requests (tenant_id, employee_id, year, family_members, requested_by_membership_id) \
         VALUES ($1, $2, $3, $4, $5) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee.id)
    .bind(input.year)
    .bind(input.family_members)
    .bind(caller.principal.membership_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("insert a ticket request"))?;
    let approval = approvals::requests::submit_in(
        &module.attendance.approvals,
        &mut tx,
        caller,
        meta,
        &SubmitInput {
            request_type_code: APPROVAL_TYPE_CODE.to_owned(),
            subject_ref: Some(employee.id),
            entity_ref: Some(id),
            facts: Some(json!({
                "ticket_year": input.year, "ticket_count": input.family_members + 1,
                "family_members": input.family_members, "hire_date": employee.hire_date.to_string(),
                "ticket_paid_this_year": paid.contains_key(&(employee.id, input.year)),
            })),
        },
    )
    .await?;
    sqlx::query(
        "UPDATE payroll_ticket_requests SET approval_request_id = $3 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(approval.id)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("link the approval request of a ticket request"))?;
    let after = json!({
        "employee_id": employee.id, "year": input.year, "family_members": input.family_members,
        "approval_request_id": approval.id,
    });
    let actor = Actor::from_principal(&caller.principal);
    record(&mut tx, &actor, meta, SUBMITTED, id, (None, after)).await?;
    let created = show_one(module, &mut tx, caller, id).await?;
    tx.commit().await?;
    Ok(created)
}

/// Needs `payroll.ticket.read` covering the employee, or the caller is a step of the request's approval chain: he sees what it pays
/// without any right on runs, since nobody approves an amount he cannot see. 404 for an unknown id.
pub async fn get(module: &Payroll, caller: &Caller<'_>, id: Uuid) -> Result<Ticket, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let Some(ticket) = load(&mut tx, id).await? else {
        // Who may read no request at all does not learn which ids exist.
        caller.grants(&mut tx, TICKET_READ).await?;
        return Err(AppError::not_found());
    };
    let decides = match ticket.approval_request_id {
        Some(request) => {
            let engine = &module.attendance.approvals;
            approvals::requests::is_in_path(engine, &mut tx, &caller.principal, request).await?
        }
        None => false,
    };
    if !decides {
        require_on_employee(&mut tx, caller, TICKET_READ, ticket.employee_id).await?;
    }
    let mut shown = shown(module, &mut tx, caller, vec![ticket], decides).await?;
    tx.commit().await?;
    shown.pop().ok_or_else(AppError::internal)
}

/// Needs `payroll.ticket.read`: on the employee when filtered; company-wide for the whole company; otherwise the caller's own. Latest
/// first.
pub async fn list(
    module: &Payroll,
    caller: &Caller<'_>,
    filter: &TicketFilter,
    page: &PageRequest,
) -> Result<TicketPage, AppError> {
    let after = page.cursor.as_deref().map(decode_cursor).transpose()?;
    let text = needle(filter.q.as_deref())?;
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let grants = caller.grants(&mut tx, TICKET_READ).await?;
    let others = caller
        .access
        .grants(&mut tx, &caller.principal, TICKET_REQUEST_ON_BEHALF)
        .await?;
    let viewer = Viewer::of(&mut tx, caller, RIGHTS).await?;
    let mut answer = TicketPage {
        items: Vec::new(),
        total: 0,
        page: PageInfo::last(),
        may_request: viewer.requests && viewer.own.is_some(),
        may_request_for_others: !others.is_empty(),
    };
    let employee = match filter.employee_id {
        Some(id) => {
            require_on_employee(&mut tx, caller, TICKET_READ, id).await?;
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
    answer.total = sqlx::query_scalar(concat!(
        "SELECT count(*) FROM payroll_ticket_requests t ",
        listed!()
    ))
    .bind(tenant)
    .bind(employee)
    .bind(status)
    .bind(&found)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("count ticket requests"))?;
    let (after_time, after_id) = after.unzip();
    let rows = sqlx::query(concat!(
        select_tickets!(),
        listed!(),
        "AND ($5::timestamptz IS NULL OR (t.created_at, t.id) < ($5, $6)) ORDER BY t.created_at DESC, t.id DESC LIMIT $7"
    ))
    .bind(tenant)
    .bind(employee)
    .bind(status)
    .bind(&found)
    .bind(after_time)
    .bind(after_id)
    .bind(i64::from(page.limit) + 1)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list ticket requests"))?;
    let mut tickets = rows
        .iter()
        .map(stored)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode a ticket request"))?;
    let limit = usize::try_from(page.limit).unwrap_or(usize::MAX);
    let more = tickets.len() > limit;
    tickets.truncate(limit);
    if let Some(last) = tickets.last().filter(|_| more) {
        let (time, id) = (last.created_at.timestamp_micros(), last.id.simple());
        answer.page = PageInfo::more(format!("{time}_{id}")).map_err(|_| AppError::internal())?;
    }
    answer.items = shown(module, &mut tx, caller, tickets, false).await?;
    tx.commit().await?;
    Ok(answer)
}

fn decode_cursor(cursor: &str) -> Result<(DateTime<Utc>, Uuid), AppError> {
    let bad = || invalid("cursor", "INVALID_VALUE");
    let (time, id) = cursor.split_once('_').ok_or_else(bad)?;
    let time = time
        .parse()
        .ok()
        .and_then(DateTime::from_timestamp_micros)
        .ok_or_else(bad)?;
    Ok((time, Uuid::try_parse(id).map_err(|_| bad())?))
}

/// Cancels an APPROVED request. His own: `payroll.ticket.request`; anybody else's: `payroll.ticket.manage` on him. Its amount comes off
/// an open run, which then asks for a new calculation. Sent again: the same answer, nothing happens twice. 400 `reason`
/// INVALID_LENGTH; 409 `status` NOT_APPROVED, [`crate::trips::IN_PAYROLL`], BANK_FILE_EXPORTED, IN_SETTLEMENT (to himself 403
/// `ticket_id` OWN_RECORD). Audited; he is told when it was not he.
pub async fn withdraw(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &TripWithdrawInput,
) -> Result<Ticket, AppError> {
    let reason = input.reason.trim();
    if !(3..=300).contains(&reason.chars().count()) {
        return Err(invalid("reason", "INVALID_LENGTH"));
    }
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, TICKET_READ).await?;
    let ticket = load(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    let employee = require_on_employee(&mut tx, caller, TICKET_READ, ticket.employee_id).await?;
    let own = employee.membership_id == Some(caller.principal.membership_id);
    if own {
        caller.grants(&mut tx, TICKET_REQUEST).await?;
    } else {
        require_on_employee(&mut tx, caller, TICKET_MANAGE, ticket.employee_id).await?;
    }
    // The runs before the request, as a calculation takes them. Only who may cancel it waits for them or holds them.
    lock_open_runs(&mut tx).await?;
    let ticket = hold(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    if ticket.status == TripStatus::Withdrawn {
        let answer = show_one(module, &mut tx, caller, id).await?;
        tx.commit().await?;
        return Ok(answer);
    }
    if ticket.status != TripStatus::Approved {
        return Err(conflict(
            "Only an approved ticket request is cancelled here. Cancel one that waits in its approval request.",
            "status",
            "NOT_APPROVED",
        ));
    }
    let settlements = module.leavers.as_deref();
    let whose = (own, "ticket_id");
    refuse_in_settlement(&mut tx, settlements, (FLIGHT_TICKET, id), whose).await?;
    let run = ticket.payment.as_ref().map(|payment| payment.run_id);
    if let Some(run) = run {
        may_let_go(&mut tx, run).await?;
    }
    sqlx::query(
        "UPDATE payroll_ticket_requests SET status = 'WITHDRAWN', pay_run_id = NULL, pay_way = NULL, withdrawn_at = now(), \
         withdrawn_by_membership_id = $3, withdraw_reason = $4 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(caller.principal.membership_id)
    .bind(reason)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("cancel a ticket request"))?;
    if ticket.amount.is_some_and(|amount| amount > 0) {
        let first = ticket.first_day()?;
        ask_for_calculation(&mut tx, ticket.employee_id, first, Stale::Withdrawn(run)).await?;
    }
    if let Some(approval) = ticket.approval_request_id {
        // Nobody has to finish what a task rule opened for it.
        let payload = json!({
            "record_type": "REQUEST", "record_id": approval, "state": "CANCELLED", "cancelled": true,
        });
        jobs::publish(&mut tx, DomainEvent::new(RECORD_STATE_CHANGED, payload))
            .await
            .map_err(|_| AppError::internal())?;
        if let Some(member) = employee.membership_id.filter(|_| !own) {
            let notice = alerts::Notice::new(
                alerts::NotificationKind::FlightTicketWithdrawn,
                alerts::EntityType::ApprovalRequest,
                approval,
            )
            .about(Some(employee.id))
            .with(alerts::NotificationParams {
                period: Some(ticket.year.to_string()),
                ..alerts::NotificationParams::default()
            });
            alerts::notify(&mut tx, &notice, &[member]).await?;
        }
    }
    let before = json!({ "status": ticket.status, "payroll_run_id": run });
    let after = json!({
        "status": TripStatus::Withdrawn, "employee_id": ticket.employee_id, "year": ticket.year,
    });
    let actor = Actor::from_principal(&caller.principal);
    record(&mut tx, &actor, meta, WITHDRAWN, id, (Some(before), after)).await?;
    let answer = show_one(module, &mut tx, caller, id).await?;
    tx.commit().await?;
    Ok(answer)
}

// --- the approval --------------------------------------------------------------------------------------------------------

/// The approval approved the request: the approver saw `seen`, and that is what it pays ([`crate::agreed`]).
pub(crate) async fn agree(tx: &mut TenantTx, id: Uuid, seen: Option<i64>) -> Result<(), AppError> {
    let Some(ticket) = hold(tx, id)
        .await?
        .filter(|ticket| ticket.status == TripStatus::Pending)
    else {
        return Ok(());
    };
    // Refused here too: an approval of an earlier step is the last one when the steps after it are passed.
    let terms = Today::of(tx, &[ticket.employee_id])
        .await?
        .terms(ticket.employee_id, ticket.family_members)
        .map_err(|problem| conflict(problem.words(), "ticket", problem.code()))?;
    crate::agreed::as_seen(Some(terms.amount()), seen)?;
    sqlx::query("UPDATE payroll_ticket_requests SET agreed = $3 WHERE tenant_id = $1 AND id = $2")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .bind(serde_json::to_value(&terms).map_err(|_| AppError::internal())?)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("write what was approved of a ticket request"))?;
    Ok(())
}

/// The decide guard of ticket requests: the LAST approval is refused while there is no amount.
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
            let Some(ticket) = load(tx, id).await? else {
                return Ok(());
            };
            Today::of(tx, &[ticket.employee_id])
                .await?
                .terms(ticket.employee_id, ticket.family_members)
                .map(|_| ())
                .map_err(|problem| conflict(problem.words(), "ticket", problem.code()))
        })
    }
}

/// [`approvals::TakenBack`]: the ticket requests among these that were cancelled after their approval.
#[derive(Debug, Clone, Copy, Default)]
pub struct TakenBackTickets;

impl approvals::TakenBack for TakenBackTickets {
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
                "SELECT approval_request_id, withdrawn_at FROM payroll_ticket_requests \
                 WHERE tenant_id = $1 AND approval_request_id = ANY($2) AND withdrawn_at IS NOT NULL",
            )
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(request_ids)
            .fetch_all(&mut **tx)
            .await
            .map_err(query_failed("read ticket requests that were cancelled"))?;
            Ok(rows.into_iter().collect())
        })
    }
}

/// Applies the decision of `approval` (job [`crate::decision`]). On an approval the policy's words and the amount are written down, and a
/// calculated run that could carry it asks for a new calculation. False: no waiting request of this approval, so an event that comes
/// twice does nothing.
pub(crate) async fn decide(
    tx: &mut TenantTx,
    (id, approval): (Uuid, Uuid),
    status: TripStatus,
) -> Result<bool, AppError> {
    let waits = |ticket: &Stored| {
        ticket.status == TripStatus::Pending && ticket.approval_request_id == Some(approval)
    };
    if !load(tx, id).await?.as_ref().is_some_and(waits) {
        return Ok(false);
    }
    lock_open_runs(tx).await?;
    let Some(ticket) = hold(tx, id).await?.filter(waits) else {
        return Ok(false);
    };
    let (terms, problem) = match (status, ticket.agreed.clone()) {
        (TripStatus::Approved, Some(agreed)) => (Some(agreed), None),
        (TripStatus::Approved, None) => {
            let today = Today::of(tx, &[ticket.employee_id]).await?;
            match today.terms(ticket.employee_id, ticket.family_members) {
                Ok(terms) => (Some(terms), None),
                Err(problem) => (None, Some(problem)),
            }
        }
        _ => (None, None),
    };
    let amount = terms.as_ref().map(TicketTerms::amount);
    sqlx::query(
        "UPDATE payroll_ticket_requests SET status = $3, decided_at = now(), terms = $4, amount = $5, amount_problem = $6 \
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
    .bind(problem.map(TicketProblem::code))
    .execute(&mut **tx)
    .await
    .map_err(query_failed("decide a ticket request"))?;
    if amount.is_some_and(|amount| amount > 0) {
        let first = ticket.first_day()?;
        ask_for_calculation(tx, ticket.employee_id, first, Stale::Approved).await?;
    }
    let before = json!({ "status": TripStatus::Pending });
    let after = json!({ "status": status, "problem": problem });
    let meta = RequestMeta::default();
    let values = (Some(before), after);
    record(tx, &Actor::System, &meta, DECIDED, id, values).await?;
    Ok(true)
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

    const HIM: Uuid = Uuid::from_u128(1);

    fn today(pays: Option<TicketPayment>, allowed: i32, kept: i64) -> Today {
        Today {
            rule: TicketRule {
                pays,
                max_family_members: allowed,
                version: 4,
                costs: [("EGY".to_owned(), 90_000)].into(),
            },
            nationalities: HashMap::from([(HIM, "EGY".to_owned())]),
            family: HashMap::from([(HIM, kept)]),
        }
    }

    #[test]
    fn an_amount_is_the_cost_of_his_nationality_for_every_ticket() {
        let yearly = Some(TicketPayment::Yearly);
        let terms = today(yearly, 3, 2).terms(HIM, 2).unwrap();
        assert_eq!((terms.tickets, terms.policy_version), (3, 4));
        assert_eq!(terms.amount(), 270_000);
        // The policy, then his file, is the limit.
        assert_eq!(today(yearly, 1, 5).max_family_members(HIM), 1);
        assert_eq!(today(yearly, 5, 2).max_family_members(HIM), 2);
        let refused = |today: Today, family| today.terms(HIM, family).unwrap_err();
        assert_eq!(
            refused(today(yearly, 3, 2), 3),
            TicketProblem::TooManyFamilyMembers
        );
        assert_eq!(
            refused(today(yearly, 0, 2), 1),
            TicketProblem::TooManyFamilyMembers
        );
        assert_eq!(refused(today(None, 0, 0), 0), TicketProblem::NoTicketPolicy);
        assert_eq!(
            refused(today(Some(TicketPayment::ByContract), 0, 0), 0),
            TicketProblem::TicketByContractOpen
        );
        let mut elsewhere = today(yearly, 0, 0);
        elsewhere.nationalities.insert(HIM, "IND".to_owned());
        assert_eq!(refused(elsewhere, 0), TicketProblem::NoTicketCost);
    }

    #[test]
    fn the_codes_match_their_wire_text_and_the_default_chain_is_valid() {
        for problem in TicketProblem::ALL {
            assert_eq!(json!(problem), problem.code());
            assert_eq!(TicketProblem::from_code(problem.code()), Some(problem));
        }
        let kind = approval_type();
        assert!(
            approvals::money::check_steps(kind.code, Some(kind.module), &kind.default_steps)
                .is_ok()
        );
    }

    #[test]
    fn a_cursor_names_a_time_and_an_id() {
        let time = DateTime::from_timestamp_micros(1_798_000_000_123_456).unwrap();
        let text = format!("{}_{}", time.timestamp_micros(), HIM.simple());
        assert_eq!(decode_cursor(&text).unwrap(), (time, HIM));
        for bad in ["", "1", "x_1", "1_x"] {
            assert!(decode_cursor(bad).is_err(), "{bad}");
        }
    }
}
