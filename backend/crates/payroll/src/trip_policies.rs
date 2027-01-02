//! The business trip policies of the company (T-0283, migration 0136): what a trip to a city pays, and for which employees.
//!
//! - **What reads them.** A business trip ([`crate::trips`], T-0270) goes to a city of his policy, and on its approval the policy's
//!   words and amounts are written into the trip: a later change of the policy changes no approved trip. No run reads a policy.
//! - A policy has a name, a way to count the stay (by day, or by night: one day less), destinations and employees. A
//!   destination is a city of the company with its days of travel and three amounts. Its total is the three amounts added:
//!   neither the days nor the way of counting change it.
//! - **One policy per employee.** Whoever has one is refused in a second (409 [`IN_OTHER_POLICY`]), since nothing could tell
//!   which of the two pays his trip. [`candidates`] names the policy of everybody who has one.
//! - **Who can be chosen:** the active employees. Somebody who left stays in his policy until he is taken out.
//! - One version per policy, with its destinations and employees: two people who save follow each other, and the second reads
//!   first (409 STALE_VERSION).
//! - Cities are added and listed. Names of cities and of policies exist once per company, in any spelling.
//!
//! Rights: read `payroll.run.read`, change `payroll.component.manage`, both for the whole company. Every change is audited; the
//! employees go into as many audit rows as they need ([`AUDITED_PEOPLE`]).

use std::collections::{HashMap, HashSet};

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use db::TenantTx;
use kernel::{AppError, EmployeeRef, ErrorCode, Money, PageInfo, PageRequest};
use people::placements::{Named, Placement};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use crate::entry_names::{clean, match_key};
use crate::group_rights::holds;
use crate::open_payments::{matches, needle};
use crate::pay_group_members::page_of;
use crate::pay_group_people::STALE_VERSION;
use crate::salary::may_change_allowances;
use crate::{COMPONENT_MANAGE, Payroll, RUN_READ, conflict, field_error, invalid, query_failed};

pub const TRIP_POLICY_CREATED: Action = Action::new("payroll.trip_policy.create");
pub const TRIP_POLICY_UPDATED: Action = Action::new("payroll.trip_policy.update");
pub const TRIP_POLICY_DELETED: Action = Action::new("payroll.trip_policy.delete");
pub const TRIP_CITY_CREATED: Action = Action::new("payroll.trip_city.create");

/// 409 detail code (field `employee_ids[n]`): this employee has another trip policy.
pub const IN_OTHER_POLICY: &str = "IN_OTHER_POLICY";

const ENTITY: &str = "payroll_trip_policy";
/// Longest name of a policy or a city (migration 0136 CHECK).
const MAX_NAME: usize = 100;
/// Most days of travel to a city (migration 0136 CHECK).
const MAX_TRAVEL_DAYS: i32 = 365;
/// Highest amount, in halalas (migration 0136 CHECK).
const MAX_AMOUNT: i64 = 1_000_000_000;
const MAX_DESTINATIONS: usize = 200;
const MAX_EMPLOYEES: usize = 10_000;
/// Most employees one audit row names. An audit value takes 65,536 bytes (migration 0010): 500 ids are 20,000 of them, and
/// 200 destinations with the longest numbers 32,000.
const AUDITED_PEOPLE: usize = 500;

/// How the days of stay of a trip are counted. PER_DAY: as many as the trip has. PER_NIGHT: one less.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TripStayBasis {
    PerDay,
    PerNight,
}

impl TripStayBasis {
    const fn db_value(self) -> &'static str {
        match self {
            TripStayBasis::PerDay => "PER_DAY",
            TripStayBasis::PerNight => "PER_NIGHT",
        }
    }

    fn from_db(value: &str) -> Result<Self, sqlx::Error> {
        match value {
            "PER_DAY" => Ok(TripStayBasis::PerDay),
            "PER_NIGHT" => Ok(TripStayBasis::PerNight),
            _ => Err(sqlx::Error::Decode("unknown way to count a stay".into())),
        }
    }
}

/// A city a trip policy can name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TripCity {
    pub id: Uuid,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TripCityList {
    /// By name.
    pub items: Vec<TripCity>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct TripCityInput {
    /// 1 to 100 characters; once per company, in any spelling.
    pub name: String,
}

/// What a policy pays for a trip to one city.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TripDestination {
    pub city_id: Uuid,
    pub city_name: String,
    pub travel_days: i32,
    pub accommodation: Money,
    pub transport: Money,
    pub food: Money,
    /// The three amounts added; not multiplied by days.
    pub total: Money,
}

/// An employee of a trip policy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TripPolicyEmployee {
    pub employee: EmployeeRef,
    /// false: he left the company. He stays here until he is taken out.
    pub active: bool,
}

/// A business trip policy (T-0283).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TripPolicy {
    pub id: Uuid,
    pub name: String,
    pub stay_basis: TripStayBasis,
    /// Of the policy with its destinations and employees; sent back as `expected_version`.
    pub version: i32,
    /// In the order they were saved.
    pub destinations: Vec<TripDestination>,
    /// By employee number.
    pub employees: Vec<TripPolicyEmployee>,
}

