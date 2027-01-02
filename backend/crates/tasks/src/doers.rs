//! Who does a task that a rule or a path opens, and who stands in when that person is not there
//! (T-0209). One answer for the engine, which opens the task, and for the pages that say it beforehand:
//! - a named person who has left (his access is off, or his last working day has passed) gets no task: it
//!   opens in the pool of the HR admins, or of the owners when nobody active is an HR admin;
//! - a task nobody is named for yet opens in the same pool;
//! - a role keeps its task when nobody holds it now: it waits in the pool, and the pages say so.

use std::collections::HashSet;

use chrono::NaiveDate;
use db::TenantTx;
use kernel::AppError;
use serde::Serialize;
use uuid::Uuid;

use crate::model::{TaskAssigneeKind, TaskMember, TaskRoleRef};
use crate::store::Refs;

/// Who does a task, with names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TaskDoer {
    pub kind: TaskAssigneeKind,
    /// The person, when he is known now. `null` for a role, for who will approve last, and (kind PERSON) when
    /// nobody is named yet.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub person: Option<TaskMember>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub role: Option<TaskRoleRef>,
    /// Nobody would do it today: the person has left or there is none, or nobody active holds the role.
    pub missing: bool,
    /// The role whose members get the task instead. `null` with `missing` = it waits for the role itself.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub stand_in: Option<TaskRoleRef>,
}

/// The ids of one doer, before the names are read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DoerIds {
    pub kind: TaskAssigneeKind,
    pub person: Option<Uuid>,
    pub role: Option<Uuid>,
}

/// Is `person` there to get a task named `kind`? An active member; one whom a rule or a task names must
/// also still be employed (an employee whose last working day is today or later is).
pub(crate) async fn is_there(
    tx: &mut TenantTx,
    kind: TaskAssigneeKind,
    person: Uuid,
    today: NaiveDate,
) -> Result<bool, AppError> {
    if !access::pools::is_active_member(tx, person).await? {
        return Ok(false);
    }
    if kind != TaskAssigneeKind::Person {
        return Ok(true);
    }
    let Some(employee) = people::directory::employee_of_membership(tx, person).await? else {
        return Ok(true);
    };
    Ok(people::directory::employee_facts(tx, employee)
        .await?
        .is_none_or(|facts| facts.active || facts.end_date.is_some_and(|last| last >= today)))
}

/// The role that stands in for a person who is not there: the HR admins; the owners when no HR admin is
/// active.
pub(crate) async fn stand_in(tx: &mut TenantTx) -> Result<Option<Uuid>, AppError> {
    let mut known = None;
    for code in ["hr_admin", "owner"] {
        let Some(role) = access::roles::find_role(tx, code).await? else {
            continue;
        };
        if !access::pools::members(tx, role.id).await?.is_empty() {
            return Ok(Some(role.id));
        }
        known = known.or(Some(role.id));
    }
    Ok(known)
}

/// The names of some doers, and who of them is not there.
pub(crate) struct Doers {
    refs: Refs,
    absent: HashSet<(TaskAssigneeKind, Uuid)>,
    /// Roles nobody active holds.
    empty: HashSet<Uuid>,
    stand_in: Option<Uuid>,
}

impl Doers {
    pub async fn load(
        tx: &mut TenantTx,
        doers: &[DoerIds],
        today: NaiveDate,
    ) -> Result<Self, AppError> {
        let named: HashSet<(TaskAssigneeKind, Uuid)> = doers
            .iter()
            .filter_map(|doer| Some((doer.kind, doer.person?)))
            .collect();
        let roles: HashSet<Uuid> = doers.iter().filter_map(|doer| doer.role).collect();
        let mut absent = HashSet::new();
        for (kind, person) in &named {
            if !is_there(tx, *kind, *person, today).await? {
                absent.insert((*kind, *person));
            }
        }
        let mut empty = HashSet::new();
        for role in &roles {
            if access::pools::members(tx, *role).await?.is_empty() {
                empty.insert(*role);
            }
        }
        let stand_in = stand_in(tx).await?;
        let people: Vec<Uuid> = named.iter().map(|(_, person)| *person).collect();
        let roles: Vec<Uuid> = roles.into_iter().chain(stand_in).collect();
        Ok(Doers {
            refs: Refs::load(tx, &people, &roles, &[]).await?,
            absent,
            empty,
            stand_in,
        })
    }

    pub fn name(&self, doer: DoerIds) -> TaskDoer {
        let role = self.refs.role(doer.role);
        let (missing, goes_to_stand_in) = match doer.kind {
            TaskAssigneeKind::Role => match doer.role {
                Some(id) if role.is_some() => (self.empty.contains(&id), false),
                _ => (true, true),
            },
            // Nobody knows him before the last approval.
            TaskAssigneeKind::LastApprover => (false, false),
            kind => {
                let absent = doer
                    .person
                    .is_none_or(|person| self.absent.contains(&(kind, person)));
                (absent, absent)
            }
        };
        TaskDoer {
            kind: doer.kind,
            person: self.refs.member(doer.person),
            role,
            missing,
            stand_in: self
                .stand_in
                .filter(|_| goes_to_stand_in)
                .and_then(|id| self.refs.role(Some(id))),
        }
    }
}
