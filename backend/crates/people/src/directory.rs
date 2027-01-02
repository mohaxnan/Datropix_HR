//! What other modules may know about an employee (T-0118), read inside the caller's tenant
//! transaction — modules never query the people tables themselves (module-boundaries rule 2):
//! - [`PeopleDirectory`] implements the approvals [`OrgDirectory`] port: a request's subject is an
//!   EMPLOYEE (`subject_ref` = employee id), the manager chain is the chain of managers' own users.
//!   A `subject_ref` that is not an employee keeps the old meaning (a membership), so requests made
//!   before the people module still work;
//! - [`employee_facts`], [`employee_of_membership`], [`active_employees`] for the leave module;
//!   [`employees_by_code`], [`employee_codes`], [`employees_employed_between`] for attendance;
//! - [`link_user`]: links an employee to his own user in this company (self-service, approvals).

use std::collections::HashMap;

use access::Subject;
use approvals::condition::Facts;
use approvals::org::{AudienceCandidate, HeadOf, MembershipDirectory, OrgDirectory, OrgFuture};
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::NaiveDate;
use db::TenantTx;
use kernel::AppError;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::common::{query_failed, write_failed};
use crate::pay_changes::{join_pay_on, pay_total};
use crate::{Ctx, EMPLOYEE_WRITE};

pub const EMPLOYEE_LINK_USER: Action = Action::new("people.employee.link_user");
/// The manager chain is followed at most this deep (a cycle cannot loop forever).
const MAX_MANAGER_DEPTH: i32 = 10;

/// The facts of one employee other modules work with (no names, no identity numbers).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmployeeFacts {
    pub id: Uuid,
    pub membership_id: Option<Uuid>,
    pub legal_entity_id: Uuid,
    pub org_unit_id: Option<Uuid>,
    pub manager_id: Option<Uuid>,
    pub active: bool,
    pub hire_date: NaiveDate,
    pub end_date: Option<NaiveDate>,
    /// `MALE` / `FEMALE` (leave types restricted by gender).
    pub gender: String,
}

/// `None` = no such employee in this tenant.
pub async fn employee_facts(
    tx: &mut TenantTx,
    employee_id: Uuid,
) -> Result<Option<EmployeeFacts>, AppError> {
    let row = sqlx::query(
        "SELECT id, membership_id, legal_entity_id, org_unit_id, manager_id, status, hire_date, end_date, gender \
         FROM employees WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read employee facts"))?;
    row.as_ref()
        .map(to_facts)
        .transpose()
        .map_err(query_failed("decode employee facts"))
}

/// [`employee_facts`] of many employees in one statement (T-0156); unknown ids are missing.
pub async fn employee_facts_of(
    tx: &mut TenantTx,
    employee_ids: &[Uuid],
) -> Result<Vec<EmployeeFacts>, AppError> {
    let rows = sqlx::query(
        "SELECT id, membership_id, legal_entity_id, org_unit_id, manager_id, status, hire_date, end_date, gender \
         FROM employees WHERE tenant_id = $1 AND id = ANY($2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read employee facts"))?;
    rows.iter()
        .map(to_facts)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode employee facts"))
}

/// [`employee_facts_of`], and nobody changes these people until the transaction ends (T-0149): a
/// change that already runs (a move to another legal entity) is waited for and then seen.
pub async fn hold_facts_of(
    tx: &mut TenantTx,
    employee_ids: &[Uuid],
) -> Result<Vec<EmployeeFacts>, AppError> {
    let rows = sqlx::query(
        "SELECT id, membership_id, legal_entity_id, org_unit_id, manager_id, status, hire_date, end_date, gender \
         FROM employees WHERE tenant_id = $1 AND id = ANY($2) ORDER BY id FOR SHARE",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("hold employee facts"))?;
    rows.iter()
        .map(to_facts)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode employee facts"))
}