/// A trip policy in the list: how many employees it has, without their names (`GET` of the policy has them).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TripPolicySummary {
    pub id: Uuid,
    pub name: String,
    pub stay_basis: TripStayBasis,
    /// Of the policy with its destinations and employees; sent back as `expected_version`.
    pub version: i32,
    /// In the order they were saved.
    pub destinations: Vec<TripDestination>,
    pub employee_count: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TripPolicyList {
    /// Oldest first.
    pub items: Vec<TripPolicySummary>,
    /// The caller may add, change and delete them, and add cities.
    pub may_change: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct TripDestinationInput {
    /// A city of the company, once per policy.
    pub city_id: Uuid,
    /// 0 to 365.
    pub travel_days: i32,
    /// Each amount: 0 to 10,000,000 SAR.
    pub accommodation: Money,
    pub transport: Money,
    pub food: Money,
}

/// A whole trip policy, as it is to be from now on.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct TripPolicyInput {
    /// 1 to 100 characters; once per company, in any spelling.
    pub name: String,
    pub stay_basis: TripStayBasis,
    /// At most 200; may be empty.
    pub destinations: Vec<TripDestinationInput>,
    /// Everybody who has this policy, at most 10,000; may be empty. Nobody who has another trip policy.
    pub employee_ids: Vec<Uuid>,
}

/// A whole trip policy in place of the one that was read.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct TripPolicyUpdate {
    /// 1 to 100 characters; once per company, in any spelling.
    pub name: String,
    pub stay_basis: TripStayBasis,
    /// At most 200; may be empty. Whatever is not in the list is removed.
    pub destinations: Vec<TripDestinationInput>,
    /// Everybody who has this policy, at most 10,000; may be empty. Nobody who has another trip policy.
    pub employee_ids: Vec<Uuid>,
    /// The `version` the caller read.
    pub expected_version: i32,
}

/// Whom to list; each filter that is given must fit.
#[derive(Debug, Clone, Default)]
pub struct TripCandidateFilter {
    /// The policy that is being changed: its own employees can be chosen, also those who left.
    pub policy_id: Option<Uuid>,
    /// Part of the name or the employee number.
    pub q: Option<String>,
    /// Needs `people.employee.read`.
    pub work_location_id: Option<Uuid>,
    /// Exactly this unit, without the units below it.
    pub org_unit_id: Option<Uuid>,
    /// Needs `people.employee.read`.
    pub grade_id: Option<Uuid>,
    pub position_id: Option<Uuid>,
    pub legal_entity_id: Option<Uuid>,
}

/// Something the list can be filtered by.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TripFilterOption {
    pub id: Uuid,
    pub name_ar: String,
    pub name_en: String,
}

/// What the whole list, without any filter, can be filtered by; each only when somebody has it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TripCandidateOptions {
    /// Null = the caller may not filter by it: who works where is for readers with `people.employee.read`.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub work_locations: Option<Vec<TripFilterOption>>,
    pub org_units: Vec<TripFilterOption>,
    /// Null = the caller may not filter by it: the grades are for readers with `people.employee.read`.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub grades: Option<Vec<TripFilterOption>>,
    pub positions: Vec<TripFilterOption>,
    pub legal_entities: Vec<TripFilterOption>,
}

/// The name of a trip policy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TripPolicyRef {
    pub id: Uuid,
    pub name: String,
}

/// Somebody who can be chosen for a trip policy, or who has another one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TripCandidate {
    pub employee: EmployeeRef,
    /// false: he left, and is listed because the policy has him.
    pub active: bool,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub job_title_ar: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub job_title_en: Option<String>,
    /// Another trip policy has him, so he cannot be chosen (409 IN_OTHER_POLICY). Null = he can.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub other_policy: Option<TripPolicyRef>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TripCandidatePage {
    /// How many match, on all pages.
    pub total: i64,
    /// By employee number.
    pub items: Vec<TripCandidate>,
    pub options: TripCandidateOptions,
    pub page: PageInfo,
}

// --- what is asked for ---------------------------------------------------------------------------------------------------

/// A policy as it is to be stored, checked for everything that needs no other row.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Wanted {
    name: String,
    stay_basis: TripStayBasis,
    destinations: Vec<TripDestinationInput>,
    employees: Vec<Uuid>,
}

impl Wanted {
    fn of(policy: &TripPolicy) -> Self {
        Wanted {
            name: policy.name.clone(),
            stay_basis: policy.stay_basis,
            destinations: policy
                .destinations
                .iter()
                .map(|one| TripDestinationInput {
                    city_id: one.city_id,
                    travel_days: one.travel_days,
                    accommodation: one.accommodation,
                    transport: one.transport,
                    food: one.food,
                })
                .collect(),
            employees: policy.employees.iter().map(|one| one.employee.id).collect(),
        }
    }

    /// 400 with every problem at once.
    fn checked(
        name: &str,
        stay_basis: TripStayBasis,
        destinations: &[TripDestinationInput],
        employees: &[Uuid],
    ) -> Result<Self, AppError> {
        let mut problems = Vec::new();
        let (name, problem) = checked_name(name);
        problems.extend(problem.map(|code| field_error("name", code)));
        if destinations.len() > MAX_DESTINATIONS {
            problems.push(field_error("destinations", "TOO_MANY"));
        }
        if employees.len() > MAX_EMPLOYEES {
            problems.push(field_error("employee_ids", "TOO_MANY"));
        }
        if !problems.is_empty() {
            return Err(AppError::validation(problems));
        }
        let mut cities = HashSet::new();
        for (n, one) in destinations.iter().enumerate() {
            let mut wrong = |field: &str, code: &str| {
                problems.push(field_error(format!("destinations[{n}].{field}"), code));
            };
            if !cities.insert(one.city_id) {
                wrong("city_id", "DUPLICATE");
            }
            if !(0..=MAX_TRAVEL_DAYS).contains(&one.travel_days) {
                wrong("travel_days", "OUT_OF_RANGE");
            }
            for (field, amount) in [
                ("accommodation", one.accommodation),
                ("transport", one.transport),
                ("food", one.food),
            ] {
                if !(0..=MAX_AMOUNT).contains(&amount.halalas()) {
                    wrong(field, "OUT_OF_RANGE");
                }
            }
        }
        let mut people = HashSet::new();
        for (n, id) in employees.iter().enumerate() {
            if !people.insert(*id) {
                problems.push(field_error(format!("employee_ids[{n}]"), "DUPLICATE"));
            }
        }
        if !problems.is_empty() {
            return Err(AppError::validation(problems));
        }
        Ok(Wanted {
            name,
            stay_basis,
            destinations: destinations.to_vec(),
            employees: employees.to_vec(),
        })
    }

