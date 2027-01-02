//! Layer 2 `approvals` (architecture/module-boundaries.md): the request & approval engine of
//! spec `approvals-engine.md` v1.0 with the design delta `approvals-engine-design-delta.md`.
//!
//! A PostgreSQL state machine (migration 0016), no workflow engine:
//! - [`config`] — request types and chains (priority + safe [`condition`] + ordered [`chain`] steps);
//! - [`requests`] — submit (chain selected, steps snapshotted), decide (APPROVE / REJECT / RETURN),
//!   cancel, resubmit after RETURN, the inbox and the append-only history per request / per actor;
//! - [`overview`] — every request the reader may see, with whom it waits for (T-0206);
//! - [`remind`] — telling the approver again, by a press or before the time limit (T-0206);
//! - [`stand_in`] — the approver is away: give his step to somebody else or decide it in his place
//!   (T-0206);
//! - [`delegations`] — "Y may decide for X between two civil dates";
//! - [`timeout`] — the `approvals.step.timeout` job (ESCALATE / AUTO_SKIP / DELEGATE / AUTO_APPROVE);
//! - [`designer`], [`form`], [`audience`] — the request designer (T-0147): form versions with
//!   server-validated answers, who may submit, publish, the picker and the dry-run;
//! - [`task_brief`] — what somebody who does a task for a request may read of it (T-0230);
//! - [`request_files`] — who opens the files of a request's file fields (T-0208).
//!
//! Effects leave through the outbox in the deciding transaction (`request.approved`,
//! `request.rejected`, `request.cancelled`), so the owning module applies them exactly when the
//! decision commits. People data comes through the [`org::OrgDirectory`] port.
//!
//! Every API service opens the caller's tenant transaction, checks permission / authority FIRST,
//! writes history and its audit event in the same transaction.

pub mod after_actions;
pub mod audience;
pub mod audit_view;
pub mod bulk;
pub mod chain;
pub mod condition;
pub mod config;
pub mod counts;
mod cursor;
pub mod decisions;
pub mod delegations;
pub mod designer;
mod engine;
pub mod fact_catalog;
pub mod form;
pub mod kinds;
pub mod money;
pub mod my_approvals;
mod names;
mod notices;
pub mod org;
pub mod overview;
pub mod remind;
pub mod request_files;
pub mod request_names;
pub mod requests;
mod shares;
pub mod stand_in;
pub mod task_brief;
mod templates;
pub mod timeout;

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use access::{DefaultRole, Permission, PermissionDef};
use chrono::{DateTime, NaiveDate, TimeDelta, Utc};
use db::{Database, DbError, TenantTx};
use jobs::{EventType, JobKind};
use kernel::{AppError, Clock, FieldError};
use uuid::Uuid;

pub use notices::{NoticeSubject, settle_decided as settle_decided_notices};
pub use org::{HeadOf, MembershipDirectory, OrgDirectory};

/// Use approvals: request types, own requests, inbox and delegations.
pub const TYPE_READ: Permission = Permission::new("approvals.type.read");
/// Create and edit request types and approval chains.
pub const TYPE_MANAGE: Permission = Permission::new("approvals.type.manage");
/// Submit a request for oneself.
pub const REQUEST_SUBMIT: Permission = Permission::new("approvals.request.submit");
/// Submit a request for another person (scope-checked on that person).
pub const REQUEST_SUBMIT_ON_BEHALF: Permission =
    Permission::new("approvals.request.submit_on_behalf");
/// View requests and approval history of people in scope ("HR scope", spec §2).
pub const REQUEST_READ: Permission = Permission::new("approvals.request.read");
/// Cancel another person's request.
pub const REQUEST_CANCEL_ANY: Permission = Permission::new("approvals.request.cancel_any");
/// Give the waiting step of a request to somebody else, or decide it in the approver's place (T-0206).
pub const REQUEST_ACT_FOR: Permission = Permission::new("approvals.request.act_for");
/// Delegate one's own approvals.
pub const DELEGATION_MANAGE_OWN: Permission = Permission::new("approvals.delegation.manage_own");
/// Create and revoke delegations for anyone.
pub const DELEGATION_MANAGE: Permission = Permission::new("approvals.delegation.manage");

