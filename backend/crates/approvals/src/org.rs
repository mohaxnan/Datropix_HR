//! What the engine needs to know about people (design delta D2). `approvals` is layer 2 and may not
//! call `people` (layer 3), so this is a port: the composition root injects an implementation.
//!
//! Until the people module exists, [`MembershipDirectory`] is used: the subject reference IS a
//! membership id of the tenant; nobody has a manager or a unit, so DIRECT_MANAGER and the head
//! steps ([`HeadOf`]) fall back to HR_ADMIN, and there are no employee facts.

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::pin::Pin;

use access::{Caller, Subject};
use chrono::NaiveDate;
use db::TenantTx;
use kernel::{AppError, EmployeeRef};
use serde::Serialize;
use uuid::Uuid;

use crate::condition::Facts;
use crate::query_failed;

pub type OrgFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, AppError>> + Send + 'a>>;

/// A unit or group of the company whose head answers an approval step (T-0171, T-0236). The step kind of each
/// row is [`crate::chain::StepActor::head_of`]; its lookup is [`OrgDirectory::head`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HeadOf {
    /// The subject's org unit, else the nearest unit above it whose head can approve and is not
    /// excluded.
    Department,
    /// The top unit of the tree the subject's org unit belongs to (his own unit when it is the top):
    /// only that unit's head.
    MainDepartment,
    /// The subject's work location (branch): only its head.
    Branch,
    /// The area of the subject's work location: only its manager.
    Area,
    /// The subject's business unit: only its manager.
    BusinessUnit,
    /// The employee groups the subject is a member of today, oldest first: the main manager of the
    /// first one that can answer.
    Group,
}

impl HeadOf {
    pub const ALL: [HeadOf; 6] = [
        HeadOf::Department,
        HeadOf::MainDepartment,
        HeadOf::Branch,
        HeadOf::Area,
        HeadOf::BusinessUnit,
        HeadOf::Group,
    ];

    /// The reason written in the history when nobody answers. DEPARTMENT_HEAD keeps its own code
    /// (T-0171); the other kinds use the general `no_actor`, which every reader already shows.
    pub const fn missing_reason(self) -> &'static str {
        match self {
            HeadOf::Department => "no_department_head",
            HeadOf::MainDepartment
            | HeadOf::Branch
            | HeadOf::Area
            | HeadOf::BusinessUnit
            | HeadOf::Group => "no_actor",
        }
    }
}

/// One ACTIVE person a request-type audience is evaluated on (T-0147): ids and a date only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudienceCandidate {
    pub subject_ref: Uuid,
    pub membership_id: Option<Uuid>,
    pub legal_entity_id: Option<Uuid>,
    /// The org unit and every unit above it.
    pub org_units: Vec<Uuid>,
    pub hire_date: Option<NaiveDate>,
}

/// A department or a work location, by its names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RequesterUnit {
    pub id: Uuid,
    pub name_ar: String,
    pub name_en: String,
}

/// Full time or part time, as the newest contract says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RequesterEmploymentKind {
    FullTime,
    PartTime,
}

/// Where the sender of a request works today (T-0298).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RequesterWork {
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub department: Option<RequesterUnit>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub work_location: Option<RequesterUnit>,
    /// Null without a contract.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub employment_kind: Option<RequesterEmploymentKind>,
}