    /// The same policy: the order of the destinations counts, that of the employees does not.
    fn same_as(&self, other: &Wanted) -> bool {
        let people = |one: &Wanted| one.employees.iter().copied().collect::<HashSet<_>>();
        self.name == other.name
            && self.stay_basis == other.stay_basis
            && self.destinations == other.destinations
            && people(self) == people(other)
    }

    fn as_json(&self) -> Value {
        let destinations: Vec<Value> = self
            .destinations
            .iter()
            .map(|one| {
                json!({
                    "city_id": one.city_id, "travel_days": one.travel_days, "accommodation": one.accommodation,
                    "transport": one.transport, "food": one.food,
                })
            })
            .collect();
        json!({
            "name": self.name, "stay_basis": self.stay_basis, "destinations": destinations,
            "employee_count": self.employees.len(),
        })
    }
}

/// The name as it is stored, and what is wrong with it.
pub(crate) fn checked_name(name: &str) -> (String, Option<&'static str>) {
    let name = clean(name);
    let problem = if name.is_empty() {
        Some("REQUIRED")
    } else if name.chars().count() > MAX_NAME {
        Some("TOO_LONG")
    } else if !match_key(&name).chars().any(char::is_alphanumeric) {
        Some("INVALID_VALUE")
    } else {
        None
    };
    (name, problem)
}

fn total(accommodation: i64, transport: i64, food: i64) -> Money {
    Money::from_halalas(accommodation + transport + food)
}

// --- reading -------------------------------------------------------------------------------------------------------------

async fn begin_read(module: &Payroll, caller: &Caller<'_>) -> Result<TenantTx, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RUN_READ).await?;
    Ok(tx)
}

/// All policies of the company, or the one asked for.
async fn read(tx: &mut TenantTx, only: Option<Uuid>) -> Result<Vec<TripPolicySummary>, AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let heads: Vec<(Uuid, String, String, i32, i64)> = sqlx::query_as(
        "SELECT p.id, p.name, p.stay_basis, p.version, \
         (SELECT count(*) FROM payroll_trip_policy_employees m WHERE m.tenant_id = p.tenant_id AND m.policy_id = p.id) \
         FROM payroll_trip_policies p WHERE p.tenant_id = $1 AND ($2::uuid IS NULL OR p.id = $2) ORDER BY p.created_at, p.id",
    )
    .bind(tenant)
    .bind(only)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the trip policies"))?;
    let places = sqlx::query(
        "SELECT d.policy_id, d.city_id, c.name, d.travel_days, d.accommodation, d.transport, d.food \
         FROM payroll_trip_policy_destinations d \
         JOIN payroll_trip_cities c ON c.tenant_id = d.tenant_id AND c.id = d.city_id \
         WHERE d.tenant_id = $1 AND ($2::uuid IS NULL OR d.policy_id = $2) ORDER BY d.position, d.id",
    )
    .bind(tenant)
    .bind(only)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the destinations of trip policies"))?;
    let mut destinations: HashMap<Uuid, Vec<TripDestination>> = HashMap::new();
    for row in &places {
        let (policy, place) =
            destination(row).map_err(query_failed("decode a destination of a trip policy"))?;
        destinations.entry(policy).or_default().push(place);
    }
    heads
        .into_iter()
        .map(|(id, name, basis, version, employee_count)| {
            Ok(TripPolicySummary {
                id,
                name,
                stay_basis: TripStayBasis::from_db(&basis)?,
                version,
                destinations: destinations.remove(&id).unwrap_or_default(),
                employee_count,
            })
        })
        .collect::<Result<_, sqlx::Error>>()
        .map_err(query_failed("decode a trip policy"))
}

/// The policy each of `employees` has now; who has none is missing.
pub(crate) async fn of_employees(
    tx: &mut TenantTx,
    employees: &[Uuid],
) -> Result<HashMap<Uuid, TripPolicySummary>, AppError> {
    let placed: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT employee_id, policy_id FROM payroll_trip_policy_employees WHERE tenant_id = $1 AND employee_id = ANY($2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employees)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read whose trip policy it is"))?;
    let named: HashSet<Uuid> = placed.iter().map(|(_, policy)| *policy).collect();
    let only = match named.len() {
        0 => return Ok(HashMap::new()),
        1 => named.into_iter().next(),
        _ => None,
    };
    let policies: HashMap<Uuid, TripPolicySummary> = read(tx, only)
        .await?
        .into_iter()
        .map(|policy| (policy.id, policy))
        .collect();
    Ok(placed
        .into_iter()
        .filter_map(|(employee, policy)| Some((employee, policies.get(&policy)?.clone())))
        .collect())
}