const EVERYONE: &[DefaultRole] = &[
    DefaultRole::HrAdmin,
    DefaultRole::HrOfficer,
    DefaultRole::Manager,
    DefaultRole::Employee,
];

/// Every permission this crate checks, with its default roles (OWNER holds every permission). The
/// descriptions equal the catalog rows of migration 0016.
pub const PERMISSIONS: &[PermissionDef] = &[
    PermissionDef {
        permission: TYPE_READ,
        description: "Use approvals: request types, own requests, inbox and delegations",
        roles: EVERYONE,
    },
    PermissionDef {
        permission: TYPE_MANAGE,
        description: "Create and edit request types and approval chains",
        roles: &[DefaultRole::HrAdmin],
    },
    PermissionDef {
        permission: REQUEST_SUBMIT,
        description: "Submit a request for oneself",
        roles: EVERYONE,
    },
    PermissionDef {
        permission: REQUEST_SUBMIT_ON_BEHALF,
        description: "Submit a request for another person",
        roles: &[DefaultRole::HrAdmin, DefaultRole::HrOfficer],
    },
    PermissionDef {
        permission: REQUEST_READ,
        description: "View requests and approval history of people in scope",
        roles: &[DefaultRole::HrAdmin, DefaultRole::HrOfficer],
    },
    PermissionDef {
        permission: REQUEST_CANCEL_ANY,
        description: "Cancel another person's request",
        roles: &[DefaultRole::HrAdmin],
    },
    PermissionDef {
        permission: REQUEST_ACT_FOR,
        description: "Give a waiting approval step to another person or decide it in the approver's place",
        // He can already delegate anybody's approvals (DELEGATION_MANAGE), so nothing new opens to him.
        roles: &[DefaultRole::HrAdmin],
    },
    PermissionDef {
        permission: DELEGATION_MANAGE_OWN,
        description: "Delegate one's own approvals",
        roles: EVERYONE,
    },
    PermissionDef {
        permission: DELEGATION_MANAGE,
        description: "Create and revoke approval delegations for anyone",
        roles: &[DefaultRole::HrAdmin],
    },
];

/// Published when a request is finally approved: the owning module applies the effect.
pub const REQUEST_APPROVED: EventType = EventType::from_static("request.approved");
pub const REQUEST_REJECTED: EventType = EventType::from_static("request.rejected");
pub const REQUEST_CANCELLED: EventType = EventType::from_static("request.cancelled");
/// Published when an approver returns a request for changes (T-0185). Only a module that reopens its
/// own record on a return subscribes (payroll); for the others the requester resubmits or cancels.
pub const REQUEST_RETURNED: EventType = EventType::from_static("request.returned");
/// The timeout job of an active step (design delta D6).
pub const STEP_TIMEOUT: JobKind = JobKind::from_static("approvals.step.timeout");

/// Saudi Arabia is UTC+3 all year (no DST): civil "today" for delegation windows.
const SAUDI_OFFSET: TimeDelta = TimeDelta::hours(3);

/// What a [`CancelGuard`] sees of a cancel attempt: codes and ids only (never personal data).
#[derive(Debug, Clone, Copy)]
pub struct CancelAttempt<'a> {
    pub request_type_code: &'a str,
    pub subject_ref: Uuid,
    /// The membership of the person the request is about, when that person has one.
    pub subject_membership: Option<Uuid>,
    pub caller_membership: Uuid,
}

/// A rule of the module that owns a request type, checked on EVERY cancel of a request (after the
/// permission check, before any write). The engine stays generic: a guard looks at the type code
/// and refuses only its own module's requests. `Err` refuses the cancel with that error.
pub trait CancelGuard: Send + Sync {
    fn check(&self, attempt: &CancelAttempt<'_>) -> Result<(), AppError>;
}

/// What a [`DecideGuard`] sees of a decision: codes and ids only (never personal data).
#[derive(Debug, Clone, Copy)]
pub struct DecideAttempt<'a> {
    pub request_type_code: &'a str,
    /// The owning module (`request_types.module`).
    pub module: Option<&'a str>,
    /// The record the request is about (e.g. the violation).
    pub entity_ref: Option<Uuid>,
    pub decision: requests::Decision,
    /// No step of the path comes after this one: an approval here approves the request (T-0228).
    pub last_step: bool,
    /// Who decides (also when it is for somebody else); `None` = the system.
    pub decider: Option<Uuid>,
}