/// The facts of several employees (loans list / summary, T-0154); unknown ids are missing. When
/// `legal_entity_id` / `org_unit_id` are given, only employees of that entity / unit are returned
/// and `ids` may be empty (= every employee of the tenant).
pub async fn facts_of(
    tx: &mut TenantTx,
    ids: Option<&[Uuid]>,
    legal_entity_id: Option<Uuid>,
    org_unit_id: Option<Uuid>,
) -> Result<std::collections::HashMap<Uuid, EmployeeFacts>, AppError> {
    let rows = sqlx::query(
        "SELECT id, membership_id, legal_entity_id, org_unit_id, manager_id, status, hire_date, end_date, gender \
         FROM employees WHERE tenant_id = $1 AND ($2::uuid[] IS NULL OR id = ANY($2)) \
           AND ($3::uuid IS NULL OR legal_entity_id = $3) AND ($4::uuid IS NULL OR org_unit_id = $4)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(ids)
    .bind(legal_entity_id)
    .bind(org_unit_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read employee facts"))?;
    rows.iter()
        .map(|row| to_facts(row).map(|facts| (facts.id, facts)))
        .collect::<Result<_, _>>()
        .map_err(query_failed("decode employee facts"))
}

/// The contract covering `on` (latest start first): its monthly wage (basic + housing + other,
/// halalas) and probation end. `None` without a contract (loan policy, T-0154).
pub async fn contract_terms_on(
    tx: &mut TenantTx,
    employee_id: Uuid,
    on: NaiveDate,
) -> Result<Option<(i64, Option<NaiveDate>)>, AppError> {
    let row: Option<(i64, Option<NaiveDate>)> = sqlx::query_as(concat!(
        "SELECT ",
        pay_total!("c", "pay"),
        ", c.probation_end_date FROM contracts c ",
        join_pay_on!("c.tenant_id", "c.id", "$3", "pay"),
        " WHERE c.tenant_id = $1 AND c.employee_id = $2 AND c.start_date <= $3 \
           AND (c.end_date IS NULL OR c.end_date >= $3) \
         ORDER BY c.start_date DESC, c.created_at DESC LIMIT 1"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(on)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read contract terms"))?;
    Ok(row)
}

/// The basic wage alone of the contract [`contract_terms_on`] reads; `None` without a contract that day (T-0279 S4).
pub async fn basic_wage_on(
    tx: &mut TenantTx,
    employee_id: Uuid,
    on: NaiveDate,
) -> Result<Option<i64>, AppError> {
    sqlx::query_scalar(concat!(
        "SELECT COALESCE(pay.basic_salary, c.basic_salary) FROM contracts c ",
        join_pay_on!("c.tenant_id", "c.id", "$3", "pay"),
        " WHERE c.tenant_id = $1 AND c.employee_id = $2 AND c.start_date <= $3 \
           AND (c.end_date IS NULL OR c.end_date >= $3) \
         ORDER BY c.start_date DESC, c.created_at DESC LIMIT 1"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(on)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read basic wage"))
}

/// The monthly contract wage (basic + housing + other) of many employees on `on`, as [`contract_terms_on`]
/// reads it for one; an employee without a contract that day is missing (T-0228).
pub async fn monthly_wages_on(
    tx: &mut TenantTx,
    employee_ids: &[Uuid],
    on: NaiveDate,
) -> Result<std::collections::HashMap<Uuid, i64>, AppError> {
    let rows: Vec<(Uuid, i64)> = sqlx::query_as(concat!(
        "SELECT DISTINCT ON (c.employee_id) c.employee_id, ",
        pay_total!("c", "pay"),
        " FROM contracts c ",
        join_pay_on!("c.tenant_id", "c.id", "$3", "pay"),
        " WHERE c.tenant_id = $1 AND c.employee_id = ANY($2) AND c.start_date <= $3 \
           AND (c.end_date IS NULL OR c.end_date >= $3) \
         ORDER BY c.employee_id, c.start_date DESC, c.created_at DESC"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_ids)
    .bind(on)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read contract wages"))?;
    Ok(rows.into_iter().collect())
}

/// Every ACTIVE employee of the tenant, oldest hire first (demo seed, batch jobs).
pub async fn active_employees(tx: &mut TenantTx) -> Result<Vec<EmployeeFacts>, AppError> {
    let rows = sqlx::query(
        "SELECT id, membership_id, legal_entity_id, org_unit_id, manager_id, status, hire_date, end_date, gender \
         FROM employees WHERE tenant_id = $1 AND status = 'ACTIVE' ORDER BY hire_date, employee_code",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list active employees"))?;
    rows.iter()
        .map(to_facts)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode employee facts"))
}

/// How many ACTIVE employees each nationality has, by code (ticket costs, T-0282).
pub async fn active_by_nationality(tx: &mut TenantTx) -> Result<Vec<(String, i64)>, AppError> {
    sqlx::query_as(
        "SELECT nationality, count(*) FROM employees WHERE tenant_id = $1 AND status = 'ACTIVE' \
         GROUP BY nationality ORDER BY nationality",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("count employees by nationality"))
}

/// The nationality code of each of these employees (flight tickets, T-0297); unknown ids are missing from the map.
pub async fn nationalities_of(
    tx: &mut TenantTx,
    ids: &[Uuid],
) -> Result<std::collections::HashMap<Uuid, String>, AppError> {
    let rows: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT id, nationality FROM employees WHERE tenant_id = $1 AND id = ANY($2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read nationalities"))?;
    Ok(rows.into_iter().collect())
}

/// The ids of the employees with these codes (attendance file import, T-0120); unknown codes are
/// missing from the map.
pub async fn employees_by_code(
    tx: &mut TenantTx,
    codes: &[String],
) -> Result<std::collections::HashMap<String, Uuid>, AppError> {
    let rows: Vec<(String, Uuid)> = sqlx::query_as(
        "SELECT employee_code, id FROM employees WHERE tenant_id = $1 AND employee_code = ANY($2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(codes)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("find employees by code"))?;
    Ok(rows.into_iter().collect())
}

/// The codes of these employees (demo seed, reports).
pub async fn employee_codes(
    tx: &mut TenantTx,
    ids: &[Uuid],
) -> Result<std::collections::HashMap<Uuid, String>, AppError> {
    let rows: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT id, employee_code FROM employees WHERE tenant_id = $1 AND id = ANY($2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read employee codes"))?;
    Ok(rows.into_iter().collect())
}

/// Every employee employed at some point in `from..=to` (hire date on or before `to`, no end date
/// or one on or after `from`), whatever the status, oldest hire first (attendance summary).
pub async fn employees_employed_between(
    tx: &mut TenantTx,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<EmployeeFacts>, AppError> {
    let rows = sqlx::query(
        "SELECT id, membership_id, legal_entity_id, org_unit_id, manager_id, status, hire_date, end_date, gender \
         FROM employees WHERE tenant_id = $1 AND hire_date <= $3 AND (end_date IS NULL OR end_date >= $2) \
         AND (status = 'ACTIVE' OR end_date IS NOT NULL) ORDER BY hire_date, employee_code",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(from)
    .bind(to)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list employees employed between"))?;
    rows.iter()
        .map(to_facts)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode employee facts"))
}

/// The employee linked to `membership_id`, if any.
pub async fn employee_of_membership(
    tx: &mut TenantTx,
    membership_id: Uuid,
) -> Result<Option<Uuid>, AppError> {
    sqlx::query_scalar("SELECT id FROM employees WHERE tenant_id = $1 AND membership_id = $2")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(membership_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(query_failed("find employee of membership"))
}

/// The users (memberships) of these employees: employee id → membership id. Employees without a
/// user are missing (payslip / letter / custody notifications, T-0130).
pub async fn memberships_of(
    tx: &mut TenantTx,
    employee_ids: &[Uuid],
) -> Result<std::collections::HashMap<Uuid, Uuid>, AppError> {
    let rows: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT id, membership_id FROM employees \
         WHERE tenant_id = $1 AND id = ANY($2) AND membership_id IS NOT NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read employee users"))?;
    Ok(rows.into_iter().collect())
}

/// BANK_ACCOUNT_CHANGED (T-0130 D6): the employee's IBAN changed. Told to the holders of the HR
/// alert permission covering him and to the employee himself (the account owner learns of every
/// change), never to `actor` who made it. The value is never part of the notification.
pub(crate) async fn notify_bank_change(
    tx: &mut TenantTx,
    employee_id: Uuid,
    actor: Uuid,
) -> Result<(), AppError> {
    let Some(subject) = subject_of_employee(tx, employee_id).await? else {
        return Ok(());
    };
    let hr = alerts::recipients::Holders::of(tx, alerts::HR_ALERT_RECEIVE).await?;
    let mut recipients = hr.covering(&subject);
    recipients.extend(subject.membership_id);
    recipients.retain(|membership| *membership != actor);
    let notice = alerts::Notice::new(
        alerts::NotificationKind::BankAccountChanged,
        alerts::EntityType::Employee,
        employee_id,
    )
    .about(Some(employee_id))
    // Every change is its own notification.
    .once_per(Uuid::now_v7().simple().to_string());
    alerts::notify(tx, &notice, &recipients).await?;
    Ok(())
}

/// The employee as the access crate scopes him: own user, legal entity, org unit + every unit
/// above it, the manager chain as users (direct manager first; the chain stops at the first
/// manager without a user, so level N always means the N-th manager).
pub async fn subject_of_employee(
    tx: &mut TenantTx,
    employee_id: Uuid,
) -> Result<Option<Subject>, AppError> {
    let Some(facts) = employee_facts(tx, employee_id).await? else {
        return Ok(None);
    };
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let org_units: Vec<Uuid> = match facts.org_unit_id {
        Some(unit) => sqlx::query_scalar(
            "WITH RECURSIVE up AS ( \
               SELECT id, parent_id, 1 AS depth FROM org_units WHERE tenant_id = $1 AND id = $2 \
               UNION ALL \
               SELECT o.id, o.parent_id, up.depth + 1 FROM org_units o JOIN up ON o.tenant_id = $1 AND o.id = up.parent_id \
               WHERE up.depth < 50) \
             SELECT id FROM up ORDER BY depth",
        )
        .bind(tenant)
        .bind(unit)
        .fetch_all(&mut **tx)
        .await
        .map_err(query_failed("read org unit chain"))?,
        None => Vec::new(),
    };
    let chain: Vec<Option<Uuid>> = sqlx::query_scalar(
        "WITH RECURSIVE chain AS ( \
           SELECT manager_id AS id, 1 AS depth FROM employees WHERE tenant_id = $1 AND id = $2 AND manager_id IS NOT NULL \
           UNION ALL \
           SELECT e.manager_id, chain.depth + 1 FROM chain JOIN employees e ON e.tenant_id = $1 AND e.id = chain.id \
           WHERE chain.depth < $3 AND e.manager_id IS NOT NULL) \
         SELECT e.membership_id FROM chain JOIN employees e ON e.tenant_id = $1 AND e.id = chain.id ORDER BY chain.depth",
    )
    .bind(tenant)
    .bind(employee_id)
    .bind(MAX_MANAGER_DEPTH)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read manager chain"))?;
    let managers = chain
        .into_iter()
        .map_while(|membership| membership)
        .collect();
    Ok(Some(Subject {
        membership_id: facts.membership_id,
        legal_entity_id: Some(facts.legal_entity_id),
        org_units,
        managers,
    }))
}

/// [`subject_of_employee`] of many employees in three statements (card T-0156: attendance called
/// it once per employee, three statements each). Same rules: the unit chain from the employee's
/// unit up (50 levels), the manager chain as users up to the first manager without one
/// ([`MAX_MANAGER_DEPTH`] levels). Unknown ids are missing from the map.
/// `directory_db.rs::batched_subjects_equal_the_per_employee_subject` compares both.
pub async fn subjects_of(
    tx: &mut TenantTx,
    employee_ids: &[Uuid],
) -> Result<std::collections::HashMap<Uuid, Subject>, AppError> {
    use std::collections::HashMap;

    let facts = employee_facts_of(tx, employee_ids).await?;
    if facts.is_empty() {
        return Ok(HashMap::new());
    }
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let units: Vec<Uuid> = facts.iter().filter_map(|f| f.org_unit_id).collect();
    let mut unit_chain: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
    if !units.is_empty() {
        let rows: Vec<(Uuid, Uuid)> = sqlx::query_as(
            "WITH RECURSIVE up AS ( \
               SELECT id AS start, id, parent_id, 1 AS depth FROM org_units WHERE tenant_id = $1 AND id = ANY($2) \
               UNION ALL \
               SELECT up.start, o.id, o.parent_id, up.depth + 1 FROM org_units o JOIN up ON o.tenant_id = $1 AND o.id = up.parent_id \
               WHERE up.depth < 50) \
             SELECT start, id FROM up ORDER BY start, depth",
        )
        .bind(tenant)
        .bind(&units)
        .fetch_all(&mut **tx)
        .await
        .map_err(query_failed("read org unit chains"))?;
        for (start, id) in rows {
            unit_chain.entry(start).or_default().push(id);
        }
    }
    let ids: Vec<Uuid> = facts.iter().map(|f| f.id).collect();
    let rows: Vec<(Uuid, Option<Uuid>)> = sqlx::query_as(
        "WITH RECURSIVE chain AS ( \
           SELECT id AS start, manager_id AS id, 1 AS depth FROM employees \
           WHERE tenant_id = $1 AND id = ANY($2) AND manager_id IS NOT NULL \
           UNION ALL \
           SELECT chain.start, e.manager_id, chain.depth + 1 FROM chain JOIN employees e ON e.tenant_id = $1 AND e.id = chain.id \
           WHERE chain.depth < $3 AND e.manager_id IS NOT NULL) \
         SELECT chain.start, e.membership_id FROM chain JOIN employees e ON e.tenant_id = $1 AND e.id = chain.id \
         ORDER BY chain.start, chain.depth",
    )
    .bind(tenant)
    .bind(&ids)
    .bind(MAX_MANAGER_DEPTH)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read manager chains"))?;
    let mut chains: HashMap<Uuid, Vec<Option<Uuid>>> = HashMap::new();
    for (start, membership) in rows {
        chains.entry(start).or_default().push(membership);
    }
    Ok(facts
        .into_iter()
        .map(|f| {
            let org_units = f
                .org_unit_id
                .and_then(|unit| unit_chain.get(&unit).cloned())
                .unwrap_or_default();
            let managers = chains
                .remove(&f.id)
                .unwrap_or_default()
                .into_iter()
                .map_while(|membership| membership)
                .collect();
            (
                f.id,
                Subject {
                    membership_id: f.membership_id,
                    legal_entity_id: Some(f.legal_entity_id),
                    org_units,
                    managers,
                },
            )
        })
        .collect())
}

fn to_facts(row: &sqlx::postgres::PgRow) -> Result<EmployeeFacts, sqlx::Error> {
    let status: String = row.try_get("status")?;
    Ok(EmployeeFacts {
        id: row.try_get("id")?,
        membership_id: row.try_get("membership_id")?,
        legal_entity_id: row.try_get("legal_entity_id")?,
        org_unit_id: row.try_get("org_unit_id")?,
        manager_id: row.try_get("manager_id")?,
        active: status == "ACTIVE",
        hire_date: row.try_get("hire_date")?,
        end_date: row.try_get("end_date")?,
        gender: row.try_get("gender")?,
    })
}

/// The approvals org directory backed by the people module.
#[derive(Debug, Clone, Copy, Default)]
pub struct PeopleDirectory;

/// The names port of the alerts module (T-0130): notifications store no names; the list reads them
/// live here.
impl alerts::EmployeeNames for PeopleDirectory {
    fn names<'a>(&'a self, tx: &'a mut TenantTx, ids: &'a [Uuid]) -> alerts::NamesFuture<'a> {
        Box::pin(async move {
            Ok(crate::insights::employee_refs(tx, ids)
                .await?
                .into_iter()
                .map(|employee| alerts::NotificationEmployee {
                    id: employee.id,
                    employee_code: employee.employee_code,
                    full_name_ar: employee.full_name_ar,
                    full_name_en: employee.full_name_en,
                })
                .collect())
        })
    }
}

impl OrgDirectory for PeopleDirectory {
    fn subject_of_membership<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        membership_id: Uuid,
    ) -> OrgFuture<'a, Option<Uuid>> {
        Box::pin(async move {
            match employee_of_membership(tx, membership_id).await? {
                Some(employee) => Ok(Some(employee)),
                None => {
                    MembershipDirectory
                        .subject_of_membership(tx, membership_id)
                        .await
                }
            }
        })
    }

    fn subject<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        subject_ref: Uuid,
    ) -> OrgFuture<'a, Option<Subject>> {
        Box::pin(async move {
            match subject_of_employee(tx, subject_ref).await? {
                Some(subject) => Ok(Some(subject)),
                None => MembershipDirectory.subject(tx, subject_ref).await,
            }
        })
    }

    fn head<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        of: HeadOf,
        subject_ref: Uuid,
        excluded: &'a [Uuid],
    ) -> OrgFuture<'a, Option<Uuid>> {
        Box::pin(crate::heads::approver_for(tx, of, subject_ref, excluded))
    }

    fn facts<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        subject_ref: Uuid,
        today: NaiveDate,
    ) -> OrgFuture<'a, Facts> {
        Box::pin(crate::groups::resolve::condition_facts(
            tx,
            subject_ref,
            today,
        ))
    }

    fn names<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        refs: &'a [Uuid],
    ) -> OrgFuture<'a, HashMap<Uuid, kernel::EmployeeRef>> {
        Box::pin(crate::insights::refs_by_employee_or_membership(tx, refs))
    }

    fn work_of<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        membership_id: Uuid,
    ) -> OrgFuture<'a, Option<approvals::org::RequesterWork>> {
        Box::pin(work_of(tx, membership_id))
    }

    fn subjects<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        refs: &'a [Uuid],
    ) -> OrgFuture<'a, HashMap<Uuid, Subject>> {
        Box::pin(async move {
            let mut found = subjects_of(tx, refs).await?;
            let others: Vec<Uuid> = refs
                .iter()
                .copied()
                .filter(|reference| !found.contains_key(reference))
                .collect();
            // Not an employee: a membership, as [`MembershipDirectory`] reads it.
            for member in approvals::org::active_members(tx, &others).await? {
                found.insert(
                    member,
                    Subject {
                        membership_id: Some(member),
                        ..Subject::default()
                    },
                );
            }
            Ok(found)
        })
    }

    fn matching<'a>(&'a self, tx: &'a mut TenantTx, text: &'a str) -> OrgFuture<'a, Vec<Uuid>> {
        Box::pin(async move {
            let mut refs = crate::insights::ids_matching_name(tx, text, i64::MAX).await?;
            // A request made before the people module has the person's membership as its subject.
            let members = memberships_of(tx, &refs).await?;
            refs.extend(members.into_values());
            Ok(refs)
        })
    }

    fn audience_candidates<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        only: Option<Uuid>,
    ) -> OrgFuture<'a, Vec<AudienceCandidate>> {
        Box::pin(audience_candidates(tx, only))
    }

    fn group_members<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        groups: &'a [Uuid],
        only: Option<Uuid>,
        today: NaiveDate,
    ) -> OrgFuture<'a, approvals::org::GroupMembers> {
        Box::pin(async move {
            let resolved = crate::groups::resolve::resolve(tx, groups, only, today).await?;
            let members: approvals::org::GroupMembers = resolved
                .into_iter()
                .map(|(group, members)| (group, members.into_iter().map(|(id, _)| id).collect()))
                .collect();
            Ok(members)
        })
    }

    fn require_group_reader<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        caller: &'a access::Caller<'a>,
        groups: &'a [Uuid],
    ) -> OrgFuture<'a, ()> {
        Box::pin(async move {
            let rights = crate::custom_fields::Rights::of(caller, tx).await?;
            crate::groups::require_personal_right(tx, rights, groups).await
        })
    }

    fn lock_groups<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        groups: &'a [Uuid],
    ) -> OrgFuture<'a, std::collections::HashSet<Uuid>> {
        Box::pin(crate::groups::lock_shared(tx, groups))
    }
}