/// The employees of a policy, by employee number.
async fn employees_of(tx: &mut TenantTx, id: Uuid) -> Result<Vec<TripPolicyEmployee>, AppError> {
    let ids: Vec<Uuid> = sqlx::query_scalar(
        "SELECT employee_id FROM payroll_trip_policy_employees WHERE tenant_id = $1 AND policy_id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the employees of a trip policy"))?;
    let active: HashSet<Uuid> = people::directory::employee_facts_of(tx, &ids)
        .await?
        .into_iter()
        .filter(|facts| facts.active)
        .map(|facts| facts.id)
        .collect();
    let employees = people::insights::employee_refs(tx, &ids).await?;
    Ok(employees
        .into_iter()
        .map(|employee| TripPolicyEmployee {
            active: active.contains(&employee.id),
            employee,
        })
        .collect())
}

fn destination(row: &sqlx::postgres::PgRow) -> Result<(Uuid, TripDestination), sqlx::Error> {
    let (accommodation, transport, food): (i64, i64, i64) = (
        row.try_get("accommodation")?,
        row.try_get("transport")?,
        row.try_get("food")?,
    );
    let place = TripDestination {
        city_id: row.try_get("city_id")?,
        city_name: row.try_get("name")?,
        travel_days: row.try_get("travel_days")?,
        accommodation: Money::from_halalas(accommodation),
        transport: Money::from_halalas(transport),
        food: Money::from_halalas(food),
        total: total(accommodation, transport, food),
    };
    Ok((row.try_get("policy_id")?, place))
}

async fn one(tx: &mut TenantTx, id: Uuid) -> Result<TripPolicy, AppError> {
    let head = read(tx, Some(id)).await?.pop();
    let head = head.ok_or_else(AppError::not_found)?;
    Ok(TripPolicy {
        employees: employees_of(tx, id).await?,
        id: head.id,
        name: head.name,
        stay_basis: head.stay_basis,
        version: head.version,
        destinations: head.destinations,
    })
}

/// Needs `payroll.run.read`.
pub async fn list(module: &Payroll, caller: &Caller<'_>) -> Result<TripPolicyList, AppError> {
    let mut tx = begin_read(module, caller).await?;
    let may_change = may_change_allowances(&mut tx, caller).await?;
    let items = read(&mut tx, None).await?;
    tx.commit().await?;
    Ok(TripPolicyList { items, may_change })
}

/// Needs `payroll.run.read`. 404 unknown policy.
pub async fn get(module: &Payroll, caller: &Caller<'_>, id: Uuid) -> Result<TripPolicy, AppError> {
    let mut tx = begin_read(module, caller).await?;
    let policy = one(&mut tx, id).await?;
    tx.commit().await?;
    Ok(policy)
}

/// Needs `payroll.run.read`.
pub async fn cities(module: &Payroll, caller: &Caller<'_>) -> Result<TripCityList, AppError> {
    let mut tx = begin_read(module, caller).await?;
    let rows: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT id, name FROM payroll_trip_cities WHERE tenant_id = $1 ORDER BY name_key, id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("read the trip cities"))?;
    tx.commit().await?;
    let items = rows
        .into_iter()
        .map(|(id, name)| TripCity { id, name })
        .collect();
    Ok(TripCityList { items })
}

/// Who can be chosen: the active employees, and those the policy has already. Whoever has another trip policy is in the list
/// with its name. Needs `payroll.component.manage`; the filters `work_location_id` and `grade_id` and what they can be also need
/// `people.employee.read` (403, and null in the options). 404 unknown `policy_id`; 400 `q` TOO_LONG, `cursor` INVALID_VALUE (the
/// list changed: begin again).
pub async fn candidates(
    module: &Payroll,
    caller: &Caller<'_>,
    filter: &TripCandidateFilter,
    page: &PageRequest,
) -> Result<TripCandidatePage, AppError> {
    let wanted = needle(filter.q.as_deref())?;
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, COMPONENT_MANAGE).await?;
    let reads_people = if filter.work_location_id.is_some() || filter.grade_id.is_some() {
        caller.require(&mut tx, people::EMPLOYEE_READ).await?;
        true
    } else {
        holds(&mut tx, caller, people::EMPLOYEE_READ).await?
    };
    let own = match filter.policy_id {
        Some(id) => one(&mut tx, id).await?.employees,
        None => Vec::new(),
    };
    let own: Vec<Uuid> = own.iter().map(|one| one.employee.id).collect();
    let mut people = people::placements::placements(&mut tx, &own).await?;
    let taken = held(&mut tx, filter.policy_id).await?;
    tx.commit().await?;

    let options = options_of(&people, reads_people);
    people.retain(|person| {
        let name = &person.employee;
        fits(person, filter)
            && matches(
                wanted.as_deref(),
                [&name.employee_code, &name.full_name_ar, &name.full_name_en],
            )
    });
    let total = i64::try_from(people.len()).unwrap_or(i64::MAX);
    let (people, page) = page_of(people, page, |person| person.employee.id)?;
    let items = people
        .into_iter()
        .map(|person| {
            let title = person.position.map(|one| (one.name_ar, one.name_en));
            let (job_title_ar, job_title_en) = title.unzip();
            TripCandidate {
                other_policy: taken.get(&person.employee.id).cloned(),
                employee: person.employee,
                active: person.active,
                job_title_ar,
                job_title_en,
            }
        })
        .collect();
    Ok(TripCandidatePage {
        total,
        items,
        options,
        page,
    })
}