/// What a [`DecideGuard`] sees of a request sent again: codes and ids only.
#[derive(Debug, Clone, Copy)]
pub struct ResubmitAttempt<'a> {
    pub request_type_code: &'a str,
    pub module: Option<&'a str>,
    pub entity_ref: Option<Uuid>,
}

/// The future a [`DecideGuard`] returns.
pub type GuardFuture<'a> = Pin<Box<dyn Future<Output = Result<(), AppError>> + Send + 'a>>;

/// A rule of the module that owns a request type, checked on EVERY decision of a request through
/// the API (after the decider's authority, before any write), in the deciding transaction. The
/// engine stays generic: a guard looks at the type code and refuses only its own module's requests
/// (e.g. discipline: no approval while the employee's statement window is open, T-0142). `Err`
/// refuses the decision with that error.
pub trait DecideGuard: Send + Sync {
    fn check<'a>(&'a self, tx: &'a mut TenantTx, attempt: DecideAttempt<'a>) -> GuardFuture<'a>;

    /// Does it refuse some people and not others (q1092-3)? Then the list of what waits for somebody asks it for each request and says
    /// its refusal there. The others are asked when one request is opened. `check` must only read.
    fn judges_people(&self) -> bool {
        false
    }

    /// The same for a RETURNED request its requester sends again (s938-3): `Err` refuses it. Default: allowed.
    fn check_resubmit<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _attempt: ResubmitAttempt<'a>,
    ) -> GuardFuture<'a> {
        Box::pin(async { Ok(()) })
    }
}

/// Somebody the path does not name is about to take a step over (T-0206): ids and codes only.
#[derive(Debug, Clone, Copy)]
pub struct StandInAttempt<'a> {
    pub request_type_code: &'a str,
    /// The record the request is about (e.g. the payroll run).
    pub entity_ref: Option<Uuid>,
    /// Who would decide.
    pub membership_id: Uuid,
}

/// A rule of the module that owns a request type about who may take a step over ([`stand_in`]): asked
/// when a step is given away, decided in the approver's place, and approved by whoever was given it.
/// A 409 with field `member` refuses him.
pub trait StandInGuard: Send + Sync {
    /// The one type it speaks for.
    fn request_type_code(&self) -> &'static str;
    fn check<'a>(&'a self, tx: &'a mut TenantTx, attempt: StandInAttempt<'a>) -> GuardFuture<'a>;
}

/// An approval that approved the request (q1151-2): codes and ids only.
#[derive(Debug, Clone, Copy)]
pub struct ApprovalGiven<'a> {
    pub request_type_code: &'a str,
    pub entity_ref: Option<Uuid>,
    /// Who gave it (also in somebody's place); never the system.
    pub decider: Uuid,
}

/// Told of an approval by a person that approved a request, in its transaction, after the engine wrote it. Unlike a [`DecideGuard`] it is
/// never asked beforehand, so it may write. `Err` refuses the decision with that error.
pub trait LastApproval: Send + Sync {
    fn given<'a>(&'a self, tx: &'a mut TenantTx, approval: ApprovalGiven<'a>) -> GuardFuture<'a>;
}

/// What a module did with its record after the request about it was approved: taken back (T-0230). The
/// approval itself stays APPROVED, it was; the module alone knows the rest.
pub trait TakenBack: Send + Sync {
    /// The one type it speaks for.
    fn request_type_code(&self) -> &'static str;
    /// Those of these approved requests whose record was taken back, and when.
    fn taken_back<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        request_ids: &'a [Uuid],
    ) -> org::OrgFuture<'a, HashMap<Uuid, DateTime<Utc>>>;
}

