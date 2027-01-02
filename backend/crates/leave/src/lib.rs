//! Layer 3 `leave` (architecture/module-boundaries.md): leave types (labour-law parameters as
//! data), public holidays, balances with accrual from the hire date, and leave requests that run
//! through the `approvals` engine. Card T-0118, migration 0017.
//!
//! - [`law`] — the Saudi defaults, the statutory floor and the pure arithmetic (accrual, day count, sick tiers);
//! - [`events`] — the event a leave belongs to (death, birth, marriage, exam) and its rules (T-0178);
//! - [`audience`] — who may ask for a company type (T-0248), and the port that lists its groups as group uses;
//! - [`types`] / [`holidays`] — the company's data (seeded from [`law`] on first use, see
//!   [`ensure_setup`]);
//! - [`balances`] — per employee: accrued / adjustments / used / pending / available;
//! - [`entitlements`] — the company's annual entitlements and the one each employee holds from a date on, with the
//!   recalculate action (T-0252 S1);
//! - [`years`] — the leave year of a balance (company or employee), the year-end rule and its daily job (T-0252 S3);
//! - `counting` — the days a leave counts: the employee's own schedule, else the company weekend (T-0254 S2), and the
//!   holidays that apply to him (T-0254 S4);
//! - `recount` — a changed holiday counts the PENDING requests it touches again and lists the APPROVED ones (T-0254 S4);
//! - [`half_day`] — the first or second half of one work day, cut from the employee's shift (T-0253);
//! - [`requests`] — submit (the leave row and its approval request in ONE transaction), read, list;
//! - [`team_calendar`] — the leave of everyone the reader reaches, for a date range (T-0254 S5);
//! - [`window`] — how many days before and after today a request may start (company setting, per type; T-0254);
//! - [`paper`] — the paper of a request, and who may open it (T-0208);
//! - `tiers` — the leaves with pay tiers and the sick year they make, read in one place (T-0228);
//! - [`calendar`] — holidays and approved leave for the attendance module (its port, T-0120);
//! - [`probation`] — the days that move the end of probation, for people (its port, T-0211);
//! - [`approval_check`] — the last APPROVE of a request checks the balance again (its days may have grown since submit:
//!   a holiday edit recounts PENDING requests; T-0116 q736-1);
//! - [`decision`] — the worker job that applies an approval decision (status; the balance on
//!   APPROVED), subscribed to the approvals outbox events;
//! - [`cancel`] — HR takes back an approved leave (T-0221);
//! - [`privacy`] — who sees the real type of a private leave; everyone else sees `private` (T-0247);
//! - [`demo`] — synthetic demo data (local demo only).
//!
//! Every API service opens the caller's tenant transaction and checks its permission FIRST
//! (scoped on the employee through the people directory), and audits every write in the same
//! transaction. People data comes only through `people::directory` (names on the team calendar: `people::insights`).

pub mod absences;
pub mod approval_check;
pub mod audience;
pub mod balances;
pub mod calendar;
pub mod cancel;
pub mod change_decision;
pub mod changes;
mod counting;
pub mod decision;
pub mod demo;
pub mod entitlements;
pub mod events;
pub mod half_day;
pub mod holidays;
pub mod law;
pub mod open;
pub mod paper;
pub mod payroll;
pub mod privacy;
pub mod probation;
mod recount;
pub mod reporting;
pub mod requests;
pub mod returns;
pub mod team_calendar;
mod tiers;
pub mod types;
pub mod window;
pub mod years;

use std::sync::Arc;

use access::{Caller, DefaultRole, Permission, PermissionDef, Target};
use approvals::Approvals;
use approvals::chain::{OnTimeout, StepActor, StepSpec};
use approvals::config::BuiltinType;
use chrono::NaiveDate;
use db::{Database, DbError, TenantTx};
use kernel::{AppError, Clock, FieldError};
use people::directory::{EmployeeFacts, PeopleDirectory};