/// The department, the work location and the kind of job of the employee behind `membership_id`.
async fn work_of(
    tx: &mut TenantTx,
    membership_id: Uuid,
) -> Result<Option<approvals::org::RequesterWork>, AppError> {
    use approvals::org::{RequesterEmploymentKind, RequesterUnit, RequesterWork};

    use crate::contracts::EmploymentKind;

    type Unit = (Option<Uuid>, Option<String>, Option<String>);
    let row = sqlx::query(
        "SELECT u.id AS unit_id, u.name_ar AS unit_ar, u.name_en AS unit_en, \
           l.id AS place_id, l.name_ar AS place_ar, l.name_en AS place_en, \
           (SELECT c.employment_kind FROM contracts c WHERE c.tenant_id = e.tenant_id AND c.employee_id = e.id \
            ORDER BY c.start_date DESC, c.id DESC LIMIT 1) AS employment_kind \
         FROM employees e \
         LEFT JOIN org_units u ON u.tenant_id = e.tenant_id AND u.id = e.org_unit_id \
         LEFT JOIN work_locations l ON l.tenant_id = e.tenant_id AND l.id = e.work_location_id \
         WHERE e.tenant_id = $1 AND e.membership_id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(membership_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read where a requester works"))?;
    let Some(row) = row else {
        return Ok(None);
    };
    let unit = |(id, name_ar, name_en): Unit| {
        Some(RequesterUnit {
            id: id?,
            name_ar: name_ar?,
            name_en: name_en?,
        })
    };
    let read = || -> Result<RequesterWork, sqlx::Error> {
        let kind: Option<String> = row.try_get("employment_kind")?;
        Ok(RequesterWork {
            department: unit((
                row.try_get("unit_id")?,
                row.try_get("unit_ar")?,
                row.try_get("unit_en")?,
            )),
            work_location: unit((
                row.try_get("place_id")?,
                row.try_get("place_ar")?,
                row.try_get("place_en")?,
            )),
            employment_kind: kind.map(|kind| match EmploymentKind::from_db(&kind) {
                EmploymentKind::FullTime => RequesterEmploymentKind::FullTime,
                EmploymentKind::PartTime => RequesterEmploymentKind::PartTime,
            }),
        })
    };
    Ok(Some(
        read().map_err(query_failed("read where a requester works"))?,
    ))
}

