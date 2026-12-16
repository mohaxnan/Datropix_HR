//! Layer 4 employee self-service (card T-0126): the employee home in ONE call,
//! [`summary`] (`GET /v1/me/summary`).
//!
//! The summary owns no table and reads no table of another module: every section is a call of
//! that module's public service with the caller's own [`Caller`], filtered to the caller's own
//! employee record — so each module's permission check decides, exactly as on its own endpoint.
//! A section the caller may not read (403) is `null`; the call itself needs
//! `selfservice.summary.read`. A member not linked to an employee gets `employee_id = null` and
//! every section `null`.
//!
//! Sections: names + code (people), leave balances, own approval requests still open (approvals),
//! today's punches (attendance — day status is computed up to yesterday only, so today shows the
//! punches), open custody (custody), violations waiting for a decision (discipline), the latest
//! payslip of a locked run (payroll), the latest letters (letters).

use std::sync::Arc;

use access::{Caller, DefaultRole, Permission, PermissionDef};
use attendance::Attendance;
use chrono::NaiveDate;
use custody::Custody;
use custody::assignments::{AssignmentFilter, AssignmentStatus};
use db::Database;
use discipline::Discipline;
use discipline::violations::ViolationStatus;
use kernel::{AppError, CivilDate, Clock, ErrorCode, PageRequest, Timestamp};
use leave::Leave;
use leave::balances::BalanceList;
use letters::Letters;
use letters::letters::{Letter, LetterFilter};
use payroll::Payroll;
use payroll::payslips::MyPayslipItem;
use serde::Serialize;
use uuid::Uuid;

/// View one's own employee home summary.
pub const SUMMARY_READ: Permission = Permission::new("selfservice.summary.read");

/// Every permission this crate checks, with its default roles (OWNER holds every permission). The
/// descriptions equal the catalog rows of migration 0026.
pub const PERMISSIONS: &[PermissionDef] = &[PermissionDef {
    permission: SUMMARY_READ,
    description: "View one's own employee home summary",
    roles: &[
        DefaultRole::HrAdmin,
        DefaultRole::HrOfficer,
        DefaultRole::Manager,
        DefaultRole::Employee,
    ],
}];

/// How many letters the summary lists.
pub const RECENT_LETTERS: u32 = 5;
/// Rows counted per section (a count reaching it means "at least").
pub const COUNT_LIMIT: u32 = 200;

/// The punches of today (Saudi time).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AttendanceToday {
    pub date: CivilDate,
    pub punch_count: i32,
    /// The first IN punch of the day.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub first_in: Option<Timestamp>,
    /// The last OUT punch of the day.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub last_out: Option<Timestamp>,
}

/// The employee home. Every section is `null` when the caller may not read it (or is not linked
/// to an employee).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct MySummary {
    /// The caller's employee record; null when the membership is not linked to one.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub employee_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub employee_code: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub full_name_ar: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub full_name_en: Option<String>,
    /// Today (Saudi time).
    pub as_of: CivilDate,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub leave_balances: Option<BalanceList>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub attendance_today: Option<AttendanceToday>,
    /// The caller's own approval requests still open (IN_APPROVAL or RETURNED to him).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub pending_requests: Option<i32>,
    /// Custody items with the employee (OPEN).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub custody_open: Option<i32>,
    /// Of those, items whose receipt is not acknowledged yet.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub custody_unacknowledged: Option<i32>,
    /// Violations waiting for the approval decision (PENDING_APPROVAL).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub open_violations: Option<i32>,
    /// The payslip of the latest LOCKED run.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub latest_payslip: Option<MyPayslipItem>,
    /// The latest letters (at most 5), newest first.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub recent_letters: Option<Vec<Letter>>,
}

/// The modules the summary reads through.
#[derive(Clone)]
pub struct SelfService {
    pub database: Database,
    pub clock: Arc<dyn Clock>,
}

impl SelfService {
    pub fn new(database: Database, clock: Arc<dyn Clock>) -> Self {
        SelfService { database, clock }
    }

    fn leave(&self) -> Leave {
        Leave::new(self.database.clone(), self.clock.clone())
    }

    fn attendance(&self) -> Attendance {
        Attendance::new(
            self.database.clone(),
            self.clock.clone(),
            Arc::new(leave::calendar::LeaveCalendar),
        )
    }

    fn payroll(&self) -> Payroll {
        Payroll::new(
            self.database.clone(),
            self.clock.clone(),
            Arc::new(leave::calendar::LeaveCalendar),
            None,
        )
    }
}

/// A section the caller may not read (403) or that does not exist for him (404) is `None`; any
/// other error fails the whole summary.
fn optional<T>(result: Result<T, AppError>) -> Result<Option<T>, AppError> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(error) if matches!(error.code, ErrorCode::Forbidden | ErrorCode::NotFound) => Ok(None),
        Err(error) => Err(error),
    }
}

fn count(len: usize) -> i32 {
    i32::try_from(len).unwrap_or(i32::MAX)
}

fn page(limit: u32) -> Result<PageRequest, AppError> {
    PageRequest::new(Some(limit), None)
}