/// View leave types, holidays, balances and leave requests of people in scope.
pub const LEAVE_READ: Permission = Permission::new("leave.request.read");
/// Request leave for oneself.
pub const REQUEST_SUBMIT: Permission = Permission::new("leave.request.submit");
/// Request leave for another employee in scope.
pub const REQUEST_SUBMIT_ON_BEHALF: Permission = Permission::new("leave.request.submit_on_behalf");
/// Manage leave types, public holidays and balance adjustments.
pub const LEAVE_MANAGE: Permission = Permission::new("leave.type.manage");
/// Send a request for an employee in scope whose start date lies outside the request window, with a reason (T-0254).
pub const REQUEST_OUTSIDE_WINDOW: Permission = Permission::new("leave.request.outside_window");
/// Open the paper of a leave request (T-0208). Apart from [`LEAVE_READ`], which a manager has too: he
/// sees only that a paper is there ([`paper`]).
pub const PAPER_OPEN: Permission = Permission::new("leave.paper.open");

const EVERYONE: &[DefaultRole] = &[
    DefaultRole::HrAdmin,
    DefaultRole::HrOfficer,
    DefaultRole::Manager,
    DefaultRole::Employee,
];

/// Every permission this crate checks, with its default roles (OWNER holds every permission). The
/// descriptions equal the catalog rows of migrations 0017, 0050 and 0087.
pub const PERMISSIONS: &[PermissionDef] = &[
    PermissionDef {
        permission: LEAVE_READ,
        description: "View leave types, holidays, balances and leave requests of people in scope",
        roles: EVERYONE,
    },
    PermissionDef {
        permission: REQUEST_SUBMIT,
        description: "Request leave for oneself",
        roles: EVERYONE,
    },
    PermissionDef {
        permission: REQUEST_SUBMIT_ON_BEHALF,
        description: "Request leave for another employee in scope",
        roles: &[DefaultRole::HrAdmin, DefaultRole::HrOfficer],
    },
    PermissionDef {
        permission: LEAVE_MANAGE,
        description: "Manage leave types, public holidays and balance adjustments",
        roles: &[DefaultRole::HrAdmin],
    },
    PermissionDef {
        permission: REQUEST_OUTSIDE_WINDOW,
        description: "Request leave for an employee in scope with a start date outside the request window, with a reason",
        roles: &[DefaultRole::HrAdmin, DefaultRole::HrOfficer],
    },
    PermissionDef {
        permission: PAPER_OPEN,
        description: "Open the paper of a leave request of people in scope",
        roles: &[DefaultRole::HrAdmin, DefaultRole::HrOfficer],
    },
];

/// The approvals request type of leave requests.
pub const APPROVAL_TYPE_CODE: &str = "leave";
/// The module name in the approvals events.
pub const MODULE: &str = "leave";

/// The built-in approvals type with the default chain: direct manager (3 days, then escalate) →
/// HR administrator (card T-0118 D8).
pub fn approval_type() -> BuiltinType {
    BuiltinType {
        code: APPROVAL_TYPE_CODE,
        module: MODULE,
        name_ar: "طلب إجازة",
        name_en: "Leave request",
        default_steps: vec![
            StepSpec {
                actor: StepActor::DirectManager,
                membership_id: None,
                role_code: None,
                manager_level: Some(1),
                sla_days: 3,
                on_timeout: OnTimeout::Escalate,
                if_no_actor: None,
                reassign_to_membership_id: None,
            },
            StepSpec {
                actor: StepActor::Role,
                membership_id: None,
                role_code: Some(DefaultRole::HrAdmin.code().to_owned()),
                manager_level: None,
                sla_days: 0,
                on_timeout: OnTimeout::Escalate,
                if_no_actor: None,
                reassign_to_membership_id: None,
            },
        ],
    }
}

/// The module: database, the approvals engine (with the people directory), the clock and the payroll
/// port.
#[derive(Clone)]
pub struct Leave {
    pub database: Database,
    pub approvals: Approvals,
    /// Needed to take an approved leave back; without it [`cancel`] refuses to work.
    pub pay_runs: Option<Arc<dyn cancel::PayRuns>>,
    /// Needed to ask for a leave, and to change or take back an approved one; without it all three refuse to work.
    pub settlements: Option<Arc<dyn cancel::Settlements>>,
}

impl Leave {
    pub fn new(database: Database, clock: Arc<dyn Clock>) -> Self {
        Leave {
            approvals: Approvals::new(database.clone(), Arc::new(PeopleDirectory), clock),
            database,
            pay_runs: None,
            settlements: None,
        }
    }