/// (employee id, own user, legal entity, org unit, hire date).
type AudienceRow = (Uuid, Option<Uuid>, Uuid, Option<Uuid>, NaiveDate);

/// Every ACTIVE employee (or just `only`) with the ids a request-type audience looks at (T-0147):
/// legal entity, org unit + the units above it, hire date, own user. No names.
async fn audience_candidates(
    tx: &mut TenantTx,
    only: Option<Uuid>,
) -> Result<Vec<AudienceCandidate>, AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let employees: Vec<AudienceRow> = sqlx::query_as(
        "SELECT id, membership_id, legal_entity_id, org_unit_id, hire_date FROM employees \
         WHERE tenant_id = $1 AND status = 'ACTIVE' AND ($2::uuid IS NULL OR id = $2) \
         ORDER BY hire_date, employee_code LIMIT 20000",
    )
    .bind(tenant)
    .bind(only)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list audience employees"))?;
    let units = unit_parents(tx).await?;
    Ok(employees
        .into_iter()
        .map(
            |(id, membership_id, legal_entity_id, unit, hire_date)| AudienceCandidate {
                subject_ref: id,
                membership_id,
                legal_entity_id: Some(legal_entity_id),
                org_units: units_up(&units, unit),
                hire_date: Some(hire_date),
            },
        )
        .collect())
}