/// Needs `selfservice.summary.read`. The caller's employee home (see the crate docs).
pub async fn summary(module: &SelfService, caller: &Caller<'_>) -> Result<MySummary, AppError> {
    let leave = module.leave();
    let today: NaiveDate = leave.today();
    let as_of = CivilDate::from_naive(today);
    let (employee, facts) = {
        let mut tx = module
            .database
            .begin_tenant(&caller.principal.tenant)
            .await?;
        caller.grants(&mut tx, SUMMARY_READ).await?;
        let employee =
            people::directory::employee_of_membership(&mut tx, caller.principal.membership_id)
                .await?;
        let facts = match employee {
            Some(id) => people::letters::letter_facts(&mut tx, id, today).await?,
            None => None,
        };
        tx.commit().await?;
        (employee, facts)
    };
    let Some(employee) = employee else {
        return Ok(MySummary {
            employee_id: None,
            employee_code: None,
            full_name_ar: None,
            full_name_en: None,
            as_of,
            leave_balances: None,
            attendance_today: None,
            pending_requests: None,
            custody_open: None,
            custody_unacknowledged: None,
            open_violations: None,
            latest_payslip: None,
            recent_letters: None,
        });
    };

    // T-0156: the sections are independent reads, each through its module's own service and
    // transaction (unchanged). They run ONE AFTER THE OTHER on purpose (claude-qa review of #385):
    // running them concurrently took up to 7 pool connections per request (pool 10), which two
    // employees opening the home page together could exhaust, for ~4 ms gain. The caller's grants
    // are read once per request (per-request cache, access crate), so the sections do not read
    // them again. Errors: a 403/404 section is null and any other error fails the summary.
    let attendance_module = module.attendance();
    let approvals = approvals::Approvals::new(
        module.database.clone(),
        Arc::new(people::directory::PeopleDirectory),
        module.clock.clone(),
    );
    let custody = Custody::new(module.database.clone(), module.clock.clone());
    let discipline = Discipline::new(module.database.clone(), module.clock.clone());
    let payroll_module = module.payroll();
    let letters_module = Letters::new(module.database.clone(), module.clock.clone());
    let (count_page, one_page, letters_page) =
        (page(COUNT_LIMIT)?, page(1)?, page(RECENT_LETTERS)?);
    let leave_balances = optional(leave::balances::get(&leave, caller, employee, None).await)?;
    let punches = optional(
        attendance::punches::list(
            &attendance_module,
            caller,
            employee,
            as_of,
            as_of,
            &count_page,
        )
        .await,
    )?;
    let mine = optional(approvals::requests::list_mine(&approvals, caller, &count_page).await)?;
    let open_custody = optional(
        custody::assignments::list(
            &custody,
            caller,
            AssignmentFilter {
                employee_id: Some(employee),
                status: Some(AssignmentStatus::Open),
                ..AssignmentFilter::default()
            },
            &count_page,
        )
        .await,
    )?;
    let open_violations = optional(
        discipline::violations::list_own(
            &discipline,
            caller,
            Some(ViolationStatus::PendingApproval),
            &count_page,
        )
        .await,
    )?
    .map(|p| count(p.items.len()));
    let latest_payslip =
        optional(payroll::payslips::list_own(&payroll_module, caller, &one_page).await)?
            .and_then(|p| p.items.into_iter().next());
    let recent_letters = optional(
        letters::letters::list(
            &letters_module,
            caller,
            LetterFilter {
                employee_id: Some(employee),
                status: None,
            },
            &letters_page,
        )
        .await,
    )?
    .map(|p| p.items);

    let attendance_today = punches.map(|punches| {
        let first_in = punches
            .items
            .iter()
            .find(|p| p.direction == attendance::compute::PunchDirection::In)
            .map(|p| p.punched_at);
        let last_out = punches
            .items
            .iter()
            .rev()
            .find(|p| p.direction == attendance::compute::PunchDirection::Out)
            .map(|p| p.punched_at);
        AttendanceToday {
            date: as_of,
            punch_count: count(punches.items.len()),
            first_in,
            last_out,
        }
    });

    let pending_requests = mine.map(|mine| {
        count(
            mine.items
                .iter()
                .filter(|r| {
                    matches!(
                        r.status,
                        approvals::requests::RequestStatus::InApproval
                            | approvals::requests::RequestStatus::Returned
                    )
                })
                .count(),
        )
    });

    let custody_open = open_custody.as_ref().map(|p| count(p.items.len()));
    let custody_unacknowledged = open_custody
        .as_ref()
        .map(|p| count(p.items.iter().filter(|a| !a.acknowledged).count()));

    Ok(MySummary {
        employee_id: Some(employee),
        employee_code: facts.as_ref().map(|f| f.employee_code.clone()),
        full_name_ar: facts.as_ref().map(|f| f.full_name_ar.clone()),
        full_name_en: facts.as_ref().map(|f| f.full_name_en.clone()),
        as_of,
        leave_balances,
        attendance_today,
        pending_requests,
        custody_open,
        custody_unacknowledged,
        open_violations,
        latest_payslip,
        recent_letters,
    })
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
                .all(|def| def.permission.module() == "selfservice")
        );
    }

    #[test]
    fn only_forbidden_and_not_found_hide_a_section() {
        assert_eq!(optional::<i32>(Err(AppError::not_found())).unwrap(), None);
        assert_eq!(
            optional::<i32>(Err(access::AccessDenied.into())).unwrap(),
            None
        );
        assert!(optional::<i32>(Err(AppError::internal())).is_err());
        assert_eq!(optional(Ok(3)).unwrap(), Some(3));
    }
}