/// Who has a trip policy other than `own`, and which.
async fn held(
    tx: &mut TenantTx,
    own: Option<Uuid>,
) -> Result<HashMap<Uuid, TripPolicyRef>, AppError> {
    let rows: Vec<(Uuid, Uuid, String)> = sqlx::query_as(
        "SELECT m.employee_id, p.id, p.name FROM payroll_trip_policy_employees m \
         JOIN payroll_trip_policies p ON p.tenant_id = m.tenant_id AND p.id = m.policy_id \
         WHERE m.tenant_id = $1 AND p.id IS DISTINCT FROM $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(own)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read who has a trip policy"))?;
    Ok(rows
        .into_iter()
        .map(|(employee, id, name)| (employee, TripPolicyRef { id, name }))
        .collect())
}

fn fits(person: &Placement, filter: &TripCandidateFilter) -> bool {
    [
        (filter.work_location_id, &person.work_location),
        (filter.org_unit_id, &person.org_unit),
        (filter.grade_id, &person.grade),
        (filter.position_id, &person.position),
        (filter.legal_entity_id, &person.legal_entity),
    ]
    .into_iter()
    .all(|(wanted, has)| wanted.is_none() || wanted == has.as_ref().map(|one| one.id))
}

fn options_of(people: &[Placement], reads_people: bool) -> TripCandidateOptions {
    let of = |has: fn(&Placement) -> &Option<Named>| {
        let found: HashMap<Uuid, &Named> = people
            .iter()
            .filter_map(|person| has(person).as_ref())
            .map(|one| (one.id, one))
            .collect();
        let mut options: Vec<TripFilterOption> = found
            .into_values()
            .map(|one| TripFilterOption {
                id: one.id,
                name_ar: one.name_ar.clone(),
                name_en: one.name_en.clone(),
            })
            .collect();
        options.sort_by(|a, b| (&a.name_ar, a.id).cmp(&(&b.name_ar, b.id)));
        options
    };
    TripCandidateOptions {
        work_locations: reads_people.then(|| of(|person| &person.work_location)),
        org_units: of(|person| &person.org_unit),
        grades: reads_people.then(|| of(|person| &person.grade)),
        positions: of(|person| &person.position),
        legal_entities: of(|person| &person.legal_entity),
    }
}

// --- changing ------------------------------------------------------------------------------------------------------------

/// One change of the trip policies and cities of a company at a time: no name is given twice, and nobody gets two policies.
async fn begin_change(module: &Payroll, caller: &Caller<'_>) -> Result<TenantTx, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, COMPONENT_MANAGE).await?;
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended('payroll.trip_policies:' || $1::text, 0))",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .execute(&mut *tx)
    .await
    .map_err(query_failed("lock the trip policies"))?;
    Ok(tx)
}

/// The policy as it stands. 404 unknown; 409 when it is not the version the caller read.
async fn hold(tx: &mut TenantTx, id: Uuid, expected_version: i32) -> Result<TripPolicy, AppError> {
    let policy = one(tx, id).await?;
    if policy.version != expected_version {
        return Err(conflict(
            "Somebody changed this trip policy since you read it. Read it again.",
            "expected_version",
            STALE_VERSION,
        ));
    }
    Ok(policy)
}

/// What the other rows of the company say about `wanted`. `own` = the policy that is changed: what it has already is not
/// judged again.
async fn check(
    tx: &mut TenantTx,
    wanted: &Wanted,
    own: Option<&TripPolicy>,
) -> Result<(), AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let own_id = own.map(|policy| policy.id);
    let taken: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM payroll_trip_policies \
         WHERE tenant_id = $1 AND name_key = $2 AND id IS DISTINCT FROM $3)",
    )
    .bind(tenant)
    .bind(match_key(&wanted.name))
    .bind(own_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("look for the name of a trip policy"))?;
    if taken {
        return Err(conflict(
            "Another trip policy has this name.",
            "name",
            "NAME_TAKEN",
        ));
    }

    let asked: Vec<Uuid> = wanted.destinations.iter().map(|one| one.city_id).collect();
    let known: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM payroll_trip_cities WHERE tenant_id = $1 AND id = ANY($2)",
    )
    .bind(tenant)
    .bind(&asked)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("look for trip cities"))?;
    let mut problems: Vec<_> = (0..)
        .zip(&asked)
        .filter(|(_, city)| !known.contains(city))
        .map(|(n, _): (usize, _)| field_error(format!("destinations[{n}].city_id"), "NOT_FOUND"))
        .collect();

    let before: HashSet<Uuid> = own
        .map(|policy| policy.employees.iter().map(|one| one.employee.id).collect())
        .unwrap_or_default();
    let new: Vec<(usize, Uuid)> = (0..)
        .zip(wanted.employees.iter().copied())
        .filter(|(_, id)| !before.contains(id))
        .collect();
    let ids: Vec<Uuid> = new.iter().map(|(_, id)| *id).collect();
    let active: HashSet<Uuid> = people::directory::employee_facts_of(tx, &ids)
        .await?
        .into_iter()
        .filter(|facts| facts.active)
        .map(|facts| facts.id)
        .collect();
    problems.extend(
        new.iter()
            .filter(|(_, id)| !active.contains(id))
            .map(|(n, _)| field_error(format!("employee_ids[{n}]"), "NOT_FOUND")),
    );
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }

    let held = held(tx, own_id).await?;
    let details: Vec<_> = new
        .iter()
        .filter(|(_, id)| held.contains_key(id))
        .map(|(n, _)| field_error(format!("employee_ids[{n}]"), IN_OTHER_POLICY))
        .collect();
    if details.is_empty() {
        return Ok(());
    }
    Err(AppError {
        code: ErrorCode::Conflict,
        message: "These employees have another trip policy. Take them out of it first.".to_owned(),
        details,
    })
}