/// What another module hangs on an approval path (the tasks it opens): a copy of the path brings it along, in the same
/// transaction (T-0236). It stays on a removed path, for the requests that still wait on it.
pub trait ChainPart: Send + Sync {
    /// Path `to` was just made by `by` as a copy of `from`.
    fn copied<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        from: Uuid,
        to: Uuid,
        by: Uuid,
    ) -> GuardFuture<'a>;
}

/// Types whose steps nobody takes over on an engine without their module's [`StandInGuard`].
const NEED_STAND_IN_GUARD: &[&str] = &["payroll_run", "eos_settlement"];

/// The engine: database, org directory, clock and the owning modules' cancel and decide guards.
/// Cheap to clone.
#[derive(Clone)]
pub struct Approvals {
    pub database: Database,
    pub org: Arc<dyn OrgDirectory>,
    pub clock: Arc<dyn Clock>,
    pub cancel_guards: Vec<Arc<dyn CancelGuard>>,
    pub decide_guards: Vec<Arc<dyn DecideGuard>>,
    pub stand_in_guards: Vec<Arc<dyn StandInGuard>>,
    /// Asked whenever requests are shown; without one a request never says that it was taken back.
    pub taken_back: Vec<Arc<dyn TakenBack>>,
    /// Told of each approval by a person that approved a request.
    pub last_approvals: Vec<Arc<dyn LastApproval>>,
    /// Told when a path is copied.
    pub chain_parts: Vec<Arc<dyn ChainPart>>,
}

impl Approvals {
    pub fn new(database: Database, org: Arc<dyn OrgDirectory>, clock: Arc<dyn Clock>) -> Self {
        Approvals {
            database,
            org,
            clock,
            cancel_guards: Vec::new(),
            decide_guards: Vec::new(),
            stand_in_guards: Vec::new(),
            taken_back: Vec::new(),
            last_approvals: Vec::new(),
            chain_parts: Vec::new(),
        }
    }

    /// Adds a module's cancel guard (wired by the composition root, e.g. the api's approvals
    /// routes).
    pub fn with_cancel_guard(mut self, guard: Arc<dyn CancelGuard>) -> Self {
        self.cancel_guards.push(guard);
        self
    }

    /// Adds a module's decide guard (wired by the composition root, like the cancel guards).
    pub fn with_decide_guard(mut self, guard: Arc<dyn DecideGuard>) -> Self {
        self.decide_guards.push(guard);
        self
    }

    /// Adds a module's stand-in guard (wired by the composition root, like the others).
    pub fn with_stand_in_guard(mut self, guard: Arc<dyn StandInGuard>) -> Self {
        self.stand_in_guards.push(guard);
        self
    }

    /// Adds a module that can take back what was approved (wired by the composition root).
    pub fn with_taken_back(mut self, module: Arc<dyn TakenBack>) -> Self {
        self.taken_back.push(module);
        self
    }

    /// Adds somebody who is told of the approval that approves a request; the api adds one per decision, with what the approver said.
    pub fn with_last_approval(mut self, told: Arc<dyn LastApproval>) -> Self {
        self.last_approvals.push(told);
        self
    }

    /// Adds what a module hangs on a path (wired by the composition root).
    pub fn with_chain_part(mut self, part: Arc<dyn ChainPart>) -> Self {
        self.chain_parts.push(part);
        self
    }

    /// Asks every decide guard about a request sent again; the first refusal wins.
    pub(crate) async fn check_resubmit(
        &self,
        tx: &mut TenantTx,
        request: &engine::RequestRow,
    ) -> Result<(), AppError> {
        for guard in &self.decide_guards {
            let attempt = ResubmitAttempt {
                request_type_code: &request.type_code,
                module: request.module.as_deref(),
                entity_ref: request.entity_ref,
            };
            guard.check_resubmit(tx, attempt).await?;
        }
        Ok(())
    }

    /// Asks the guards of the request's type; the first refusal wins. A type that needs a guard and has
    /// none is refused: a forgotten wiring never opens payroll.
    pub(crate) async fn check_stand_in(
        &self,
        tx: &mut TenantTx,
        attempt: StandInAttempt<'_>,
    ) -> Result<(), AppError> {
        let mut asked = false;
        for guard in &self.stand_in_guards {
            if guard.request_type_code() == attempt.request_type_code {
                asked = true;
                guard.check(tx, attempt).await?;
            }
        }
        if !asked && NEED_STAND_IN_GUARD.contains(&attempt.request_type_code) {
            return Err(stand_in::refused(
                "member",
                "NOT_ALLOWED",
                "A step of this request cannot be taken over.",
            ));
        }
        Ok(())
    }