    /// With the payroll module's runs (composition root).
    pub fn with_pay_runs(mut self, runs: Arc<dyn cancel::PayRuns>) -> Self {
        self.pay_runs = Some(runs);
        self
    }

    /// With the final settlements (composition root).
    pub fn with_settlements(mut self, settlements: Arc<dyn cancel::Settlements>) -> Self {
        self.settlements = Some(settlements);
        self
    }

    /// What a confirmed attendance sheet asks when a leave or a holiday changes one of its days.
    pub(crate) fn sheet_ports(&self) -> attendance::SheetPorts<'_> {
        let locks: &dyn attendance::PayrollLocks = match &self.pay_runs {
            Some(runs) => runs.as_ref(),
            None => &attendance::NoPayrollLocks,
        };
        (&calendar::LeaveCalendar, locks)
    }

    /// Today in Saudi Arabia.
    pub fn today(&self) -> NaiveDate {
        approvals::saudi_date(self.approvals.clock.now())
    }
}

/// Seeds the company's leave data the first time leave is used: the default types (one version
/// each), the Saudi public holidays and the approvals type `leave` with its default chain. Runs
/// in the caller's transaction; concurrent first uses are safe (unique keys + ON CONFLICT).
/// Holidays are only seeded here, so a holiday a company deleted never comes back; they are seeded PROPOSED (T-0254 S4).
///
/// A company that uses leave already gets, once, what a later release added to the defaults (T-0178): every default
/// code it does not have yet (one version from the law's date), and for the codes of [`law::UPGRADED_CODES`] one new
/// version from today that adds the event rule, window, notice and law reference to the version in force today.
/// A version the company made before that release and that starts today or later gets the same four fields in place
/// (T-0248 q592-4): it is not in force yet, and without them the event rules would drop out the day it starts.
/// Nothing else that exists is changed: a version is an insert.
pub async fn ensure_setup(tx: &mut TenantTx) -> Result<(), AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let (any, codes, upgraded, waiting): (bool, Vec<String>, Vec<String>, Vec<String>) = sqlx::query_as(
        "SELECT EXISTS (SELECT 1 FROM leave_types WHERE tenant_id = $1), \
                ARRAY(SELECT DISTINCT code FROM leave_types WHERE tenant_id = $1), \
                ARRAY(SELECT DISTINCT code FROM leave_types WHERE tenant_id = $1 AND law_ref IS NOT NULL), \
                ARRAY(SELECT DISTINCT code FROM leave_types v WHERE tenant_id = $1 AND code = ANY($2) \
                        AND law_ref IS NULL AND effective_from >= (now() AT TIME ZONE 'Asia/Riyadh')::date \
                        AND created_at < coalesce((SELECT min(created_at) FROM leave_types w \
                                                   WHERE w.tenant_id = v.tenant_id AND w.code = v.code \
                                                     AND w.law_ref IS NOT NULL), 'infinity'))",
    )
    .bind(tenant)
    .bind(law::UPGRADED_CODES)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("check leave setup"))?;
    let defaults = law::default_types();
    for default in defaults
        .iter()
        .filter(|one| !codes.iter().any(|code| code == one.code))
    {
        seed_type(tx, default).await?;
    }
    if any {
        for default in defaults
            .iter()
            .filter(|one| law::UPGRADED_CODES.contains(&one.code))
        {
            if waiting.iter().any(|code| code == default.code) {
                upgrade_waiting_versions(tx, default).await?;
            }
            if codes.iter().any(|code| code == default.code)
                && !upgraded.iter().any(|code| code == default.code)
            {
                upgrade_type(tx, default).await?;
            }
        }
        // T-0153: a company that uses leave already gets the type of the changes too.
        return approvals::config::ensure_builtin_type(tx, &changes::approval_type()).await;
    }
    // T-0254 S4: PROPOSED, as projected; they apply once HR confirms the dates.
    for holiday in law::default_holidays() {
        let day = |(y, m, d): (i32, u32, u32)| {
            NaiveDate::from_ymd_opt(y, m, d).ok_or_else(AppError::internal)
        };
        sqlx::query(
            "INSERT INTO leave_holidays (tenant_id, holiday_date, end_date, code, name_ar, name_en, status) \
             VALUES ($1, $2, $3, $4, $5, $6, 'PROPOSED') ON CONFLICT DO NOTHING",
        )
        .bind(tenant)
        .bind(day(holiday.start)?)
        .bind(day(holiday.end)?)
        .bind(holiday.code)
        .bind(holiday.name_ar)
        .bind(holiday.name_en)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("seed holiday"))?;
    }
    approvals::config::ensure_builtin_type(tx, &approval_type()).await?;
    approvals::config::ensure_builtin_type(tx, &changes::approval_type()).await
}