/// The org directory, read inside the caller's tenant transaction.
pub trait OrgDirectory: Send + Sync {
    /// The subject reference of the person behind a membership (a request "for myself").
    fn subject_of_membership<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        membership_id: Uuid,
    ) -> OrgFuture<'a, Option<Uuid>>;

    /// The subject as the access crate scopes it: own membership, legal entity, org units and the
    /// manager chain (memberships, direct manager first). `None` = no such person in this tenant.
    fn subject<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        subject_ref: Uuid,
    ) -> OrgFuture<'a, Option<Subject>>;

    /// The active membership (with an active user) that answers a head step for the subject; see
    /// each row of [`HeadOf`]. `excluded` (the requester and the subject) is never the answer.
    /// `None` = nobody: the step's `if_no_actor` applies.
    fn head<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        of: HeadOf,
        subject_ref: Uuid,
        excluded: &'a [Uuid],
    ) -> OrgFuture<'a, Option<Uuid>>;

    /// `employee.*` condition facts of the subject on the civil day `today`: exactly the keys of
    /// [`crate::fact_catalog::EMPLOYEE_FACTS`] (ids, codes, integers, booleans; never names), a fact
    /// the person does not have left out.
    fn facts<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        subject_ref: Uuid,
        today: NaiveDate,
    ) -> OrgFuture<'a, Facts>;

    /// Display names of the people behind `refs` (memberships or subject references), keyed by the
    /// reference given; a reference without an employee record is left out (card T-0140). The
    /// caller decides who may see them. Default: nobody has a name.
    fn names<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _refs: &'a [Uuid],
    ) -> OrgFuture<'a, HashMap<Uuid, EmployeeRef>> {
        Box::pin(async { Ok(HashMap::new()) })
    }

    /// Where the person behind a membership works today; `None` = no employee record (T-0298). The caller
    /// decides who may see it. Default: nobody has one.
    fn work_of<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _membership_id: Uuid,
    ) -> OrgFuture<'a, Option<RequesterWork>> {
        Box::pin(async { Ok(None) })
    }

    /// [`Self::subject`] of many references at once; an unknown one is left out (T-0206).
    fn subjects<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        refs: &'a [Uuid],
    ) -> OrgFuture<'a, HashMap<Uuid, Subject>> {
        Box::pin(async move {
            let mut found = HashMap::new();
            for reference in refs {
                if let Some(subject) = self.subject(&mut *tx, *reference).await? {
                    found.insert(*reference, subject);
                }
            }
            Ok(found)
        })
    }

    /// The subject references of the people whose name or employee code contains `text` (T-0206).
    /// No permission check: the caller only narrows rows the reader may already see. Default:
    /// nobody has a name.
    fn matching<'a>(&'a self, _tx: &'a mut TenantTx, _text: &'a str) -> OrgFuture<'a, Vec<Uuid>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    /// Every ACTIVE person submissions may be about, as audience candidates; `only` = just that
    /// subject (empty when he is not active). Default: active memberships, without org data.
    fn audience_candidates<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        only: Option<Uuid>,
    ) -> OrgFuture<'a, Vec<AudienceCandidate>> {
        Box::pin(membership_candidates(tx, only))
    }

    /// Employee groups (T-0172): for each of `groups` that exists in this tenant, the subject
    /// references of its ACTIVE members on `today` (`only` = just that subject, or nobody). A group
    /// that does not exist is left out, so it admits nobody. Default: no group exists.
    fn group_members<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _groups: &'a [Uuid],
        _only: Option<Uuid>,
        _today: NaiveDate,
    ) -> OrgFuture<'a, GroupMembers> {
        Box::pin(async { Ok(GroupMembers::new()) })
    }

    /// 403 when one of `groups` reads data `caller` may not see (T-0240: a group on a PERSONAL
    /// company field needs the personal-data right). Asked before a person sees or sets who a
    /// group admits; a request's own subject and approver routing do not ask it. Default: nothing
    /// to refuse.
    fn require_group_reader<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _caller: &'a Caller<'a>,
        _groups: &'a [Uuid],
    ) -> OrgFuture<'a, ()> {
        Box::pin(async { Ok(()) })
    }

    /// Those of `groups` that exist in this tenant, locked against a delete until the caller's
    /// transaction ends (a setting that names a group is saved under this lock, T-0172).
    /// Default: no group exists.
    fn lock_groups<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _groups: &'a [Uuid],
    ) -> OrgFuture<'a, HashSet<Uuid>> {
        Box::pin(async { Ok(HashSet::new()) })
    }
}

/// Group id → the subject references of its members ([`OrgDirectory::group_members`]).
pub type GroupMembers = HashMap<Uuid, HashSet<Uuid>>;

/// Active memberships as audience candidates (no legal entity, unit or hire date).
pub async fn membership_candidates(
    tx: &mut TenantTx,
    only: Option<Uuid>,
) -> Result<Vec<AudienceCandidate>, AppError> {
    let ids: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM user_memberships WHERE tenant_id = $1 AND status = 'active' \
           AND ($2::uuid IS NULL OR id = $2) ORDER BY id LIMIT 10000",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(only)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list audience memberships"))?;
    Ok(ids
        .into_iter()
        .map(|id| AudienceCandidate {
            subject_ref: id,
            membership_id: Some(id),
            legal_entity_id: None,
            org_units: Vec::new(),
            hire_date: None,
        })
        .collect())
}

/// The default directory until the people module lands: a subject is an ACTIVE membership.
#[derive(Debug, Clone, Copy, Default)]
pub struct MembershipDirectory;

impl OrgDirectory for MembershipDirectory {
    fn subject_of_membership<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        membership_id: Uuid,
    ) -> OrgFuture<'a, Option<Uuid>> {
        Box::pin(async move { Ok(Some(membership_id)) })
    }

    fn subject<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        subject_ref: Uuid,
    ) -> OrgFuture<'a, Option<Subject>> {
        Box::pin(async move {
            let active = is_active_member(tx, subject_ref).await?;
            Ok(active.then(|| Subject {
                membership_id: Some(subject_ref),
                legal_entity_id: None,
                org_units: Vec::new(),
                managers: Vec::new(),
            }))
        })
    }

    fn head<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _of: HeadOf,
        _subject_ref: Uuid,
        _excluded: &'a [Uuid],
    ) -> OrgFuture<'a, Option<Uuid>> {
        Box::pin(async { Ok(None) })
    }

    fn facts<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _subject_ref: Uuid,
        _today: NaiveDate,
    ) -> OrgFuture<'a, Facts> {
        Box::pin(async { Ok(Facts::new()) })
    }
}

/// Those of `ids` that are ACTIVE memberships of the transaction's tenant.
pub async fn active_members(tx: &mut TenantTx, ids: &[Uuid]) -> Result<HashSet<Uuid>, AppError> {
    let active: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM user_memberships WHERE tenant_id = $1 AND id = ANY($2) AND status = 'active'",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("check memberships"))?;
    Ok(active.into_iter().collect())
}

/// True when `membership_id` is an ACTIVE membership of the transaction's tenant.
pub async fn is_active_member(tx: &mut TenantTx, membership_id: Uuid) -> Result<bool, AppError> {
    sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS (SELECT 1 FROM user_memberships WHERE tenant_id = $1 AND id = $2 AND status = 'active')",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(membership_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("check membership"))
}