/// Writes the destinations and the employees in place of those of before.
async fn write_parts(tx: &mut TenantTx, id: Uuid, wanted: &Wanted) -> Result<(), AppError> {
    clear_parts(tx, id, &wanted.employees).await?;
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let of = |amount: fn(&TripDestinationInput) -> Money| -> Vec<i64> {
        wanted
            .destinations
            .iter()
            .map(|one| amount(one).halalas())
            .collect()
    };
    let cities: Vec<Uuid> = wanted.destinations.iter().map(|one| one.city_id).collect();
    let days: Vec<i32> = wanted
        .destinations
        .iter()
        .map(|one| one.travel_days)
        .collect();
    sqlx::query(
        "INSERT INTO payroll_trip_policy_destinations \
         (tenant_id, policy_id, city_id, position, travel_days, accommodation, transport, food) \
         SELECT $1, $2, n.city, n.position, n.days, n.stay, n.transport, n.food \
         FROM unnest($3::uuid[], $4::int[], $5::bigint[], $6::bigint[], $7::bigint[]) WITH ORDINALITY \
              AS n(city, days, stay, transport, food, position)",
    )
    .bind(tenant)
    .bind(id)
    .bind(&cities)
    .bind(&days)
    .bind(of(|one| one.accommodation))
    .bind(of(|one| one.transport))
    .bind(of(|one| one.food))
    .execute(&mut **tx)
    .await
    .map_err(query_failed("save the destinations of a trip policy"))?;
    sqlx::query(
        "INSERT INTO payroll_trip_policy_employees (tenant_id, policy_id, employee_id) \
         SELECT $1, $2, n.id FROM unnest($3::uuid[]) AS n(id) \
         WHERE NOT EXISTS (SELECT 1 FROM payroll_trip_policy_employees m \
                           WHERE m.tenant_id = $1 AND m.policy_id = $2 AND m.employee_id = n.id)",
    )
    .bind(tenant)
    .bind(id)
    .bind(&wanted.employees)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("save the employees of a trip policy"))?;
    Ok(())
}

/// Removes every destination, and every employee but those of `keep`.
async fn clear_parts(tx: &mut TenantTx, id: Uuid, keep: &[Uuid]) -> Result<(), AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    sqlx::query(
        "DELETE FROM payroll_trip_policy_destinations WHERE tenant_id = $1 AND policy_id = $2",
    )
    .bind(tenant)
    .bind(id)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("remove the destinations of a trip policy"))?;
    sqlx::query(
        "DELETE FROM payroll_trip_policy_employees \
         WHERE tenant_id = $1 AND policy_id = $2 AND NOT (employee_id = ANY($3))",
    )
    .bind(tenant)
    .bind(id)
    .bind(keep)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("remove employees of a trip policy"))?;
    Ok(())
}

/// Needs `payroll.component.manage`. 400 `name` REQUIRED, TOO_LONG, INVALID_VALUE; `destinations`, `employee_ids` TOO_MANY;
/// `destinations[n].<field>` DUPLICATE, NOT_FOUND, OUT_OF_RANGE; `employee_ids[n]` DUPLICATE, NOT_FOUND (no active employee of
/// the company). 409 `name` NAME_TAKEN; `employee_ids[n]` [`IN_OTHER_POLICY`]. Audited.
pub async fn create(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &TripPolicyInput,
) -> Result<TripPolicy, AppError> {
    let mut tx = begin_change(module, caller).await?;
    let wanted = Wanted::checked(
        &input.name,
        input.stay_basis,
        &input.destinations,
        &input.employee_ids,
    )?;
    check(&mut tx, &wanted, None).await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO payroll_trip_policies (tenant_id, name, name_key, stay_basis) VALUES ($1, $2, $3, $4) \
         RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&wanted.name)
    .bind(match_key(&wanted.name))
    .bind(wanted.stay_basis.db_value())
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("insert a trip policy"))?;
    write_parts(&mut tx, id, &wanted).await?;
    let after = (
        "employee_ids",
        wanted.as_json(),
        wanted.employees.as_slice(),
    );
    let parts = audit_parts(None, Some(after));
    let what = (TRIP_POLICY_CREATED, ENTITY, id);
    record_parts(&mut tx, caller, meta, what, parts).await?;
    let policy = one(&mut tx, id).await?;
    tx.commit().await?;
    Ok(policy)
}