/// Every org unit of the tenant → its parent.
pub(crate) async fn unit_parents(
    tx: &mut TenantTx,
) -> Result<HashMap<Uuid, Option<Uuid>>, AppError> {
    Ok(sqlx::query_as::<_, (Uuid, Option<Uuid>)>(
        "SELECT id, parent_id FROM org_units WHERE tenant_id = $1",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list org units"))?
    .into_iter()
    .collect())
}

/// `unit` and every unit above it (bounded walk: a cycle cannot loop forever).
pub(crate) fn units_up(parents: &HashMap<Uuid, Option<Uuid>>, unit: Option<Uuid>) -> Vec<Uuid> {
    let mut chain = Vec::new();
    let mut at = unit;
    while let Some(current) = at {
        if chain.len() >= 50 || chain.contains(&current) {
            break;
        }
        chain.push(current);
        at = parents.get(&current).copied().flatten();
    }
    chain
}

// --- the user link --------------------------------------------------------------------------------

/// SEEDS ONLY (local demo, tests): links without a permission check or audit, in the caller's
/// transaction. The API uses [`link_user`].
pub async fn seed_user_link(
    tx: &mut TenantTx,
    employee_id: Uuid,
    membership_id: Uuid,
) -> Result<(), AppError> {
    sqlx::query("UPDATE employees SET membership_id = $3 WHERE tenant_id = $1 AND id = $2")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(employee_id)
        .bind(membership_id)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("seed employee user link"))?;
    Ok(())
}