/// One version of a default type from the law's date.
async fn seed_type(tx: &mut TenantTx, default: &law::TypeDefault) -> Result<(), AppError> {
    let (y, m, d) = default.effective_from;
    let effective_from = NaiveDate::from_ymd_opt(y, m, d).ok_or_else(AppError::internal)?;
    let (annual, after, threshold) = default
        .accrual
        .map_or((None, None, None), |(a, b, c)| (Some(a), Some(b), Some(c)));
    let tiers = if default.pay_tiers.is_empty() {
        None
    } else {
        Some(serde_json::to_value(default.pay_tiers).map_err(|_| AppError::internal())?)
    };
    sqlx::query(
        "INSERT INTO leave_types (tenant_id, code, effective_from, name_ar, name_en, balance_rule, day_count, \
         annual_days, annual_days_after, threshold_years, pay_tiers, pay_bp, min_days, max_days, \
         once_per_employment, min_service_days, gender, paper_after_days, origin, event_rule, event_window_days, \
         self_service, private, min_notice_days, law_ref) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, 'STATUTORY', $19, \
         $20, $21, $22, $23, $24) ON CONFLICT DO NOTHING",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(default.code)
    .bind(effective_from)
    .bind(default.name_ar)
    .bind(default.name_en)
    .bind(default.balance_rule.db_value())
    .bind(default.day_count.db_value())
    .bind(annual)
    .bind(after)
    .bind(threshold)
    .bind(tiers)
    .bind(default.pay_bp)
    .bind(default.min_days)
    .bind(default.max_days)
    .bind(default.once_per_employment)
    .bind(default.min_service_days)
    .bind(default.gender)
    .bind(default.paper_after_days)
    .bind(default.event_rule.db_value())
    .bind(default.event_window_days)
    .bind(default.self_service)
    .bind(default.private)
    .bind(default.min_notice_days)
    .bind(default.law_ref)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("seed leave type"))?;
    Ok(())
}

/// A new version from today of a type that existed before T-0178: the version in force today with the event rule,
/// window, notice and law reference of the default. Everything else (days, pay, names, paper, enabled, request window)
/// stays as the company has it. A version that starts today already: nothing now, again on a later day. "Today" is the Saudi date
/// of the database clock: this runs where no clock of the service is at hand (every module calls it).
async fn upgrade_type(tx: &mut TenantTx, default: &law::TypeDefault) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO leave_types (tenant_id, code, effective_from, name_ar, name_en, enabled, balance_rule, day_count, \
         annual_days, annual_days_after, threshold_years, pay_tiers, pay_bp, min_days, max_days, once_per_employment, \
         min_service_days, gender, paper_after_days, origin, event_rule, event_window_days, self_service, private, \
         min_notice_days, law_ref, request_max_past_days, request_max_future_days, half_day_allowed) \
         SELECT tenant_id, code, (now() AT TIME ZONE 'Asia/Riyadh')::date, name_ar, name_en, enabled, balance_rule, day_count, annual_days, annual_days_after, \
                threshold_years, pay_tiers, pay_bp, min_days, max_days, once_per_employment, min_service_days, gender, \
                paper_after_days, origin, $3, $4, self_service, private, $5, $6, request_max_past_days, \
                request_max_future_days, half_day_allowed \
         FROM leave_types WHERE tenant_id = $1 AND code = $2 \
           AND effective_from <= (now() AT TIME ZONE 'Asia/Riyadh')::date \
         ORDER BY effective_from DESC LIMIT 1 \
         ON CONFLICT DO NOTHING",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(default.code)
    .bind(default.event_rule.db_value())
    .bind(default.event_window_days)
    .bind(default.min_notice_days)
    .bind(default.law_ref)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("add the event rule to a leave type"))?;
    Ok(())
}