/// Replaces the whole policy. Needs `payroll.component.manage`. 404 unknown policy; 409 `expected_version` STALE_VERSION; else as
/// [`create`]. Somebody who left and has the policy may stay in it. Audited with the old and the new values and with who came and
/// went; the same again changes nothing.
pub async fn replace(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &TripPolicyUpdate,
) -> Result<TripPolicy, AppError> {
    let mut tx = begin_change(module, caller).await?;
    let wanted = Wanted::checked(
        &input.name,
        input.stay_basis,
        &input.destinations,
        &input.employee_ids,
    )?;
    let policy = hold(&mut tx, id, input.expected_version).await?;
    let before = Wanted::of(&policy);
    if wanted.same_as(&before) {
        tx.commit().await?;
        return Ok(policy);
    }
    check(&mut tx, &wanted, Some(&policy)).await?;
    sqlx::query(
        "UPDATE payroll_trip_policies SET name = $3, name_key = $4, stay_basis = $5, version = version + 1 \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(&wanted.name)
    .bind(match_key(&wanted.name))
    .bind(wanted.stay_basis.db_value())
    .execute(&mut *tx)
    .await
    .map_err(query_failed("save a trip policy"))?;
    write_parts(&mut tx, id, &wanted).await?;
    let without = |some: &Wanted, others: &Wanted| -> Vec<Uuid> {
        let others: HashSet<Uuid> = others.employees.iter().copied().collect();
        let left = some.employees.iter().filter(|id| !others.contains(id));
        left.copied().collect()
    };
    let (removed, added) = (without(&before, &wanted), without(&wanted, &before));
    let parts = audit_parts(
        Some(("employees_removed", before.as_json(), &removed)),
        Some(("employees_added", wanted.as_json(), &added)),
    );
    let what = (TRIP_POLICY_UPDATED, ENTITY, id);
    record_parts(&mut tx, caller, meta, what, parts).await?;
    let policy = one(&mut tx, id).await?;
    tx.commit().await?;
    Ok(policy)
}

/// Needs `payroll.component.manage`. 404 unknown policy; 409 `expected_version` STALE_VERSION. Its employees are free for another
/// policy; the cities stay. Audited with everything it had.
pub async fn delete(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    expected_version: i32,
) -> Result<(), AppError> {
    let mut tx = begin_change(module, caller).await?;
    let policy = hold(&mut tx, id, expected_version).await?;
    clear_parts(&mut tx, id, &[]).await?;
    sqlx::query("DELETE FROM payroll_trip_policies WHERE tenant_id = $1 AND id = $2")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("delete a trip policy"))?;
    let gone = Wanted::of(&policy);
    let before = ("employee_ids", gone.as_json(), gone.employees.as_slice());
    let parts = audit_parts(Some(before), None);
    let what = (TRIP_POLICY_DELETED, ENTITY, id);
    record_parts(&mut tx, caller, meta, what, parts).await?;
    tx.commit().await?;
    Ok(())
}

/// Needs `payroll.component.manage`. 400 `name` REQUIRED, TOO_LONG, INVALID_VALUE; 409 `name` NAME_TAKEN. Audited.
pub async fn add_city(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &TripCityInput,
) -> Result<TripCity, AppError> {
    let mut tx = begin_change(module, caller).await?;
    let (name, problem) = checked_name(&input.name);
    if let Some(code) = problem {
        return Err(invalid("name", code));
    }
    let id: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO payroll_trip_cities (tenant_id, name, name_key) VALUES ($1, $2, $3) \
         ON CONFLICT (tenant_id, name_key) DO NOTHING RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&name)
    .bind(match_key(&name))
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("insert a trip city"))?;
    let Some(id) = id else {
        return Err(conflict(
            "The company has this city already.",
            "name",
            "NAME_TAKEN",
        ));
    };
    let change = (TRIP_CITY_CREATED, None, Some(json!({"name": name})));
    record(&mut tx, caller, meta, ("payroll_trip_city", id), change).await?;
    tx.commit().await?;
    Ok(TripCity { id, name })
}

/// One side of a change: the name of its list of employees, the policy, and the employees.
pub(crate) type Side<'a> = (&'static str, Value, &'a [Uuid]);

/// The audit rows of one change: the policy with the first [`AUDITED_PEOPLE`] employees of each side, then rows with only the
/// next ones, as `part` 2, 3 and so on.
pub(crate) fn audit_parts(
    before: Option<Side<'_>>,
    after: Option<Side<'_>>,
) -> Vec<(Option<Value>, Option<Value>)> {
    let parts = [&before, &after]
        .into_iter()
        .flatten()
        .map(|(_, _, people)| people.len().div_ceil(AUDITED_PEOPLE))
        .max()
        .unwrap_or(0)
        .max(1);
    let side = |side: &Option<Side<'_>>, n: usize| -> Option<Value> {
        let (list, policy, people) = side.as_ref()?;
        let some = people.chunks(AUDITED_PEOPLE).nth(n).unwrap_or_default();
        let mut value = match n {
            0 => policy.clone(),
            _ if some.is_empty() => return None,
            _ => json!({}),
        };
        value[*list] = json!(some);
        Some(value)
    };
    (0..parts)
        .map(|n| {
            let (mut before, mut after) = (side(&before, n), side(&after, n));
            // On one side only: the audit drops what is the same on both.
            if let Some(value) = after.as_mut().or(before.as_mut()).filter(|_| n > 0) {
                value["part"] = json!(n + 1);
            }
            (before, after)
        })
        .collect()
}