/// Link (or with `null`, unlink) the employee's own user in this company.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct UserLinkInput {
    /// A membership of this company (`/v1/platform/users`); null removes the link.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub membership_id: Option<Uuid>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct UserLink {
    pub employee_id: Uuid,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub membership_id: Option<Uuid>,
}

/// Needs `people.employee.write`. 404 unknown employee; 400 `membership_id` NOT_FOUND for a
/// membership that is not an active member of this company; 409 DUPLICATE when that user is
/// already linked to another employee. Audited.
pub async fn link_user(
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
    input: &UserLinkInput,
) -> Result<UserLink, AppError> {
    let mut tx = ctx
        .database
        .begin_tenant(&ctx.caller.principal.tenant)
        .await?;
    ctx.caller.require(&mut tx, EMPLOYEE_WRITE).await?;
    let before = employee_facts(&mut tx, employee_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    if let Some(membership) = input.membership_id
        && !approvals::org::is_active_member(&mut tx, membership).await?
    {
        return Err(AppError::validation(vec![crate::common::field_error(
            "membership_id",
            "NOT_FOUND",
        )]));
    }
    sqlx::query("UPDATE employees SET membership_id = $3 WHERE tenant_id = $1 AND id = $2")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(employee_id)
        .bind(input.membership_id)
        .execute(&mut *tx)
        .await
        .map_err(write_failed(
            "link employee user",
            &[("membership", "membership_id")],
        ))?;
    if before.membership_id != input.membership_id {
        audit::record(
            &mut tx,
            &Actor::from_principal(&ctx.caller.principal),
            meta,
            AuditEvent {
                action: EMPLOYEE_LINK_USER,
                entity_type: "employee",
                entity_id: Some(employee_id),
                before: Some(json!({ "membership_id": before.membership_id })),
                after: Some(json!({ "membership_id": input.membership_id })),
            },
        )
        .await?;
    }
    tx.commit().await?;
    Ok(UserLink {
        employee_id,
        membership_id: input.membership_id,
    })
}