/// The versions of a type from before T-0178 that start today or later: the event rule, window, notice and law reference
/// of the default, in place (T-0248 q592-4). A version made after that release is never touched: its `created_at` is
/// later than the first version of the code with a law reference (the upgrade or the seed always comes first).
async fn upgrade_waiting_versions(
    tx: &mut TenantTx,
    default: &law::TypeDefault,
) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE leave_types v SET event_rule = $3, event_window_days = $4, min_notice_days = $5, law_ref = $6 \
         WHERE tenant_id = $1 AND code = $2 AND law_ref IS NULL \
           AND effective_from >= (now() AT TIME ZONE 'Asia/Riyadh')::date \
           AND created_at < coalesce((SELECT min(created_at) FROM leave_types w \
                                      WHERE w.tenant_id = v.tenant_id AND w.code = v.code \
                                        AND w.law_ref IS NOT NULL), 'infinity')",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(default.code)
    .bind(default.event_rule.db_value())
    .bind(default.event_window_days)
    .bind(default.min_notice_days)
    .bind(default.law_ref)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("add the event rule to a later version of a leave type"))?;
    Ok(())
}

/// The employee (404 when unknown) and the access target to scope a check on him.
pub(crate) async fn employee_target(
    tx: &mut TenantTx,
    employee_id: uuid::Uuid,
) -> Result<Option<(EmployeeFacts, Target)>, AppError> {
    let Some(facts) = people::directory::employee_facts(tx, employee_id).await? else {
        return Ok(None);
    };
    let subject = people::directory::subject_of_employee(tx, employee_id)
        .await?
        .ok_or_else(AppError::internal)?;
    Ok(Some((facts, Target::Subject(subject))))
}

/// Permission `permission` on `employee_id`: 403 when the caller holds it nowhere (no hint whether
/// the employee exists), then 404 for an unknown employee, then 403 when out of scope.
pub(crate) async fn require_on_employee(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    permission: Permission,
    employee_id: uuid::Uuid,
) -> Result<EmployeeFacts, AppError> {
    caller.grants(tx, permission).await?;
    let (facts, target) = employee_target(tx, employee_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    caller.require_for(tx, permission, &target).await?;
    Ok(facts)
}

/// Does the caller hold `permission` with this employee in scope?
pub(crate) async fn holds_on(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    permission: Permission,
    employee_id: uuid::Uuid,
) -> Result<bool, AppError> {
    match require_on_employee(tx, caller, permission, employee_id).await {
        Ok(_) => Ok(true),
        Err(error)
            if matches!(
                error.code,
                kernel::ErrorCode::Forbidden | kernel::ErrorCode::NotFound
            ) =>
        {
            Ok(false)
        }
        Err(error) => Err(error),
    }
}

/// `^[a-z][a-z0-9_]{0,30}$` (leave type codes).
pub fn is_type_code(code: &str) -> bool {
    let bytes = code.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 31
        && bytes[0].is_ascii_lowercase()
        && bytes
            .iter()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'_')
}

/// Logs a failed statement by SQLSTATE only (never values) and maps it to the API error.
pub(crate) fn query_failed(what: &'static str) -> impl FnOnce(sqlx::Error) -> AppError {
    move |error| {
        let error = DbError::from(error);
        tracing::error!(
            sqlstate = error.sqlstate().as_deref().unwrap_or("none"),
            what,
            "leave statement failed"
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

pub(crate) fn invalid(field: &str, code: &str) -> AppError {
    AppError::validation(vec![field_error(field, code)])
}

/// 409 with one field code.
pub(crate) fn conflict(message: &str, field: &str, code: &str) -> AppError {
    AppError {
        code: kernel::ErrorCode::Conflict,
        message: message.to_owned(),
        details: vec![field_error(field, code)],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permissions_are_well_formed() {
        let registry = access::Registry::new(&[PERMISSIONS]);
        assert_eq!(registry.problems(), Vec::<String>::new());
        assert!(
            PERMISSIONS
                .iter()
                .all(|def| def.permission.module() == "leave")
        );
    }

    #[test]
    fn the_default_chain_is_valid() {
        assert!(approvals::chain::validate_steps(&approval_type().default_steps).is_ok());
    }

    #[test]
    fn type_codes() {
        assert!(is_type_code("annual"));
        assert!(is_type_code("sick_2"));
        assert!(!is_type_code("Annual"));
        assert!(!is_type_code("1x"));
        assert!(!is_type_code(""));
    }
}