    /// Runs every decide guard in the deciding transaction; the first refusal wins.
    pub(crate) async fn check_decide(
        &self,
        tx: &mut TenantTx,
        attempt: DecideAttempt<'_>,
    ) -> Result<(), AppError> {
        ask_decide_guards(&self.decide_guards, tx, attempt).await
    }

    /// Runs every cancel guard; the first refusal wins.
    pub(crate) fn check_cancel(&self, attempt: &CancelAttempt<'_>) -> Result<(), AppError> {
        self.cancel_guards
            .iter()
            .try_for_each(|guard| guard.check(attempt))
    }

    pub(crate) fn now(&self) -> DateTime<Utc> {
        self.clock.now()
    }
}

/// Asks every one of `guards`; the first refusal wins.
pub(crate) async fn ask_decide_guards(
    guards: &[Arc<dyn DecideGuard>],
    tx: &mut TenantTx,
    attempt: DecideAttempt<'_>,
) -> Result<(), AppError> {
    for guard in guards {
        guard.check(tx, attempt).await?;
    }
    Ok(())
}

/// The civil date in Saudi Arabia at `instant`.
pub fn saudi_date(instant: DateTime<Utc>) -> NaiveDate {
    (instant + SAUDI_OFFSET).date_naive()
}

/// The instant a Saudi civil day begins.
pub(crate) fn day_start(day: NaiveDate) -> DateTime<Utc> {
    day.and_time(chrono::NaiveTime::MIN).and_utc() - SAUDI_OFFSET
}

/// Logs a failed statement by SQLSTATE only (never values) and maps it to the API error.
pub(crate) fn query_failed(what: &'static str) -> impl FnOnce(sqlx::Error) -> AppError {
    move |error| {
        let error = DbError::from(error);
        tracing::error!(
            sqlstate = error.sqlstate().as_deref().unwrap_or("none"),
            what,
            "approvals statement failed"
        );
        AppError::from(error)
    }
}

pub(crate) fn field_error(field: impl Into<String>, code: &str) -> FieldError {
    FieldError {
        field: field.into(),
        code: code.to_owned(),
    }
}

/// The module gate of every request / delegation endpoint: the caller holds `approvals.type.read`
/// at any scope (every default role does). A member without roles, a suspended member or a
/// stranger to the tenant is refused before anything is read (T-0040 AC-S5).
pub(crate) async fn require_module_access(
    tx: &mut db::TenantTx,
    caller: &access::Caller<'_>,
) -> Result<(), AppError> {
    caller.grants(tx, TYPE_READ).await.map(|_| ())
}

pub(crate) fn conflict(message: &str) -> AppError {
    AppError::new(kernel::ErrorCode::Conflict, message)
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::*;

    #[test]
    fn saudi_date_turns_at_21_utc() {
        let before = Utc.with_ymd_and_hms(2026, 12, 11, 20, 59, 59).unwrap();
        let after = Utc.with_ymd_and_hms(2026, 12, 11, 21, 0, 0).unwrap();
        assert_eq!(saudi_date(before).to_string(), "2026-12-11");
        assert_eq!(saudi_date(after).to_string(), "2026-12-12");
    }

    #[test]
    fn a_day_begins_at_saudi_midnight() {
        let day = NaiveDate::from_ymd_opt(2026, 12, 16).unwrap();
        assert_eq!(day_start(day).to_rfc3339(), "2026-12-15T21:00:00+00:00");
    }

    #[test]
    fn permissions_are_well_formed() {
        let registry = access::Registry::new(&[PERMISSIONS]);
        assert_eq!(registry.problems(), Vec::<String>::new());
        assert!(
            PERMISSIONS
                .iter()
                .all(|def| def.permission.module() == "approvals")
        );
    }
}