pub(crate) async fn record_parts(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    (action, entity_type, id): (Action, &'static str, Uuid),
    parts: Vec<(Option<Value>, Option<Value>)>,
) -> Result<(), AppError> {
    for (before, after) in parts {
        let change = (action, before, after);
        record(tx, caller, meta, (entity_type, id), change).await?;
    }
    Ok(())
}

async fn record(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    (entity_type, id): (&'static str, Uuid),
    (action, before, after): (Action, Option<Value>, Option<Value>),
) -> Result<(), AppError> {
    audit::record(
        tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action,
            entity_type,
            entity_id: Some(id),
            before,
            after,
        },
    )
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(city: u128, travel_days: i32, amounts: [i64; 3]) -> TripDestinationInput {
        let [accommodation, transport, food] = amounts.map(Money::from_halalas);
        TripDestinationInput {
            city_id: Uuid::from_u128(city),
            travel_days,
            accommodation,
            transport,
            food,
        }
    }

    fn checked(
        name: &str,
        destinations: &[TripDestinationInput],
        employees: &[u128],
    ) -> Result<Wanted, Vec<(String, String)>> {
        let employees: Vec<Uuid> = employees.iter().copied().map(Uuid::from_u128).collect();
        Wanted::checked(name, TripStayBasis::PerDay, destinations, &employees).map_err(|error| {
            let details = error.details.into_iter();
            details.map(|one| (one.field, one.code)).collect()
        })
    }

    #[test]
    fn the_way_to_count_is_stored_as_it_is_sent() {
        for basis in [TripStayBasis::PerDay, TripStayBasis::PerNight] {
            assert_eq!(json!(basis), basis.db_value());
            assert_eq!(TripStayBasis::from_db(basis.db_value()).unwrap(), basis);
        }
        assert!(TripStayBasis::from_db("PER_HOUR").is_err());
    }

    #[test]
    fn every_problem_is_named_at_its_place() {
        let all = checked(
            "Gulf",
            &[
                place(1, 0, [0, 0, 0]),
                place(2, 365, [1_000_000_000, 1, 2]),
                place(1, -1, [-1, 1_000_000_001, 5]),
            ],
            &[7, 8, 7],
        );
        let named = |field: &str, code: &str| (field.to_owned(), code.to_owned());
        assert_eq!(
            all.unwrap_err(),
            [
                named("destinations[2].city_id", "DUPLICATE"),
                named("destinations[2].travel_days", "OUT_OF_RANGE"),
                named("destinations[2].accommodation", "OUT_OF_RANGE"),
                named("destinations[2].transport", "OUT_OF_RANGE"),
                named("employee_ids[2]", "DUPLICATE"),
            ]
        );
        for (name, code) in [
            ("  ", "REQUIRED"),
            ("--", "INVALID_VALUE"),
            (&"x".repeat(101), "TOO_LONG"),
        ] {
            assert_eq!(checked(name, &[], &[]).unwrap_err(), [named("name", code)]);
        }
        assert_eq!(
            checked("  Gulf   trips ", &[], &[]).unwrap().name,
            "Gulf trips"
        );
    }

    /// The largest policy the contract allows, on both sides, in audit rows of at most 65,536 bytes (migration 0010).
    #[test]
    fn the_largest_policy_fits_into_its_audit_rows() {
        let places: Vec<_> = (0..MAX_DESTINATIONS as u128)
            .map(|n| place(u128::MAX - n, MAX_TRAVEL_DAYS, [MAX_AMOUNT; 3]))
            .collect();
        let people: Vec<u128> = (0..MAX_EMPLOYEES as u128).map(|n| u128::MAX - n).collect();
        let policy = checked(&"\u{1F30D}a".repeat(MAX_NAME / 2), &places, &people).unwrap();
        let few = &policy.employees[..1];
        let parts = audit_parts(
            Some(("employees_removed", policy.as_json(), &policy.employees)),
            Some(("employees_added", policy.as_json(), few)),
        );
        assert_eq!(parts.len(), MAX_EMPLOYEES / AUDITED_PEOPLE);
        let mut removed = 0;
        for (before, after) in &parts {
            for value in [before, after].into_iter().flatten() {
                // PostgreSQL writes a space after each comma and colon.
                let text = value.to_string();
                let spaces = text.matches([',', ':']).count();
                assert!(
                    text.len() + spaces <= 65_536,
                    "{} bytes",
                    text.len() + spaces
                );
            }
            let some = before.as_ref().unwrap()["employees_removed"].as_array();
            removed += some.unwrap().len();
        }
        assert_eq!(removed, MAX_EMPLOYEES);
        assert_eq!(parts[0].1.as_ref().unwrap()["employee_count"], 10_000);
        assert!(parts[1..].iter().all(|(_, after)| after.is_none()));
        assert_eq!(parts[1].0.as_ref().unwrap()["part"], 2);
        // With more on both sides the number stands on one, or the audit would drop it as unchanged.
        let both = audit_parts(
            Some(("employees_removed", policy.as_json(), &policy.employees)),
            Some(("employees_added", policy.as_json(), &policy.employees)),
        );
        assert!(both[1].0.as_ref().unwrap().get("part").is_none());
        assert_eq!(both[1].1.as_ref().unwrap()["part"], 2);
        // Without employees there is still a row.
        let empty = checked("A", &[], &[]).unwrap();
        let parts = audit_parts(None, Some(("employee_ids", empty.as_json(), &[])));
        assert_eq!(parts.len(), 1);
    }

    #[test]
    fn the_order_counts_for_destinations_only() {
        let (one, two) = (place(1, 1, [1, 1, 1]), place(2, 1, [1, 1, 1]));
        let policy = checked("A", &[one, two], &[1, 2]).unwrap();
        assert!(policy.same_as(&checked("A", &[one, two], &[2, 1]).unwrap()));
        assert!(!policy.same_as(&checked("A", &[two, one], &[1, 2]).unwrap()));
        assert!(!policy.same_as(&checked("A", &[one, two], &[1]).unwrap()));
    }
}
