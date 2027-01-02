//! T-0094: every default role × every endpoint through the real router, the real permission check
//! (`access::RoleAccess`) and PostgreSQL. The expected table below IS the reviewed default policy:
//! change it only together with the `PERMISSIONS` declarations. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use access::testing::{member, member_with_role, set_membership_status, tenant_with_roles};
use access::{DataScope, DefaultRole, Principal};
use api::routes::PERMISSION_REGISTRY;
use common::matrix::{Case, assert_covers_every_operation, check, check_hidden};
use db::testing::TestDb;
use kernel::TenantContext;
use serde_json::{Value, json};
use uuid::Uuid;

/// T-0244 S5: `payroll::runs::create`, also behind an earlier month that is still open (409 PREVIOUS_UNCLOSED) or
/// before the latest month (409 EARLIER_THAN_LATEST). These tests need several open months at once, or build months
/// newest first, as a reopened month or the release before S5 leaves them; such a run is written as `runs::create`
/// writes it. Every other answer is passed on.
async fn create_run(
    module: &payroll::Payroll,
    by: &access::Caller<'_>,
    meta: &audit::RequestMeta,
    input: &payroll::runs::PayrollRunInput,
) -> Result<payroll::runs::PayrollRun, kernel::AppError> {
    match payroll::runs::create(module, by, meta, input).await {
        Err(error)
            if error.details.first().is_some_and(|detail| {
                detail.code == "PREVIOUS_UNCLOSED" || detail.code == "EARLIER_THAN_LATEST"
            }) =>
        {
            let tenant = by.principal.tenant;
            let mut tx = module.database().begin_tenant(&tenant).await.unwrap();
            let id: uuid::Uuid = sqlx::query_scalar(
                "INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end, created_by_membership_id) \
                 SELECT $1, $2, m.d, (m.d + interval '1 month - 1 day')::date, $4 FROM (SELECT $3::date AS d) m RETURNING id",
            )
            .bind(*tenant.tenant_id.as_uuid())
            .bind(input.legal_entity_id)
            .bind(format!("{}-01", input.month))
            .bind(by.principal.membership_id)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            tx.commit().await.unwrap();
            payroll::runs::get(module, by, id).await
        }
        other => other,
    }
}

const OWNER: &[&str] = &["owner"];
const ADMINS: &[&str] = &["owner", "hr_admin"];
const HR: &[&str] = &["owner", "hr_admin", "hr_officer"];
const EVERYONE: &[&str] = &["owner", "hr_admin", "hr_officer", "manager", "employee"];
/// T-0299: who may report a violation.
const HR_AND_MANAGER: &[&str] = &["owner", "hr_admin", "hr_officer", "manager"];
const NOBODY: &[&str] = &[];

/// Endpoints with no permission code: no authentication (`/health`, `/openapi.json`), or the
/// session endpoints that start / end a session (T-0093; tested in `tests/auth_api.rs`).
const PUBLIC: [(&str, &str); 9] = [
    ("GET", "/health"),
    // T-0123: the public check of a printed letter (tested in crates/letters tests/letters_db.rs).
    ("GET", "/v1/letters/verify/{code}"),
    ("GET", "/openapi.json"),
    ("POST", "/v1/auth/login"),
    ("POST", "/v1/auth/callback"),
    // T-0093 part 3: the start of an invite acceptance (pre-session; tested in tests/invites_api.rs).
    ("POST", "/v1/auth/invite"),
    ("GET", "/v1/auth/session"),
    ("POST", "/v1/auth/switch"),
    ("POST", "/v1/auth/logout"),
];

/// T-0126: the self-service operations that need the CALLER to be linked to an employee with a
/// payslip of a locked run (the matrix members are linked to no employee, so these answer 404
/// here). Their every-role × endpoint table, with the callers refused everywhere, is
/// `tests/me_api.rs`.
const SELF_LINKED: [(&str, &str); 26] = [
    // T-0154 B3: one's OWN objection to a charge (404 for anyone else's), and its answer by another
    // person than the one who decided; tested in crates/payroll tests/custody_damage_db.rs.
    ("POST", "/v1/custody/damage-cases/{case_id}/seen"),
    ("POST", "/v1/custody/damage-cases/{case_id}/objection"),
    (
        "POST",
        "/v1/custody/damage-cases/{case_id}/objection/withdraw",
    ),
    (
        "POST",
        "/v1/custody/damage-cases/{case_id}/objection/answer",
    ),
    // T-0228: one's OWN answer about a loan (403 for anyone else who may read it, 404 out of reach: T-0233), and HR's question, which needs an employee
    // with a user; both with every refused caller in crates/eos tests/loans_lifecycle_db.rs.
    ("POST", "/v1/loans/{loan_id}/consent"),
    ("POST", "/v1/loans/{loan_id}/consent/ask"),
    // T-0150: the answer whether one's OWN salary arrived; tested with linked employees in me_api.rs.
    ("POST", "/v1/me/payslips/{run_id}/receipt"),
    // T-0154 B2: one's OWN request for an item or its return, and one's OWN objection to a hand-over
    // (403 for anyone else's); tested with a linked employee in crates/custody
    // tests/custody_lifecycle_db.rs.
    ("POST", "/v1/custody/requests"),
    ("POST", "/v1/custody/assignments/{assignment_id}/dispute"),
    // T-0154: a change request on one's OWN repaying loan (403 for anyone else's); tested with a
    // linked employee in crates/eos tests/loans_lifecycle_db.rs.
    ("POST", "/v1/loans/{loan_id}/change-requests"),
    // T-0196: withdrawing one's OWN approved early payment (403 for anyone else's); same test file.
    (
        "POST",
        "/v1/loans/{loan_id}/change-requests/{request_id}/withdraw",
    ),
    // T-0144: the caller's own schedule (404 when not linked); tested with a linked employee in
    // crates/attendance tests/roster_db.rs.
    ("GET", "/v1/me/schedule"),
    // T-0149: the caller's own attendance month (404 when not linked); tested with linked employees
    // in crates/attendance tests/sheet_confirm_db.rs.
    ("GET", "/v1/me/attendance-months/{month}"),
    ("GET", "/v1/me/payslips/{run_id}"),
    ("GET", "/v1/me/payslips/{run_id}/pdf"),
    // T-0142: one's OWN violation case (404 for anyone else's); tested with linked employees in
    // crates/discipline tests/employee_side_db.rs.
    ("GET", "/v1/me/violations/{violation_id}"),
    ("POST", "/v1/me/violations/{violation_id}/statement"),
    ("POST", "/v1/me/violations/{violation_id}/acknowledge"),
    ("POST", "/v1/me/violations/{violation_id}/objection"),
    (
        "POST",
        "/v1/me/violations/{violation_id}/objection/withdraw",
    ),
    ("GET", "/v1/me/violations/{violation_id}/timeline"),
    // T-0242 S2: one's OWN check-in / check-out (404 when not linked), which also reads the session's client kind (the
    // matrix injects a principal without a session); tested with linked employees and real sessions in
    // crates/attendance tests/self_punch_db.rs and tests/self_punch_api.rs.
    ("GET", "/v1/me/punch-status"),
    ("POST", "/v1/me/punches"),
    // T-0265 S1b: one's OWN punch reminder mutes (404 when not linked); tested with linked employees in
    // crates/attendance tests/punch_reminders_db.rs.
    ("GET", "/v1/me/punch-reminders"),
    ("PUT", "/v1/me/punch-reminders"),
    (
        "POST",
        "/v1/me/privacy-notices/{notice_key}/acknowledgements",
    ),
];

/// T-0093 part 3: invitations (they need sign-in configured: the matrix router has none, and
/// sending one calls the Keycloak provisioning client) and membership deactivate / reactivate
/// (each succeeds once per target). Every default role and the refusals are tested in
/// tests/invites_api.rs against a fake Keycloak.
const INVITES_ELSEWHERE: [(&str, &str); 6] = [
    ("GET", "/v1/access/invites"),
    ("POST", "/v1/access/invites"),
    ("POST", "/v1/access/invites/{invite_id}/resend"),
    ("POST", "/v1/access/invites/{invite_id}/revoke"),
    ("POST", "/v1/access/users/{membership_id}/deactivate"),
    ("POST", "/v1/access/users/{membership_id}/reactivate"),
];

/// T-0264 S1: the new hire's own file. The HR side per draft needs sign-in configured (the
/// invitation goes through the Keycloak provisioning client) and a draft that is deleted by
/// finishing; the company's form and the person's own routes need a pre-hire session (a member has
/// no space: 404). Every default role, another company, another new hire and the session gate are
/// tested in tests/prehire_api.rs; the DB rules in crates/people tests/prehire_db.rs. S2: HR's
/// review, send back and publish need a SUBMITTED space (a joined person who sent his file), and the
/// papers an employee brought need a published one; every role and refusal in crates/people
/// tests/prehire_review_db.rs, the session gate in tests/prehire_api.rs.
const PREHIRE_ELSEWHERE: [(&str, &str); 15] = [
    ("GET", "/v1/people/prehire-form"),
    ("PUT", "/v1/people/prehire-form"),
    ("GET", "/v1/people/employee-drafts/{draft_id}/prehire"),
    (
        "POST",
        "/v1/people/employee-drafts/{draft_id}/prehire/invite",
    ),
    (
        "POST",
        "/v1/people/employee-drafts/{draft_id}/prehire/resend",
    ),
    (
        "POST",
        "/v1/people/employee-drafts/{draft_id}/prehire/cancel",
    ),
    ("GET", "/v1/prehire/me"),
    ("POST", "/v1/prehire/me/privacy"),
    ("PUT", "/v1/prehire/me/submission"),
    ("POST", "/v1/prehire/me/submit"),
    (
        "GET",
        "/v1/people/employee-drafts/{draft_id}/prehire/review",
    ),
    (
        "PUT",
        "/v1/people/employee-drafts/{draft_id}/prehire/review/{section}",
    ),
    (
        "POST",
        "/v1/people/employee-drafts/{draft_id}/prehire/return",
    ),
    (
        "POST",
        "/v1/people/employee-drafts/{draft_id}/prehire/publish",
    ),
    ("GET", "/v1/people/employees/{employee_id}/hire-papers"),
];

/// T-0242 S2: the kept coordinates of ONE punch outside every fence (HR admin with `time.punch_position.read` and a
/// reach on the employee; a manager without the right: 403; out of reach, other company, none kept: 404). The matrix
/// fixture keeps no position; every role is tested in crates/attendance tests/self_punch_db.rs.
const PUNCH_POSITION_KEPT: [(&str, &str); 1] = [("GET", "/v1/time/punches/{punch_id}/position")];

/// T-0242 S3: phone binding. The caller's OWN phones, binding request and its withdrawal (404 when not linked; they
/// read the session's device check, which the matrix's injected principal has not), and HR's list and release of an
/// employee's phone (`time.device.manage` with a reach on the employee, who needs a bound phone). Every role is tested
/// in crates/attendance tests/devices_db.rs; the gate and real sessions in tests/device_gate_api.rs.
const DEVICES_ELSEWHERE: [(&str, &str); 5] = [
    ("GET", "/v1/me/devices"),
    ("POST", "/v1/me/devices/binding-requests"),
    ("DELETE", "/v1/me/devices/binding-requests/{request_id}"),
    ("GET", "/v1/time/employees/{employee_id}/devices"),
    (
        "POST",
        "/v1/time/employees/{employee_id}/devices/{device_id}/release",
    ),
];

/// T-0257 S1: the caller's OWN resignation request and its withdrawal (they need a linked employee file and the kind
/// switched on with a chain: the matrix's injected principal has no file), and HR's read of one request (needs one).
/// Every role and refusal is tested in crates/eos tests/resignations_db.rs.
const RESIGNATION_ELSEWHERE: [(&str, &str); 3] = [
    ("POST", "/v1/me/resignation-requests"),
    ("POST", "/v1/me/resignation-requests/{request_id}/withdraw"),
    ("GET", "/v1/eos/resignation-requests/{request_id}"),
];

/// T-0142: operations on an objection, which needs an APPROVED violation of a LINKED employee who
/// objected (the matrix fixture has none). Permission, scope, self-decision and recorder refusals
/// are tested in crates/discipline tests/employee_side_db.rs.
const OBJECTION_OWNED: [(&str, &str); 2] = [
    ("GET", "/v1/discipline/objections/{objection_id}"),
    ("POST", "/v1/discipline/objections/{objection_id}/decision"),
];

/// T-0299: the exemption needs an APPROVED penalty and succeeds once; T-0327: HR says once that he was told, when the
/// company chose that HR tells him. Permission, scope and his own penalty are tested in
/// crates/discipline tests/employee_side_db.rs.
const EXEMPTION_ONCE: [(&str, &str); 2] = [
    ("POST", "/v1/discipline/violations/{violation_id}/exemption"),
    ("POST", "/v1/discipline/violations/{violation_id}/told"),
];

/// T-0299: one report, read by who sent it and its path, changed only while it is returned. Tested per person in
/// crates/discipline tests/employee_side_db.rs.
const REPORT_ELSEWHERE: [(&str, &str); 2] = [
    ("GET", "/v1/discipline/reports/{report_id}"),
    ("PUT", "/v1/discipline/reports/{report_id}"),
];

/// T-0149: operations that succeed once per sheet or difference (confirm with the numbers just read,
/// reopen, settle), so no second role could get a 2xx here, and reading one difference, which needs
/// one. They are tested per role in crates/attendance tests/sheet_confirm_db.rs. T-0231 slice 2: moving an ADDED
/// difference (needs one added to a salary) is tested in crates/payroll tests/sheet_pay_db.rs.
const SHEET_ONCE: [(&str, &str); 5] = [
    ("POST", "/v1/time/sheets/{legal_entity_id}/{month}/confirm"),
    ("POST", "/v1/time/sheets/{legal_entity_id}/{month}/reopen"),
    ("GET", "/v1/time/sheet-differences/{difference_id}"),
    ("POST", "/v1/time/sheet-differences/{difference_id}/decide"),
    ("POST", "/v1/time/sheet-differences/{difference_id}/move"),
];

/// T-0154 (s486-1): operations on ONE custody assignment or request that a manager and an employee may
/// use for the people in their reach. The fixture employee is nobody's own and in no team, so to them
/// the record does not exist: 404, not the 403 of a missing right.
const CUSTODY_HIDDEN: [(&str, &str); 6] = [
    ("GET", "/v1/custody/damage-cases/{case_id}"),
    ("GET", "/v1/custody/assignments/{assignment_id}"),
    (
        "POST",
        "/v1/custody/assignments/{assignment_id}/acknowledge",
    ),
    ("GET", "/v1/custody/assignments/{assignment_id}/receipt/pdf"),
    ("GET", "/v1/custody/requests/{request_id}"),
    ("POST", "/v1/custody/requests/{request_id}/cancel"),
];

/// T-0233 (s547-2): the consent question of ONE loan, for a role that reads loans of other people but not of the
/// fixture employee (manager: TEAM, employee: SELF; he is in no team and nobody's own): the loan does not exist
/// for him, 404, like `CUSTODY_HIDDEN`. A caller with no loan right at all still gets 403 (tested in
/// `callers_without_a_usable_membership_are_refused_everywhere`).
const LOAN_HIDDEN: [(&str, &str); 1] = [("GET", "/v1/loans/{loan_id}/consent")];

/// T-0242 (security review): the effective location policy of an employee out of the caller's reach (manager: TEAM,
/// employee: SELF; the fixture employee is in no team and nobody's own) does not exist for him: 404, like `LOAN_HIDDEN`.
const PUNCH_POLICY_HIDDEN: [(&str, &str); 1] = [(
    "GET",
    "/v1/time/employees/{employee_id}/punch-policy/effective",
)];

/// T-0148: operations on ONE task / series / template / rule. Who may act depends on the caller's
/// relation to that task (assignee, creator, pool member, reach on its subject — D3, D5, D6), so
/// they are tested per relation in crates/tasks tests/tasks_db.rs (every role gets 403 / 404 there
/// as expected). A new task's assignee must be in the caller's reach, so createTask is there too.
const TASK_OWNED: [(&str, &str); 24] = [
    ("POST", "/v1/tasks"),
    ("GET", "/v1/tasks/{task_id}"),
    ("PATCH", "/v1/tasks/{task_id}"),
    ("POST", "/v1/tasks/{task_id}/take"),
    ("POST", "/v1/tasks/{task_id}/start"),
    ("POST", "/v1/tasks/{task_id}/wait"),
    ("POST", "/v1/tasks/{task_id}/done"),
    ("POST", "/v1/tasks/{task_id}/reopen"),
    ("POST", "/v1/tasks/{task_id}/cancel"),
    ("POST", "/v1/tasks/{task_id}/close-unproven"),
    ("POST", "/v1/tasks/{task_id}/remind"),
    ("POST", "/v1/tasks/{task_id}/reassign"),
    ("PUT", "/v1/tasks/{task_id}/checklist"),
    ("PATCH", "/v1/tasks/{task_id}/checklist/{item_id}"),
    ("GET", "/v1/tasks/{task_id}/comments"),
    ("POST", "/v1/tasks/{task_id}/comments"),
    ("PATCH", "/v1/tasks/{task_id}/comments/{comment_id}"),
    ("DELETE", "/v1/tasks/{task_id}/comments/{comment_id}"),
    ("GET", "/v1/tasks/{task_id}/events"),
    ("POST", "/v1/task-series/{series_id}/stop"),
    ("PUT", "/v1/task-templates/{template_id}"),
    ("POST", "/v1/task-templates/{template_id}/archive"),
    ("PUT", "/v1/task-rules/{rule_id}"),
    // T-0199 D8: the requester and the deciders of one request; tested in tests/workflow_db.rs.
    ("GET", "/v1/task-progress"),
];

/// T-0258 S1: an exit plan is changed by id, and the match is asked about an employee; an unknown id is a 404 for
/// everyone. `tasks.rule.manage` for each of them (403 for an HR officer, a manager and an employee), the 404 for
/// another company's plan or employee and every 409 are tested in crates/tasks tests/exit_plans_db.rs.
const EXIT_PLAN_OWNED: [(&str, &str); 6] = [
    ("GET", "/v1/exit-plans/{plan_id}"),
    ("PUT", "/v1/exit-plans/{plan_id}"),
    ("POST", "/v1/exit-plans/{plan_id}/status"),
    ("POST", "/v1/exit-plans/{plan_id}/default"),
    ("POST", "/v1/exit-plans/{plan_id}/duplicate"),
    ("GET", "/v1/exit-plan-match"),
];

/// T-0209: a task of the company is changed by id with the version it has, and so are the tasks of a path, so no second
/// role could get a 2xx here. `tasks.rule.manage` for each of them (403 for everybody else, 404 for another company's) is
/// tested in crates/tasks tests/company_tasks_db.rs.
const COMPANY_TASK_OWNED: [(&str, &str); 4] = [
    ("PUT", "/v1/company-tasks/{task_id}"),
    ("DELETE", "/v1/company-tasks/{task_id}"),
    ("POST", "/v1/company-tasks/{task_id}/active"),
    ("PUT", "/v1/approvals/chains/{chain_id}/tasks"),
];

/// T-0236: a path is removed once, so no second role could get a 2xx here. Who may (owner, hr_admin; 403 for everybody else, 404
/// for another company's) is tested in crates/approvals tests/approvals_db.rs.
const CHAIN_REMOVED_ONCE: [(&str, &str); 1] = [("DELETE", "/v1/approvals/chains/{chain_id}")];

/// T-0206: what succeeds once per request and day (the reminder) or per waiting step (taking it over),
/// so no second role could get a 2xx here. Who may is tested in crates/reports tests/all_requests_db.rs.
const REMIND_ONCE: [(&str, &str); 3] = [
    ("POST", "/v1/approvals/requests/{request_id}/remind"),
    ("POST", "/v1/approvals/requests/{request_id}/hand-over"),
    ("POST", "/v1/approvals/requests/{request_id}/decide-for"),
];

/// T-0290 S-SHEET: each succeeds once per settlement (asked for, then decided, or handed over while nobody can confirm it), so no
/// second role could get a 2xx here. Who may is tested in crates/eos tests/settlement_sheet.
const SETTLEMENT_SHEET_ONCE: [(&str, &str); 4] = [
    (
        "POST",
        "/v1/eos/settlements/{settlement_id}/attendance-sheet",
    ),
    (
        "POST",
        "/v1/eos/settlements/{settlement_id}/attendance-sheet/confirm",
    ),
    (
        "POST",
        "/v1/eos/settlements/{settlement_id}/attendance-sheet/dismiss",
    ),
    (
        "POST",
        "/v1/eos/settlements/{settlement_id}/attendance-sheet/hand-over",
    ),
];

/// T-0278: the reminder needs a company that pays from the confirmed sheet (the fixture pays from the live days: 409).
/// Every default role: `only_the_payroll_manager_reminds_about_the_attendance_sheet` below; the rest of its rules in
/// crates/payroll tests/attendance_reminder_db.rs.
const SHEET_REMINDER_ELSEWHERE: [(&str, &str); 1] =
    [("POST", "/v1/payroll/runs/{run_id}/attendance/remind")];

/// T-0111: a file belongs to a record of another module, and that module decides (`FileOwner`), so
/// there is no permission code to put in a row. Tested per relation, for another person and for
/// another company in crates/files tests/files_db.rs.
const FILE_OWNED: [(&str, &str); 8] = [
    ("GET", "/v1/files"),
    ("POST", "/v1/files"),
    ("GET", "/v1/files/{file_id}"),
    ("DELETE", "/v1/files/{file_id}"),
    ("PUT", "/v1/files/{file_id}/content"),
    ("POST", "/v1/files/{file_id}/check"),
    ("POST", "/v1/files/{file_id}/links"),
    ("GET", "/v1/files/links/{token}"),
];

/// T-0170: the three calls that carry an Excel file (raw bytes, not JSON): every default role, another
/// company and a member without a role are in tests/payroll_entry_file_api.rs.
const ENTRY_FILE_OWNED: [(&str, &str); 3] = [
    ("POST", "/v1/payroll/runs/{run_id}/entries-excel"),
    ("POST", "/v1/payroll/runs/{run_id}/entries-excel/check"),
    ("POST", "/v1/payroll/runs/{run_id}/entries-excel/refused"),
];

/// T-0261: a transfer is made of people with an account on file, and the shared employee has none. Every default role (owner,
/// hr_admin allowed through `payroll.run.manage`; hr_officer, manager, employee 403) and another company (404) are in
/// crates/payroll tests/payment_transfers/mod.rs.
const TRANSFERS_ELSEWHERE: [(&str, &str); 1] = [("POST", "/v1/payroll/runs/{run_id}/transfers")];

/// T-0244 S5: skipping a month and taking it back, and what the skip gave back (0105). A skip needs the latest month of
/// the legal entity without entries, and once skipped every case after it would meet another month order, so the
/// shared fixture has no such run (and so no item to close). Every default role (owner, hr_admin allowed through
/// `payroll.run.manage`; hr_officer, manager, employee 403) and another company (404) are in crates/payroll
/// tests/month_order_db.rs and tests/skip_items_db.rs.
const MONTH_ORDER_ELSEWHERE: [(&str, &str); 4] = [
    ("POST", "/v1/payroll/runs/{run_id}/skip"),
    ("POST", "/v1/payroll/runs/{run_id}/unskip"),
    ("GET", "/v1/payroll/runs/{run_id}/skip-items"),
    (
        "POST",
        "/v1/payroll/runs/{run_id}/skip-items/{item_id}/close",
    ),
];

/// T-0280 S7: a decision needs somebody with a month since he joined whose run was locked without him, an open run, and the `check`
/// of what was shown. Every default role (owner, hr_admin allowed through `payroll.run.edit_amounts`; hr_officer, manager, employee
/// 403) and another company (404) are in crates/payroll tests/late_joiners_db.rs.
const LATE_JOINERS_ELSEWHERE: [(&str, &str); 2] = [
    (
        "POST",
        "/v1/payroll/runs/{run_id}/late-joiners/{employee_id}/decision",
    ),
    (
        "POST",
        "/v1/payroll/runs/{run_id}/late-joiners/{employee_id}/take-back",
    ),
];

/// T-0294: an answer needs a locked payslip with a later unpaid leave and the `check` of what was read. Every default role (owner and
/// hr_admin allowed through `payroll.run.manage`; hr_officer, manager, employee 403), himself and another company (404) are in
/// crates/payroll tests/sheet_pay_db.rs.
const LATE_UNPAID_LEAVE_ELSEWHERE: [(&str, &str); 2] = [
    (
        "PUT",
        "/v1/payroll/late-unpaid-leave/{run_id}/{employee_id}/left",
    ),
    (
        "DELETE",
        "/v1/payroll/late-unpaid-leave/{run_id}/{employee_id}/left",
    ),
];

/// T-0280 S7 (q1086-7): an answer needs a leaver with a month whose run was locked without him. Every default role (owner and hr_admin
/// allowed through `eos.settlement.manage`; hr_officer, manager, employee 403), himself and another company (404) are in crates/eos
/// tests/owed_months.
const OWED_MONTHS_ELSEWHERE: [(&str, &str); 1] = [(
    "PUT",
    "/v1/eos/settlements/{settlement_id}/earlier-months/{month}",
)];

/// T-0290: a choice needs a leaver with a changed day of a paid month. Every default role (owner and hr_admin allowed through
/// `eos.settlement.manage`; hr_officer, manager, employee 403), himself and another company (404) are in crates/eos
/// tests/settlement_attendance.
const SETTLEMENT_DIFFERENCES_ELSEWHERE: [(&str, &str); 1] = [(
    "PUT",
    "/v1/eos/settlements/{settlement_id}/attendance-differences/{difference_id}",
)];

/// T-0290 S-F1: a decision needs a leaver with a month no run has paid, and the amount that was shown. Every default role (owner and
/// hr_admin allowed through `eos.settlement.manage`; hr_officer, manager, employee 403), himself and another company (404) are in
/// crates/eos tests/last_salary_db.rs.
const SETTLEMENT_SALARY_ELSEWHERE: [(&str, &str); 1] = [(
    "PUT",
    "/v1/eos/settlements/{settlement_id}/salary-months/{month}",
)];

/// T-0278 S0: a salary change needs the version read just before it, so one body fits one caller only. Every default role
/// (owner, hr_admin and hr_officer allowed through `people.employee.write` + `payroll.run.read`; manager, employee 403)
/// and another company (404) are in crates/payroll tests/salary_db.rs.
const SALARY_CHANGE_ELSEWHERE: [(&str, &str); 2] = [
    ("POST", "/v1/payroll/employees/{employee_id}/salary-changes"),
    (
        "POST",
        "/v1/payroll/employees/{employee_id}/salary-changes/preview",
    ),
];

/// T-0280 S2: a name exists once, and a deleted item is gone or waits to be put back once, so one request fits one caller only. Every default role (owner,
/// hr_admin allowed through `payroll.component.manage`; hr_officer, manager, employee 403) and another company (404) are in
/// crates/payroll tests/pay_items_db.rs.
const PAY_ITEMS_ELSEWHERE: [(&str, &str); 3] = [
    ("POST", "/v1/payroll/pay-items"),
    ("DELETE", "/v1/payroll/pay-items/{kind}/{code}"),
    ("POST", "/v1/payroll/pay-items/{kind}/{code}/restore"),
];

/// T-0282: the version that was read fits one change only. Every default role (owner, hr_admin allowed through
/// `payroll.component.manage`; hr_officer, manager, employee 403) and another company are in crates/payroll
/// tests/ticket_policy_db.rs.
const TICKET_POLICY_ELSEWHERE: [(&str, &str); 2] = [
    ("PUT", "/v1/payroll/ticket-policy"),
    ("PUT", "/v1/payroll/ticket-policy/costs/{nationality}"),
];

/// T-0283: a name exists once, a version fits one change, and the matrix knows no policy. Every default role (owner, hr_admin
/// allowed through `payroll.component.manage`; hr_officer, manager, employee 403) and another company (404) are in
/// crates/payroll tests/trip_policies_db.rs.
const TRIP_POLICIES_ELSEWHERE: [(&str, &str); 5] = [
    ("POST", "/v1/payroll/trip-policies"),
    ("GET", "/v1/payroll/trip-policies/{policy_id}"),
    ("PUT", "/v1/payroll/trip-policies/{policy_id}"),
    ("DELETE", "/v1/payroll/trip-policies/{policy_id}"),
    ("POST", "/v1/payroll/trip-cities"),
];

/// T-0285: as the trip policies. In crates/payroll tests/hour_policies_db.rs.
const HOUR_POLICIES_ELSEWHERE: [(&str, &str); 3] = [
    ("POST", "/v1/payroll/hour-policies"),
    ("PUT", "/v1/payroll/hour-policies/{policy_id}"),
    ("DELETE", "/v1/payroll/hour-policies/{policy_id}"),
];

/// T-0279 S4: a name exists once, and a deleted type is gone, so one request fits one caller only. Who may (owner, hr_admin;
/// hr_officer, employee 403) and another company (404) are in crates/eos tests/loan_types.
const LOAN_TYPES_ELSEWHERE: [(&str, &str); 2] = [
    ("POST", "/v1/loan-types"),
    ("DELETE", "/v1/loan-types/{loan_type_id}"),
];

/// T-0262 S2: the two calls that carry a roster Excel file (raw bytes, not JSON): every default role, another
/// company and a member without a role are in tests/roster_import_api.rs.
const ROSTER_FILE_OWNED: [(&str, &str); 2] = [
    ("POST", "/v1/time/roster/import"),
    ("POST", "/v1/time/roster/import/rejected"),
];

/// T-0151 S1: the three calls that carry an employee file-update Excel file (raw bytes, not JSON): every
/// default role, another company and a member without a role are in tests/file_update_api.rs.
const FILE_UPDATE_OWNED: [(&str, &str); 3] = [
    ("POST", "/v1/people/employees/file-update/check"),
    ("POST", "/v1/people/employees/file-update/commit"),
    ("POST", "/v1/people/employees/file-update/rejected"),
];

/// T-0210: one half-entered person, deleted by finishing and by discarding, so no second role could get a
/// 2xx here. Every role, a colleague and another company are in crates/people tests/drafts_db.rs.
const DRAFT_OWNED: [(&str, &str); 4] = [
    ("GET", "/v1/people/employee-drafts/{draft_id}"),
    ("PUT", "/v1/people/employee-drafts/{draft_id}"),
    ("DELETE", "/v1/people/employee-drafts/{draft_id}"),
    ("POST", "/v1/people/employee-drafts/{draft_id}/finish"),
];

/// T-0239: a saved view of the employee list is changed and deleted only by its owner (another
/// person's private view = 404, a shared one = 403), so no second role could get a 2xx on one view.
/// The owner, a colleague, a reader without the company-wide write right and another company are in
/// crates/people tests/employee_list_db.rs.
const VIEW_OWNED: [(&str, &str); 2] = [
    ("PUT", "/v1/people/employee-views/{view_id}"),
    ("DELETE", "/v1/people/employee-views/{view_id}"),
];

/// T-0148: the task lists, counts and report, the bulk bar (a task of nobody answers 200 with a
/// per-id NOT_FOUND), templates and rules. Every tasks endpoint first needs `tasks.task.create`
/// (every default role), so a member without a role is refused everywhere.
fn tasks_cases() -> Vec<Case> {
    let case = |method, template, uri: &str, body, allowed| Case {
        method,
        template,
        uri: uri.to_owned(),
        body,
        allowed,
    };
    vec![
        case("GET", "/v1/tasks", "/v1/tasks?view=MINE", None, EVERYONE),
        case(
            "GET",
            "/v1/tasks/assignees",
            "/v1/tasks/assignees",
            None,
            EVERYONE,
        ),
        case(
            "GET",
            "/v1/tasks/summary",
            "/v1/tasks/summary",
            None,
            EVERYONE,
        ),
        case("GET", "/v1/tasks/report", "/v1/tasks/report", None, HR),
        case(
            "POST",
            "/v1/tasks/bulk",
            "/v1/tasks/bulk",
            Some(
                json!({"ids": [Uuid::now_v7()], "action": "CANCEL", "reason": "Synthetic matrix cancel"}),
            ),
            EVERYONE,
        ),
        case(
            "GET",
            "/v1/task-templates",
            "/v1/task-templates",
            None,
            EVERYONE,
        ),
        case(
            "POST",
            "/v1/task-templates",
            "/v1/task-templates",
            Some(
                json!({"name_ar": "قالب تجريبي", "name_en": "Synthetic template", "title_pattern": "Synthetic {employee}"}),
            ),
            ADMINS,
        ),
        case("GET", "/v1/task-rules", "/v1/task-rules", None, ADMINS),
        case(
            "GET",
            "/v1/task-rule-runs",
            "/v1/task-rule-runs?limit=10",
            None,
            ADMINS,
        ),
        case(
            "POST",
            "/v1/task-rules",
            "/v1/task-rules",
            Some(json!({
                "event_code": "REQUEST_APPROVED", "name_ar": "قاعدة تجريبية", "name_en": "Synthetic rule",
                "lines": [{"title": "Synthetic follow-up", "assignee": {"kind": "SUBJECT"},
                           "due": {"kind": "AFTER_EVENT", "days": 3}}]
            })),
            ADMINS,
        ),
        // T-0258 S1: exit plans follow `tasks.rule.manage`.
        case("GET", "/v1/exit-plans", "/v1/exit-plans", None, ADMINS),
        case(
            "POST",
            "/v1/exit-plans",
            "/v1/exit-plans",
            Some(json!({
                "name_ar": "خطة خروج تجريبية", "name_en": "Synthetic exit plan",
                "lines": [{"title": "Synthetic clearance", "assignee": {"kind": "SUBJECT_MANAGER"},
                           "due": {"kind": "AFTER_EVENT", "days": 3}}]
            })),
            ADMINS,
        ),
    ]
}

/// T-0126: `/v1/me/*` that answer for any member holding the self-service permissions, linked or
/// not (an unlinked member gets empty answers): every default role (`selfservice.summary.read`,
/// `payroll.payslip.read_own`, `discipline.violation.read`); the callers without a usable
/// membership are refused.
fn me_cases() -> Vec<Case> {
    let case = |template: &'static str, uri: &str| Case {
        method: "GET",
        template,
        uri: uri.to_owned(),
        body: None,
        allowed: EVERYONE,
    };
    vec![
        case("/v1/me/summary", "/v1/me/summary"),
        case("/v1/me/payslips", "/v1/me/payslips?limit=10"),
        case(
            "/v1/me/violations",
            "/v1/me/violations?status=PENDING_APPROVAL",
        ),
        // T-0140: the own reporting line (empty for an unlinked member).
        case("/v1/people/team", "/v1/people/team"),
    ]
}

/// T-0130: own notifications need `alerts.notification.read_own` (every default role; the callers
/// without a usable membership are refused). The alert settings are company settings:
/// `platform.settings.read` (HR) and `platform.settings.update` (OWNER). Marking ONE notification
/// read needs a notification of the caller (another's id is a 404): see [`SELF_OWNED`].
fn alerts_cases() -> Vec<Case> {
    let own = |method: &'static str, template: &'static str, uri: &str| Case {
        method,
        template,
        uri: uri.to_owned(),
        body: None,
        allowed: EVERYONE,
    };
    vec![
        own(
            "GET",
            "/v1/me/notifications",
            "/v1/me/notifications?unread_only=true&limit=10",
        ),
        own(
            "GET",
            "/v1/me/notifications/unread-count",
            "/v1/me/notifications/unread-count",
        ),
        own(
            "POST",
            "/v1/me/notifications/read-all",
            "/v1/me/notifications/read-all",
        ),
        Case {
            method: "GET",
            template: "/v1/alerts/settings",
            uri: "/v1/alerts/settings".to_owned(),
            body: None,
            allowed: HR,
        },
        Case {
            method: "PUT",
            template: "/v1/alerts/settings",
            uri: "/v1/alerts/settings".to_owned(),
            body: Some(
                json!({"lead_days": [60, 30, 7], "custody_ack_days": 3, "approval_pending_days": 3}),
            ),
            allowed: OWNER,
        },
        // T-0173: the company's e-mail settings (`alerts.email.manage`: hr_admin, and the owner).
        // The body switches e-mail off without a server, so no DNS look-up runs here.
        Case {
            method: "GET",
            template: "/v1/alerts/email/settings",
            uri: "/v1/alerts/email/settings".to_owned(),
            body: None,
            allowed: ADMINS,
        },
        Case {
            method: "PUT",
            template: "/v1/alerts/email/settings",
            uri: "/v1/alerts/email/settings".to_owned(),
            body: Some(
                json!({"enabled": false, "transport": "COMPANY", "smtp": null, "kinds": [],
                "digest_hour": 7, "weekly_day": 0}),
            ),
            allowed: ADMINS,
        },
        // T-0173 S2: the e-mail log, its summary and the suppressed members (`alerts.email.manage`).
        Case {
            method: "GET",
            template: "/v1/alerts/email/log",
            uri: "/v1/alerts/email/log?status=FAILED&purpose=NOTICE&from=2026-12-01&to=2026-12-31&limit=10"
                .to_owned(),
            body: None,
            allowed: ADMINS,
        },
        Case {
            method: "GET",
            template: "/v1/alerts/email/summary",
            uri: "/v1/alerts/email/summary".to_owned(),
            body: None,
            allowed: ADMINS,
        },
        Case {
            method: "GET",
            template: "/v1/alerts/email/suppressions",
            uri: "/v1/alerts/email/suppressions".to_owned(),
            body: None,
            allowed: ADMINS,
        },
        own(
            "GET",
            "/v1/me/email-preferences",
            "/v1/me/email-preferences",
        ),
        Case {
            method: "PUT",
            template: "/v1/me/email-preferences",
            uri: "/v1/me/email-preferences".to_owned(),
            body: Some(json!({"language": "AR", "mode": "DAILY", "muted_kinds": ["LETTER_READY"]})),
            allowed: EVERYONE,
        },
    ]
}

/// T-0173: a test mail needs a saved server (409 without one), and saving one resolves its host
/// (E9), which the matrix cannot do offline. Permission, 409, 429 and the send are tested in
/// crates/alerts tests/email_db.rs.
const EMAIL_TEST_NEEDS_SERVER: [(&str, &str); 1] = [("POST", "/v1/alerts/email/test")];

/// T-0173 S2: "send again" needs a FAILED mail of the company, marking and clearing need one of its
/// members (unknown ids are a 404 for everyone). Permission, 404, 409 and the audit rows are tested in
/// crates/alerts tests/email_outbox_db.rs.
const EMAIL_NEEDS_ROW: [(&str, &str); 3] = [
    ("POST", "/v1/alerts/email/log/{outbox_id}/resend"),
    ("POST", "/v1/alerts/email/suppressions"),
    ("DELETE", "/v1/alerts/email/suppressions/{membership_id}"),
];

/// T-0130: marking ONE notification read needs a notification of the caller himself (any other id
/// is a 404 for everyone); its own-only rule, the 404 and the refused callers are tested in
/// `crates/alerts/tests/notifications_db.rs`.
const SELF_OWNED: [(&str, &str); 1] = [("POST", "/v1/me/notifications/{notification_id}/read")];

/// T-0244 S4: a queued operation is read by the member who asked or with the module's read right; an unknown id is a
/// 404 for everyone. The own / read-right rule, the 404 for anyone else and for another company are tested in
/// crates/payroll tests/run_operations_db.rs. The files of an operation (payslip PDFs) need payroll.run.read and an
/// operation of that kind (404 otherwise, also for an unknown id): tested in crates/payroll tests/payslip_files_db.rs.
const OPERATION_OWNED: [(&str, &str); 2] = [
    ("GET", "/v1/operations/{operation_id}"),
    ("GET", "/v1/operations/{operation_id}/files"),
];

/// T-0129: `/v1/reports/*`. Headcount, attendance, leave, expiring documents and discipline:
/// hr_admin, hr_officer, manager (`reports.X.read`; discipline also needs
/// `discipline.violation.read`, which the manager holds); payroll, EOS liability and loans: HR only
/// (`reports.X.read` + the module's read permission). The catalog answers whoever may open at least
/// one report. A manager's TEAM scope gives 200 with only his team (tested in crates/reports).
fn reports_cases(fixture: &Fixture) -> Vec<Case> {
    const WITH_MANAGERS: &[&str] = &["owner", "hr_admin", "hr_officer", "manager"];
    let run = fixture.payroll.calculated;
    let unit = fixture.org_unit_id;
    let entity = fixture.legal_entity_id;
    let get = |template: &'static str, uri: String, allowed: &'static [&'static str]| Case {
        method: "GET",
        template,
        uri,
        body: None,
        allowed,
    };
    let mut cases = vec![get("/v1/reports", "/v1/reports".into(), WITH_MANAGERS)];
    let reports: [(&'static str, &'static str, String, &'static [&'static str]); 8] = [
        (
            "/v1/reports/headcount",
            "/v1/reports/headcount/xlsx",
            format!("?as_of=2026-12-01&from=2026-01-01&to=2026-12-01&legal_entity_id={entity}"),
            WITH_MANAGERS,
        ),
        (
            "/v1/reports/attendance",
            "/v1/reports/attendance/xlsx",
            format!("?from=2026-11-01&to=2026-11-30&org_unit_id={unit}"),
            WITH_MANAGERS,
        ),
        (
            "/v1/reports/leave",
            "/v1/reports/leave/xlsx",
            "?as_of=2026-12-01&from=2026-01-01&to=2026-12-01".to_owned(),
            WITH_MANAGERS,
        ),
        (
            "/v1/reports/payroll",
            "/v1/reports/payroll/xlsx",
            format!("?run_id={run}"),
            HR,
        ),
        (
            "/v1/reports/expiring-documents",
            "/v1/reports/expiring-documents/xlsx",
            "?within_days=60".to_owned(),
            WITH_MANAGERS,
        ),
        (
            "/v1/reports/eos-liability",
            "/v1/reports/eos-liability/xlsx",
            "?as_of=2026-12-01".to_owned(),
            HR,
        ),
        (
            "/v1/reports/loans",
            "/v1/reports/loans/xlsx",
            format!("?org_unit_id={unit}"),
            HR,
        ),
        (
            "/v1/reports/discipline",
            "/v1/reports/discipline/xlsx",
            "?from=2026-01-01&to=2026-12-01".to_owned(),
            WITH_MANAGERS,
        ),
    ];
    for (json, xlsx, query, allowed) in reports {
        cases.push(get(json, format!("{json}{query}"), allowed));
        cases.push(get(xlsx, format!("{xlsx}{query}"), allowed));
    }
    // T-0168: the handover sheet of an approved run.
    for template in [
        "/v1/reports/payroll/handover/pdf",
        "/v1/reports/payroll/handover/xlsx",
    ] {
        cases.push(Case {
            method: "POST",
            template,
            uri: template.into(),
            body: Some(json!({ "run_id": fixture.payroll.approved })),
            allowed: HR,
        });
    }
    cases
}

/// Ids inside one tenant that the requests point at.
struct Fixture {
    legal_entity_id: Uuid,
    /// A member holding `manager` (TEAM), target of assign / unassign.
    target: Principal,
    employee_id: Uuid,
    org_unit_id: Uuid,
    position_id: Uuid,
    document_id: Uuid,
    contract_id: Uuid,
    /// T-0280 S7: the line of a pay change in the history of the fixture employee, to tell people of.
    pay_change: Uuid,
    /// T-0113: ids the approvals cases point at (requests and delegation by `target`).
    approvals: ApprovalIds,
    /// T-0118: a holiday to delete and a leave request (for the fixture employee) to read.
    leave: LeaveIds,
    /// T-0120: a shift to update, an assignment to delete and a correction (fixture employee) to read.
    time: TimeIds,
    /// T-0119: a Today-board alert about the fixture employee (read / dismiss).
    today_alert: Uuid,
    /// T-0121: payroll runs in each state the cases need, an entry and a component to delete.
    payroll: PayrollIds,
    /// T-0122: an ACTIVE loan of the fixture employee, two settlement drafts, a free employee.
    eos: EosIds,
    /// T-0123: an ISSUED letter of the fixture employee (read, download, revoke).
    letter: Uuid,
    /// T-0176 S2: an approved letter of the fixture employee whose issue failed (issue again).
    failed_letter: Uuid,
    /// T-0124: custody assets / an assignment and a recorded violation of the fixture employee.
    custody: CustodyIds,
    /// T-0200: rows of the fixture employee's file and a work location.
    file: FileIds,
}

#[derive(Clone, Copy, Default)]
struct FileIds {
    work_location: Uuid,
    emergency_contact: Uuid,
    dependant: Uuid,
    qualification: Uuid,
    /// SCHEDULED: cancelled by the case.
    change: Uuid,
    /// T-0172: an unused STATIC employee group (read, replaced with its own values, deleted last).
    group: Uuid,
    /// T-0238: a JOB text field of the company, version 1.
    custom_field: Uuid,
    /// T-0242 S4: an open MANUAL legal hold on the fixture employee (read, lifted once).
    legal_hold: Uuid,
    /// T-0249 S1: an unused business unit and grade (replaced with their own values, then deleted).
    business_unit: Uuid,
    grade: Uuid,
    /// T-0249 S2: an unused area (replaced with its own values, then deleted).
    area: Uuid,
}

#[derive(Clone, Copy)]
struct CustodyIds {
    /// AVAILABLE: edited, then retired.
    asset: Uuid,
    /// AVAILABLE: assigned to the fixture employee.
    free_asset: Uuid,
    /// OPEN assignment of the fixture employee (not acknowledged): read, acknowledge, return.
    assignment: Uuid,
    /// PENDING_APPROVAL violation of the fixture employee.
    violation: Uuid,
    /// T-0154 B2: a company type and an APPROVED request of the fixture employee.
    custody_type: Uuid,
    custody_request: Uuid,
    /// T-0154 B2: his disputed hand-overs (correct, cancel) and one that moves to another employee.
    disputed: Uuid,
    disputed_too: Uuid,
    to_transfer: Uuid,
    /// T-0154 B3: an item returned DAMAGED without a case, an undecided case, and two charges (waive,
    /// payment of 1000).
    broken: Uuid,
    undecided: Uuid,
    charged: Uuid,
    charged_too: Uuid,
    /// T-0154: the first wording of the undertaking.
    undertaking: Uuid,
}

#[derive(Clone, Copy)]
struct EosIds {
    /// ACTIVE and paid out (T-0154: repaying), two installments from 2027-01 (nothing held by a
    /// run): read, postpone, reschedule, settle.
    loan: Uuid,
    /// T-0196: an APPROVED early-payment request of `loan` nobody paid: close.
    unpaid_request: Uuid,
    /// T-0154: ACTIVE, payment not recorded: disburse, then correct.
    awaiting_payout: Uuid,
    /// T-0154: ACTIVE, payment not recorded: cancel.
    loan_to_cancel: Uuid,
    /// T-0279: a paid-out loan (2032-02, 2032-03; January is skipped) of an employee of its own, and that skip:
    /// amount, undo, skip.
    loan_months: (Uuid, Uuid),
    /// T-0279 S4: the ready type of `loan`, never changed here.
    loan_type: Uuid,
    /// DRAFT of the fixture employee: read, recalculate.
    draft: Uuid,
    /// DRAFT of somebody who left before the first run: no month of his salary is open (0176), so it can be sent.
    to_submit: Uuid,
    /// DRAFT of another employee: cancel.
    to_cancel: Uuid,
    /// T-0152 S2: a CONFIRMED settlement (net above zero) of an employee of its own: its payment.
    to_pay: Uuid,
    /// T-0152: another one, and its payment: the reversal.
    to_reverse: (Uuid, Uuid),
    /// An employee without a settlement (create).
    free_employee: Uuid,
    /// T-0152: an employee without an exit case (create).
    exit_free_employee: Uuid,
    /// T-0152: a DRAFT exit case (RETIREMENT) of an employee without a settlement: read, change,
    /// confirm (its settlement draft is made), and his profile's open case.
    exit_case: Uuid,
    exit_employee: Uuid,
    /// T-0152: a DRAFT exit case of another employee: cancel.
    exit_to_cancel: Uuid,
    /// T-0290 S-H: an exit case under way whose employee owes the company: close.
    exit_to_close: Uuid,
    /// T-0290 S-G: the calculated award of `draft`, and its entry and remark (version 1).
    award: kernel::Money,
    /// The amount somebody set for it (q1092-6).
    award_edit: Uuid,
    entry: Uuid,
    remark: Uuid,
}

#[derive(Clone, Copy)]
struct PayrollIds {
    /// T-0244 S5: a second legal entity without any run, so a new run of it is never refused for the month order.
    fresh_entity: Uuid,
    /// DRAFT (2026-10) with one entry.
    draft: Uuid,
    entry: Uuid,
    note: Uuid,
    /// CALCULATED (2026-09): to send for approval.
    calculated: Uuid,
    /// T-0201: when `calculated` was calculated; its table is downloaded as of then.
    calculated_at: kernel::Timestamp,
    /// APPROVED (2026-08): to export and lock.
    approved: Uuid,
    component: Uuid,
    /// T-0170: the hex digits of the line code of the entry's free name.
    entry_name: u64,
    /// Two more names of that kind, the first one joined into the second.
    joined_names: [u64; 2],
    /// T-0203: LOCKED (2026-05), and a correction of its payslip that moves no money.
    corrected: Uuid,
    correction: Uuid,
    /// LOCKED (2026-06), not corrected; the `check` of [`correction_draft`] on its payslip.
    locked: Uuid,
    correction_check: &'static str,
    /// T-0150: LOCKED (2026-04), nobody paid, and the payslip of the fixture employee in it.
    unpaid: Uuid,
    unpaid_payslip: Uuid,
    /// LOCKED (2026-03), the employee's payment recorded.
    paid: Uuid,
    paid_payslip: Uuid,
    /// T-0280 S3m-3: both runs have an amount outside the run; in `paid` it is recorded as paid by hand.
    paid_by_hand: Uuid,
    /// T-0261: a prepared transfer that has the payslip of `unpaid`.
    transfer: Uuid,
    /// T-0229: a court decision of somebody else, to end.
    court_decision: Uuid,
    /// T-0244 S7: an open salary hold of that other employee (from 2030-01, so no run is touched), to release.
    salary_hold: Uuid,
    salary_holder: Uuid,
    /// T-0244 S2: LOCKED (2026-01) for a second legal entity with nobody in it: nothing paid, corrected or settled,
    /// no later run of that entity, so it can be reopened.
    reopenable: Uuid,
    /// T-0270: a city of the trip policy that has the fixture employee, and an APPROVED trip of his to it.
    trip_city: Uuid,
    trip: Uuid,
    /// T-0297: an APPROVED ticket request of the fixture employee for this year.
    ticket: Uuid,
    /// T-0244 S9: a third legal entity without any run, where a trial run may be made.
    trial_entity: Uuid,
    /// T-0250 S1: a second pay group of the fixture's legal entity, with nobody in it and no run.
    pay_group: Uuid,
}

/// T-0203: a bonus that was forgotten, beside what was paid.
fn correction_draft() -> Value {
    json!({ "start_from": "PAID", "lines": [{ "code": "BONUS", "amount": 5_000 }] })
}

#[derive(Clone, Copy)]
struct TimeIds {
    shift: Uuid,
    assignment: Uuid,
    correction: Uuid,
    /// T-0207: an approved short absence of the fixture employee.
    short_absence: Uuid,
    overtime_request: Uuid,
    /// T-0255: a punch of the fixture employee outside every punch window (02:30 of 2026-11-17, Saudi time).
    outside_punch: Uuid,
    /// T-0144: an unused pattern (deactivate / activate), a DRAFT change, a future PUBLISHED
    /// assignment (unpublish) and a special case.
    spare_pattern: Uuid,
    draft: Uuid,
    future: Uuid,
    rule: Uuid,
    /// T-0149: a decision in force on the fixture employee's absence of 2026-11-04.
    sheet_decision: Uuid,
    /// T-0237: a punch-correction policy below the default one (change, order), and an excuse policy to delete.
    policy: Uuid,
    default_policy: Uuid,
    spare_policy: Uuid,
    /// T-0242: a fenced work location, a location group naming it and one to delete, and the default location policy.
    punch_site: Uuid,
    punch_group: Uuid,
    spare_punch_group: Uuid,
    location_policy: Uuid,
}

#[derive(Clone, Copy)]
struct LeaveIds {
    holiday: Uuid,
    request: Uuid,
    /// T-0221: an approved leave to take back.
    approved: Uuid,
    /// T-0252 S1: an annual entitlement of the company (the default).
    entitlement: Uuid,
}

#[derive(Clone, Copy)]
struct ApprovalIds {
    request_type: Uuid,
    chain: Uuid,
    /// Waiting at its one step (assigned to the `owner` role), activation 1.
    to_decide: Uuid,
    to_cancel: Uuid,
    /// RETURNED: only its requester (`target`) may resubmit.
    returned: Uuid,
    delegation: Uuid,
    /// T-0147: a designer draft (general HR template) to publish, and one to delete.
    designer: Uuid,
    draft_type: Uuid,
}

fn cases(fixture: &Fixture) -> Vec<Case> {
    let entity = fixture.legal_entity_id;
    let target = fixture.target.membership_id;
    let legal_entity = json!({
        "name_ar": "منشأة تجريبية",
        "name_en": "Synthetic Branch",
        "status": "ACTIVE"
    });
    let case = |method, template, uri: String, body, allowed| Case {
        method,
        template,
        uri,
        body,
        allowed,
    };
    let mut cases = vec![
        case(
            "GET",
            "/v1/tenancy/company-profile",
            "/v1/tenancy/company-profile".into(),
            None,
            HR,
        ),
        case(
            "PUT",
            "/v1/tenancy/company-profile",
            "/v1/tenancy/company-profile".into(),
            Some(json!({"display_name_ar": "شركة", "display_name_en": "Co"})),
            ADMINS,
        ),
        case(
            "GET",
            "/v1/tenancy/legal-entities",
            "/v1/tenancy/legal-entities".into(),
            None,
            HR,
        ),
        case(
            "POST",
            "/v1/tenancy/legal-entities",
            "/v1/tenancy/legal-entities".into(),
            Some(legal_entity.clone()),
            ADMINS,
        ),
        case(
            "GET",
            "/v1/tenancy/legal-entities/{legal_entity_id}",
            format!("/v1/tenancy/legal-entities/{entity}"),
            None,
            HR,
        ),
        case(
            "PUT",
            "/v1/tenancy/legal-entities/{legal_entity_id}",
            format!("/v1/tenancy/legal-entities/{entity}"),
            Some(legal_entity),
            ADMINS,
        ),
        // T-0116 q788-2: the payroll IBAN of the WPS header (null keeps the fixture without one).
        case(
            "PUT",
            "/v1/tenancy/legal-entities/{legal_entity_id}/payroll-iban",
            format!("/v1/tenancy/legal-entities/{entity}/payroll-iban"),
            Some(json!({"payroll_iban": null})),
            ADMINS,
        ),
        case(
            "GET",
            "/v1/tenancy/settings",
            "/v1/tenancy/settings".into(),
            None,
            HR,
        ),
        case(
            "PATCH",
            "/v1/tenancy/settings",
            "/v1/tenancy/settings".into(),
            Some(json!({"changes": [{"key": "general.timezone", "value": "Asia/Riyadh"}]})),
            OWNER,
        ),
        // T-0146: hub cards need a read or change permission with scope ALL (HR roles); the setup
        // checklist needs `platform.company.update`.
        case(
            "GET",
            "/v1/settings/hub",
            "/v1/settings/hub".into(),
            None,
            HR,
        ),
        case(
            "GET",
            "/v1/settings/setup",
            "/v1/settings/setup".into(),
            None,
            ADMINS,
        ),
        case(
            "GET",
            "/v1/tenancy/feature-flags",
            "/v1/tenancy/feature-flags".into(),
            None,
            HR,
        ),
        case(
            "GET",
            "/v1/audit/events",
            "/v1/audit/events".into(),
            None,
            ADMINS,
        ),
        case(
            "GET",
            "/v1/access/permissions",
            "/v1/access/permissions".into(),
            None,
            ADMINS,
        ),
        case(
            "GET",
            "/v1/access/roles",
            "/v1/access/roles".into(),
            None,
            ADMINS,
        ),
        case(
            "GET",
            "/v1/access/users",
            "/v1/access/users".into(),
            None,
            ADMINS,
        ),
        case(
            "POST",
            "/v1/access/users/{membership_id}/roles",
            format!("/v1/access/users/{target}/roles"),
            Some(json!({"role_code": "employee", "scope": "SELF"})),
            OWNER,
        ),
        case(
            "DELETE",
            "/v1/access/users/{membership_id}/roles/{role_code}",
            format!("/v1/access/users/{target}/roles/manager"),
            None,
            OWNER,
        ),
    ];
    cases.extend(role_editor_cases(fixture));
    // Leave first: the people cases deactivate the fixture employee.
    cases.extend(leave_cases(fixture));
    cases.extend(time_cases(fixture));
    cases.extend(payroll_cases(fixture));
    cases.extend(eos_loans_cases(fixture));
    cases.extend(letters_cases(fixture));
    cases.extend(custody_discipline_cases(fixture));
    cases.extend(privacy_cases(fixture));
    cases.extend(today_cases(fixture));
    cases.extend(me_cases());
    cases.extend(alerts_cases());
    cases.extend(reports_cases(fixture));
    cases.extend(people_cases(fixture));
    cases.extend(approval_cases(fixture));
    cases.extend(tasks_cases());
    cases
}

/// T-0145: the role editor. Writing roles needs `platform.role.manage` (OWNER only by default);
/// changing / previewing an assignment `platform.role.assign` (OWNER); reading a role, a user's
/// effective permissions and the holders of a code `platform.role.read` + `platform.user.read`
/// (owner, hr_admin). Runs after the assignment cases: the target then holds `employee` (SELF).
/// The rules themselves (NOT_HELD, SELF_ESCALATION, STALE_VERSION, reach) are tested in
/// `crates/access/tests/role_editor_db.rs`; reach limiting real rows in
/// `crates/attendance/tests/reach_db.rs`.
fn role_editor_cases(fixture: &Fixture) -> Vec<Case> {
    let target = fixture.target.membership_id;
    let case = |method, template, uri: String, body, allowed| Case {
        method,
        template,
        uri,
        body,
        allowed,
    };
    vec![
        case(
            "POST",
            "/v1/access/roles",
            "/v1/access/roles".into(),
            Some(json!({"name_ar": "دور تجريبي", "name_en": "Synthetic role"})),
            OWNER,
        ),
        case(
            "GET",
            "/v1/access/roles/{role_code}",
            "/v1/access/roles/manager".into(),
            None,
            ADMINS,
        ),
        case(
            "PATCH",
            "/v1/access/roles/{role_code}",
            "/v1/access/roles/manager".into(),
            Some(json!({"description_en": "Synthetic description"})),
            OWNER,
        ),
        case(
            "PUT",
            "/v1/access/roles/{role_code}/grants",
            "/v1/access/roles/employee/grants".into(),
            Some(json!({"grants": [], "expected_version": 1})),
            OWNER,
        ),
        case(
            "POST",
            "/v1/access/roles/{role_code}/restore-defaults",
            "/v1/access/roles/employee/restore-defaults".into(),
            Some(json!({"expected_version": 2})),
            OWNER,
        ),
        case(
            "DELETE",
            "/v1/access/roles/{role_code}",
            format!("/v1/access/roles/{MATRIX_ROLE}"),
            None,
            OWNER,
        ),
        case(
            "PUT",
            "/v1/access/users/{membership_id}/roles/{role_code}",
            format!("/v1/access/users/{target}/roles/employee"),
            Some(json!({"scope": "ALL"})),
            OWNER,
        ),
        case(
            "POST",
            "/v1/access/users/{membership_id}/roles/preview",
            format!("/v1/access/users/{target}/roles/preview"),
            Some(json!({"role_code": "manager", "scope": "TEAM"})),
            OWNER,
        ),
        case(
            "GET",
            "/v1/access/users/{membership_id}/effective-permissions",
            format!("/v1/access/users/{target}/effective-permissions"),
            None,
            ADMINS,
        ),
        case(
            "GET",
            "/v1/access/permissions/{code}/holders",
            "/v1/access/permissions/platform.role.read/holders".into(),
            None,
            ADMINS,
        ),
        case(
            "GET",
            "/v1/access/permissions/{code}/holders/export",
            "/v1/access/permissions/platform.role.read/holders/export".into(),
            None,
            ADMINS,
        ),
    ]
}

/// A custom role without users, created by [`make_fixture`] (deleted by the matrix).
const MATRIX_ROLE: &str = "c_matrix0";

/// T-0120: `/v1/time/*`. Shifts, assignments, the summary and the own corrections list: everyone
/// (`time.attendance.read`, filtered by scope); the fixture employee's punches, days and correction:
/// HR scope (he is nobody's own and in no team); shift configuration: `time.shift.manage` (owner,
/// hr_admin); punches and a correction on his behalf: HR.
fn time_cases(fixture: &Fixture) -> Vec<Case> {
    let employee = fixture.employee_id;
    let TimeIds {
        shift,
        assignment,
        correction,
        short_absence,
        overtime_request,
        outside_punch,
        policy,
        default_policy,
        spare_policy,
        punch_site,
        punch_group,
        spare_punch_group,
        location_policy,
        ..
    } = fixture.time;
    let case = |method, template, uri: String, body, allowed| Case {
        method,
        template,
        uri,
        body,
        allowed,
    };
    let shift_body = |code: Option<&str>| {
        let mut body = json!({
            "name_ar": "وردية", "name_en": "Shift", "start_time": "09:00", "end_time": "18:00",
            "grace_minutes": 10, "work_days": [7, 1, 2, 3, 4], "is_default": false, "active": true
        });
        if let Some(code) = code {
            body["code"] = json!(code);
        }
        body
    };
    // The sheet first: the cases below change the shift and the days it is computed from.
    let mut cases = sheet_cases(fixture);
    cases.extend(vec![
        case(
            "GET",
            "/v1/time/shifts",
            "/v1/time/shifts".into(),
            None,
            EVERYONE,
        ),
        case(
            "POST",
            "/v1/time/shifts",
            "/v1/time/shifts".into(),
            Some(shift_body(Some("MATRIX_NEW"))),
            ADMINS,
        ),
        case(
            "PUT",
            "/v1/time/shifts/{shift_id}",
            format!("/v1/time/shifts/{shift}"),
            Some(shift_body(None)),
            ADMINS,
        ),
        case(
            "GET",
            "/v1/time/shift-assignments",
            format!("/v1/time/shift-assignments?shift_id={shift}"),
            None,
            EVERYONE,
        ),
        case(
            "POST",
            "/v1/time/shift-assignments",
            "/v1/time/shift-assignments".into(),
            Some(
                json!({"shift_id": shift, "employee_id": employee, "effective_from": "2026-12-01"}),
            ),
            ADMINS,
        ),
        case(
            "DELETE",
            "/v1/time/shift-assignments/{assignment_id}",
            format!("/v1/time/shift-assignments/{assignment}"),
            None,
            ADMINS,
        ),
        case(
            "GET",
            "/v1/time/punches",
            format!("/v1/time/punches?employee_id={employee}&from=2026-11-01&to=2026-11-30"),
            None,
            HR,
        ),
        case(
            "POST",
            "/v1/time/punches",
            "/v1/time/punches".into(),
            Some(
                json!({"employee_id": employee, "punched_at": "2026-11-02T05:00:00Z", "direction": "IN"}),
            ),
            HR,
        ),
        case(
            "POST",
            "/v1/time/punches/import",
            "/v1/time/punches/import".into(),
            Some(json!({"csv": "SEED-1,2026-11-02 17:00,OUT\n"})),
            HR,
        ),
        case(
            "GET",
            "/v1/time/employees/{employee_id}/attendance",
            format!("/v1/time/employees/{employee}/attendance?from=2026-11-01&to=2026-11-30"),
            None,
            HR,
        ),
        case(
            "GET",
            "/v1/time/attendance/summary",
            "/v1/time/attendance/summary?month=2026-11".into(),
            None,
            EVERYONE,
        ),
        case(
            "GET",
            "/v1/time/corrections",
            "/v1/time/corrections".into(),
            None,
            EVERYONE,
        ),
        case(
            "POST",
            "/v1/time/corrections",
            "/v1/time/corrections".into(),
            Some(json!({
                "employee_id": employee, "work_date": "2026-11-02",
                "check_out_at": "2026-11-02T14:00:00Z", "reason": "Forgot to check out"
            })),
            HR,
        ),
        case(
            "GET",
            "/v1/time/corrections/{correction_id}",
            format!("/v1/time/corrections/{correction}"),
            None,
            HR,
        ),
        // T-0207: his hours away. Asking and looking ahead: for oneself or HR; taking back: HR.
        case(
            "GET",
            "/v1/time/short-absences",
            "/v1/time/short-absences".into(),
            None,
            EVERYONE,
        ),
        case(
            "POST",
            "/v1/time/short-absences",
            "/v1/time/short-absences".into(),
            Some(json!({
                "employee_id": employee, "work_date": "2026-11-11", "starts_at": "2026-11-11T05:00:00Z",
                "ends_at": "2026-11-11T06:00:00Z", "reason": "Synthetic appointment"
            })),
            HR,
        ),
        case(
            "GET",
            "/v1/time/short-absences/preview",
            format!("/v1/time/short-absences/preview?employee_id={employee}&work_date=2026-11-11"),
            None,
            HR,
        ),
        case(
            "GET",
            "/v1/time/short-absences/{short_absence_id}",
            format!("/v1/time/short-absences/{short_absence}"),
            None,
            HR,
        ),
        case(
            "POST",
            "/v1/time/short-absences/{short_absence_id}/withdrawal",
            format!("/v1/time/short-absences/{short_absence}/withdrawal"),
            Some(json!({"reason": "Synthetic reason"})),
            HR,
        ),
        // T-0207 slice 2: his overtime. The same rights.
        case(
            "GET",
            "/v1/time/overtime-requests",
            "/v1/time/overtime-requests".into(),
            None,
            EVERYONE,
        ),
        case(
            "POST",
            "/v1/time/overtime-requests",
            "/v1/time/overtime-requests".into(),
            Some(json!({
                "employee_id": employee, "work_date": "2026-11-11", "minutes": 120, "reason": "Synthetic order"
            })),
            HR,
        ),
        case(
            "GET",
            "/v1/time/overtime-requests/preview",
            format!("/v1/time/overtime-requests/preview?employee_id={employee}&work_date=2026-11-11"),
            None,
            HR,
        ),
        case(
            "GET",
            "/v1/time/overtime-requests/{overtime_request_id}",
            format!("/v1/time/overtime-requests/{overtime_request}"),
            None,
            HR,
        ),
        case(
            "POST",
            "/v1/time/overtime-requests/{overtime_request_id}/withdrawal",
            format!("/v1/time/overtime-requests/{overtime_request}/withdrawal"),
            Some(json!({"reason": "Synthetic reason"})),
            HR,
        ),
        // T-0255: his punches outside every window. Read: `time.attendance.read` covering him; accept and take
        // back (in this order: every role has its own company): `time.punch.manage` covering him.
        case(
            "GET",
            "/v1/time/outside-punches",
            format!("/v1/time/outside-punches?employee_id={employee}&from=2026-11-01&to=2026-11-30"),
            None,
            HR,
        ),
        case(
            "POST",
            "/v1/time/outside-punches/{punch_id}/acceptance",
            format!("/v1/time/outside-punches/{outside_punch}/acceptance"),
            Some(json!({"work_date": "2026-11-16"})),
            HR,
        ),
        case(
            "DELETE",
            "/v1/time/outside-punches/{punch_id}/acceptance",
            format!("/v1/time/outside-punches/{outside_punch}/acceptance"),
            None,
            HR,
        ),
        // T-0237: attendance policies. Read: a company-wide attendance read; change: `time.shift.manage`.
        case(
            "GET",
            "/v1/time/policies",
            "/v1/time/policies?kind=OVERTIME".into(),
            None,
            HR,
        ),
        case(
            "POST",
            "/v1/time/policies",
            "/v1/time/policies".into(),
            Some(json!({
                "kind": "OVERTIME", "name": "Matrix overtime", "applies_to_all": true,
                "overtime": {
                    "money": {"enabled": true, "rate": "DOUBLE", "multiplier_bp": null},
                    "time_off_enabled": false, "limits": {"daily_minutes": 240, "weekly_minutes": null,
                    "monthly_minutes": null}, "conditions": {"two_punches": true, "full_shift": false}
                },
                "excuse": null, "punch_correction": null, "expected_version": null
            })),
            ADMINS,
        ),
        case(
            "GET",
            "/v1/time/policies/{policy_id}",
            format!("/v1/time/policies/{policy}"),
            None,
            HR,
        ),
        case(
            "PUT",
            "/v1/time/policies/{policy_id}",
            format!("/v1/time/policies/{policy}"),
            Some(json!({
                "kind": "PUNCH_CORRECTION", "name": "Matrix corrections", "applies_to_all": false,
                "employee_ids": [employee],
                // Loose on purpose: later rows still send corrections for this employee.
                "punch_correction": {"monthly_requests": 100, "submit_within_days": null},
                "overtime": null, "excuse": null, "expected_version": 1
            })),
            ADMINS,
        ),
        case(
            "DELETE",
            "/v1/time/policies/{policy_id}",
            format!("/v1/time/policies/{spare_policy}?expected_version=1"),
            None,
            ADMINS,
        ),
        case(
            "POST",
            "/v1/time/policies/order",
            "/v1/time/policies/order".into(),
            Some(json!({"kind": "PUNCH_CORRECTION", "policy_ids": [policy, default_policy]})),
            ADMINS,
        ),
        // T-0237 slice 2: who would be named by two policies if this one were saved. Nothing is stored.
        case(
            "POST",
            "/v1/time/policies/conflicts",
            "/v1/time/policies/conflicts".into(),
            Some(json!({
                "kind": "PUNCH_CORRECTION", "name": "Matrix preview", "applies_to_all": false,
                "employee_ids": [employee],
                "punch_correction": {"monthly_requests": null, "submit_within_days": null},
                "overtime": null, "excuse": null, "expected_version": null
            })),
            ADMINS,
        ),
        case(
            "GET",
            "/v1/time/policies/effective",
            format!("/v1/time/policies/effective?employee_id={employee}"),
            None,
            HR,
        ),
        // T-0242: location groups, an employee's own location policy, the effective one.
        case(
            "GET",
            "/v1/time/punch-location-groups",
            "/v1/time/punch-location-groups".into(),
            None,
            HR,
        ),
        case(
            "POST",
            "/v1/time/punch-location-groups",
            "/v1/time/punch-location-groups".into(),
            Some(json!({
                "name_ar": "مجموعة المصفوفة", "name_en": "Matrix group", "separate_in_out": false,
                "location_ids": [punch_site]
            })),
            ADMINS,
        ),
        case(
            "GET",
            "/v1/time/punch-location-groups/{group_id}",
            format!("/v1/time/punch-location-groups/{punch_group}"),
            None,
            HR,
        ),
        case(
            "PUT",
            "/v1/time/punch-location-groups/{group_id}",
            format!("/v1/time/punch-location-groups/{punch_group}"),
            Some(json!({
                "name_ar": "مداخل", "name_en": "Gates", "separate_in_out": true,
                "check_in_location_ids": [punch_site], "check_out_location_ids": [punch_site],
                "expected_version": 1
            })),
            ADMINS,
        ),
        case(
            "DELETE",
            "/v1/time/punch-location-groups/{group_id}",
            format!("/v1/time/punch-location-groups/{spare_punch_group}?expected_version=1"),
            None,
            ADMINS,
        ),
        case(
            "PUT",
            "/v1/time/employees/{employee_id}/punch-policy",
            format!("/v1/time/employees/{employee}/punch-policy"),
            Some(json!({"policy_id": location_policy, "expected_version": null})),
            ADMINS,
        ),
        case(
            "GET",
            "/v1/time/employees/{employee_id}/punch-policy/effective",
            format!("/v1/time/employees/{employee}/punch-policy/effective"),
            None,
            HR,
        ),
        case(
            "DELETE",
            "/v1/time/employees/{employee_id}/punch-policy",
            format!("/v1/time/employees/{employee}/punch-policy?expected_version=1"),
            None,
            ADMINS,
        ),
    ]);
    cases.extend(roster_cases(fixture));
    cases
}

/// T-0149: the monthly sheet of November 2026 (spec ux/15 §2). Read: HR + manager at TEAM (an
/// employee has his own page); decide and leave out: `time.sheet.manage` (HR); the manager's answer:
/// `time.sheet.review` covering the person (the fixture employee is in no team, so the owner only).
fn sheet_cases(fixture: &Fixture) -> Vec<Case> {
    const SHEET_READERS: &[&str] = &["owner", "hr_admin", "hr_officer", "manager"];
    let employee = fixture.employee_id;
    let decision = fixture.time.sheet_decision;
    let sheet = format!("/v1/time/sheets/{}/2026-11", fixture.legal_entity_id);
    let case = |method, template, path: &str, body, allowed| Case {
        method,
        template,
        uri: format!("{sheet}{path}"),
        body,
        allowed,
    };
    // Two unknown people: a list of several answers row by row (200) and stores nothing.
    let unknown = |day: &str| {
        json!({
            "employee_id": Uuid::now_v7(), "work_date": day, "decision": "CONFIRMED",
            "facts_key": "Absent.x.x.0.0.0.0"
        })
    };
    let exclusion = format!("/exclusions/{employee}");
    vec![
        case(
            "GET",
            "/v1/time/sheets/{legal_entity_id}/{month}",
            "",
            None,
            SHEET_READERS,
        ),
        case(
            "GET",
            "/v1/time/sheets/{legal_entity_id}/{month}/employees",
            "/employees",
            None,
            SHEET_READERS,
        ),
        case(
            "GET",
            "/v1/time/sheets/{legal_entity_id}/{month}/items",
            "/items",
            None,
            SHEET_READERS,
        ),
        case(
            "GET",
            "/v1/time/sheets/{legal_entity_id}/{month}/history",
            "/history",
            None,
            HR,
        ),
        case(
            "GET",
            "/v1/time/sheets/{legal_entity_id}/{month}/pdf",
            "/pdf",
            None,
            HR,
        ),
        case(
            "GET",
            "/v1/time/sheets/{legal_entity_id}/{month}/xlsx",
            "/xlsx",
            None,
            HR,
        ),
        // Any of the three sheet rights; a manager who reaches nobody gets an empty list.
        Case {
            method: "GET",
            template: "/v1/time/sheets",
            uri: "/v1/time/sheets?month=2026-11".into(),
            body: None,
            allowed: SHEET_READERS,
        },
        Case {
            method: "GET",
            template: "/v1/time/sheet-differences",
            uri: format!(
                "/v1/time/sheet-differences?legal_entity_id={}",
                fixture.legal_entity_id
            ),
            body: None,
            allowed: SHEET_READERS,
        },
        case(
            "POST",
            "/v1/time/sheets/{legal_entity_id}/{month}/decisions",
            "/decisions",
            Some(json!({"decisions": [unknown("2026-11-01"), unknown("2026-11-02")]})),
            HR,
        ),
        case(
            "DELETE",
            "/v1/time/sheets/{legal_entity_id}/{month}/decisions/{decision_id}",
            &format!("/decisions/{decision}"),
            None,
            HR,
        ),
        case(
            "POST",
            "/v1/time/sheets/{legal_entity_id}/{month}/opinions",
            "/opinions",
            Some(json!({
                "employee_id": employee, "work_date": "2026-11-05", "opinion": "DID_NOT_ATTEND"
            })),
            OWNER,
        ),
        case(
            "POST",
            "/v1/time/sheets/{legal_entity_id}/{month}/team-review",
            "/team-review",
            None,
            OWNER,
        ),
        case(
            "PUT",
            "/v1/time/sheets/{legal_entity_id}/{month}/exclusions/{employee_id}",
            &exclusion,
            Some(json!({"reason": "Matrix exclusion"})),
            HR,
        ),
        case(
            "DELETE",
            "/v1/time/sheets/{legal_entity_id}/{month}/exclusions/{employee_id}",
            &exclusion,
            None,
            HR,
        ),
        // T-0256 S1: the daily board (read like the sheet; act: time.sheet.manage, row by row, so two unknown
        // people answer 200 and store nothing) and the ready marks (time.sheet.manage covering everybody; a day
        // with open rows is skipped, so marking answers 200 too).
        case(
            "GET",
            "/v1/time/sheets/{legal_entity_id}/{month}/board",
            "/board?from=2026-11-01&to=2026-11-07",
            None,
            SHEET_READERS,
        ),
        case(
            "POST",
            "/v1/time/sheets/{legal_entity_id}/{month}/board/actions",
            "/board/actions",
            Some(
                json!({"action": "WAIVE", "reason": "Matrix waiver", "rows": [
                    {"employee_id": Uuid::now_v7(), "work_date": "2026-11-01", "kind": "ABSENCE",
                     "facts_key": "Absent.x.x.0.0.0.0"},
                    {"employee_id": Uuid::now_v7(), "work_date": "2026-11-02", "kind": "LATE",
                     "facts_key": "Present.x.x.0.0.0.0"}
                ]}),
            ),
            HR,
        ),
        case(
            "GET",
            "/v1/time/sheets/{legal_entity_id}/{month}/ready-days",
            "/ready-days",
            None,
            SHEET_READERS,
        ),
        case(
            "POST",
            "/v1/time/sheets/{legal_entity_id}/{month}/ready-days",
            "/ready-days",
            Some(json!({"from": "2026-11-01", "to": "2026-11-07"})),
            HR,
        ),
        case(
            "DELETE",
            "/v1/time/sheets/{legal_entity_id}/{month}/ready-days",
            "/ready-days?from=2026-11-01&to=2026-11-07",
            None,
            HR,
        ),
    ]
}

/// T-0144: patterns (read: everyone; manage: `time.shift.manage`), roster (read: HR + manager at
/// TEAM; draft / publish: HR), special cases (read: everyone filtered; manage: hr_admin). Future
/// dates (2030) so no past-day rule applies.
fn roster_cases(fixture: &Fixture) -> Vec<Case> {
    let employee = fixture.employee_id;
    let TimeIds {
        spare_pattern,
        draft,
        future,
        rule,
        ..
    } = fixture.time;
    const ROSTER_READERS: &[&str] = &["owner", "hr_admin", "hr_officer", "manager"];
    let case = |method, template, uri: String, body, allowed| Case {
        method,
        template,
        uri,
        body,
        allowed,
    };
    let pattern = json!({
        "name_ar": "نمط", "name_en": "Pattern", "kind": "FIXED",
        "periods": [
            {"weekday": 7, "start_time": "09:00", "end_time": "13:00"},
            {"weekday": 7, "start_time": "17:00", "end_time": "22:00"}
        ]
    });
    let scope = json!({"from": "2030-03-01", "to": "2030-03-07"});
    vec![
        case(
            "GET",
            "/v1/time/patterns",
            "/v1/time/patterns".into(),
            None,
            EVERYONE,
        ),
        case(
            "POST",
            "/v1/time/patterns",
            "/v1/time/patterns".into(),
            Some(pattern.clone()),
            ADMINS,
        ),
        case(
            "GET",
            "/v1/time/patterns/{pattern_id}",
            format!("/v1/time/patterns/{spare_pattern}"),
            None,
            EVERYONE,
        ),
        case(
            "PUT",
            "/v1/time/patterns/{pattern_id}",
            format!("/v1/time/patterns/{spare_pattern}"),
            Some(pattern),
            ADMINS,
        ),
        case(
            "POST",
            "/v1/time/patterns/{pattern_id}/deactivate",
            format!("/v1/time/patterns/{spare_pattern}/deactivate"),
            None,
            ADMINS,
        ),
        case(
            "POST",
            "/v1/time/patterns/{pattern_id}/activate",
            format!("/v1/time/patterns/{spare_pattern}/activate"),
            None,
            ADMINS,
        ),
        case(
            "GET",
            "/v1/time/roster",
            "/v1/time/roster?from=2030-03-01&to=2030-03-07".into(),
            None,
            ROSTER_READERS,
        ),
        case(
            "GET",
            "/v1/time/roster/export",
            "/v1/time/roster/export?from=2030-03-01&to=2030-03-07".into(),
            None,
            ROSTER_READERS,
        ),
        case(
            "POST",
            "/v1/time/roster/changes",
            "/v1/time/roster/changes".into(),
            Some(json!({
                "employee_ids": [employee], "kind": "TEMPORARY", "rest_day": true,
                "from": "2030-01-05", "to": "2030-01-06"
            })),
            HR,
        ),
        case(
            "DELETE",
            "/v1/time/roster/changes/{assignment_id}",
            format!("/v1/time/roster/changes/{draft}"),
            None,
            HR,
        ),
        case(
            "POST",
            "/v1/time/roster/discard",
            "/v1/time/roster/discard".into(),
            Some(scope.clone()),
            HR,
        ),
        case(
            "POST",
            "/v1/time/roster/publish/preview",
            "/v1/time/roster/publish/preview".into(),
            Some(scope.clone()),
            HR,
        ),
        case(
            "POST",
            "/v1/time/roster/publish",
            "/v1/time/roster/publish".into(),
            Some(scope),
            HR,
        ),
        case(
            "GET",
            "/v1/time/roster/import/template",
            "/v1/time/roster/import/template".into(),
            None,
            HR,
        ),
        case(
            "POST",
            "/v1/time/roster/unpublish",
            "/v1/time/roster/unpublish".into(),
            Some(json!({"assignment_ids": [future]})),
            HR,
        ),
        case(
            "GET",
            "/v1/time/employee-rules",
            "/v1/time/employee-rules".into(),
            None,
            EVERYONE,
        ),
        case(
            "POST",
            "/v1/time/employee-rules",
            "/v1/time/employee-rules".into(),
            Some(json!({
                "employee_id": employee, "punch_exempt": false, "ramadan_reduced": true,
                "effective_from": "2030-07-01", "reason_code": "ARRANGEMENT"
            })),
            ADMINS,
        ),
        case(
            "POST",
            "/v1/time/employee-rules/batch",
            "/v1/time/employee-rules/batch".into(),
            Some(json!({
                "employee_ids": [employee],
                "rule": {
                    "punch_exempt": false, "deduction_exempt": true, "ramadan_reduced": false,
                    "effective_from": "2029-07-01", "effective_to": "2029-07-31", "reason_code": "ARRANGEMENT"
                }
            })),
            ADMINS,
        ),
        case(
            "POST",
            "/v1/time/employee-rules/end",
            "/v1/time/employee-rules/end".into(),
            Some(json!({ "rule_ids": [rule], "effective_to": "2030-12-31" })),
            ADMINS,
        ),
        case(
            "PUT",
            "/v1/time/employee-rules/{rule_id}",
            format!("/v1/time/employee-rules/{rule}"),
            Some(json!({
                "punch_exempt": true, "ramadan_reduced": false, "effective_from": "2030-06-02",
                "reason_code": "FIELD"
            })),
            ADMINS,
        ),
        case(
            "DELETE",
            "/v1/time/employee-rules/{rule_id}",
            format!("/v1/time/employee-rules/{rule}"),
            None,
            ADMINS,
        ),
    ]
}

/// T-0121: `/v1/payroll/*`. Company-wide (scope ALL): reads `payroll.run.read` (owner, hr_admin,
/// hr_officer); every write `payroll.run.manage` / `.lock` / `.export` / `payroll.component.manage`
/// (owner, hr_admin); the entries (single, bulk, change, delete, Excel, the names offered while typing)
/// `payroll.run.edit_amounts` (owner, hr_admin; T-0244 S3, a role with only one of the two is tested in
/// crates/payroll tests/edit_amounts_db.rs); payslip corrections (store, cancel), difference consents
/// and court decisions need both (s775-1). Order matters: the entry is deleted before the draft is calculated.
fn payroll_cases(fixture: &Fixture) -> Vec<Case> {
    let employee = fixture.employee_id;
    let entity = fixture.legal_entity_id;
    let PayrollIds {
        fresh_entity,
        draft,
        entry,
        note,
        calculated,
        calculated_at,
        approved,
        component,
        entry_name,
        joined_names,
        corrected,
        correction,
        locked,
        correction_check,
        unpaid,
        unpaid_payslip,
        paid,
        paid_payslip,
        paid_by_hand,
        transfer,
        court_decision,
        salary_hold,
        salary_holder,
        reopenable,
        trip_city,
        trip,
        ticket,
        trial_entity,
        pay_group,
    } = fixture.payroll;
    // A trip of the future; the one of the fixture has other days.
    let trip_day = (chrono::Utc::now() + chrono::Duration::days(60)).date_naive();
    let name = |digits: u64| format!("NAME_{digits:016X}");
    let case = |method, template, uri: String, body, allowed| Case {
        method,
        template,
        uri,
        body,
        allowed,
    };
    vec![
        case(
            "GET",
            "/v1/payroll/employees/{employee_id}/pay",
            format!("/v1/payroll/employees/{employee}/pay"),
            None,
            HR,
        ),
        case(
            "GET",
            "/v1/payroll/employees/{employee_id}/pay-history",
            format!("/v1/payroll/employees/{employee}/pay-history?year=2026"),
            None,
            HR,
        ),
        // T-0278 S0: the pay to fill the form of a salary change (`people.employee.write` + `payroll.run.read`).
        case(
            "GET",
            "/v1/payroll/employees/{employee_id}/salary",
            format!("/v1/payroll/employees/{employee}/salary"),
            None,
            HR,
        ),
        case(
            "POST",
            "/v1/payroll/employees/{employee_id}/pay",
            format!("/v1/payroll/employees/{employee}/pay"),
            Some(json!({
                "name_ar": "بدل طعام", "name_en": "Food allowance", "amount": 30000,
                "effective_from": "2026-12-01"
            })),
            ADMINS,
        ),
        case(
            "DELETE",
            "/v1/payroll/pay-components/{component_id}",
            format!("/v1/payroll/pay-components/{component}"),
            None,
            ADMINS,
        ),
        case(
            "GET",
            "/v1/payroll/insurance/people",
            "/v1/payroll/insurance/people?issue=WAGE_DIFFERS&limit=10".into(),
            None,
            HR,
        ),
        case(
            "GET",
            "/v1/payroll/insurance/people/export",
            "/v1/payroll/insurance/people/export?registered=NOT_RECORDED".into(),
            None,
            ADMINS,
        ),
        case(
            "GET",
            "/v1/payroll/gosi-rates",
            "/v1/payroll/gosi-rates".into(),
            None,
            HR,
        ),
        case(
            "POST",
            "/v1/payroll/gosi-rates",
            "/v1/payroll/gosi-rates".into(),
            Some(json!({
                "regime": "NON_SAUDI", "effective_from": "2031-01-01", "employee_rate_bp": 0,
                "employer_rate_bp": 200, "min_wage": 40000, "max_wage": 4500000
            })),
            ADMINS,
        ),
        case(
            "GET",
            "/v1/payroll/runs",
            "/v1/payroll/runs".into(),
            None,
            HR,
        ),
        case(
            "POST",
            "/v1/payroll/runs",
            "/v1/payroll/runs".into(),
            Some(json!({"legal_entity_id": fresh_entity, "month": "2026-07"})),
            ADMINS,
        ),
        // T-0244 S9: a trial run, for a legal entity that never had a locked run.
        case(
            "POST",
            "/v1/payroll/trial-runs",
            "/v1/payroll/trial-runs".into(),
            Some(json!({"legal_entity_id": trial_entity, "month": "2026-07"})),
            ADMINS,
        ),
        // T-0250 S1: pay groups. The member is placed from a month no run covers; the group's first run may be any
        // month.
        case(
            "GET",
            "/v1/payroll/pay-groups",
            "/v1/payroll/pay-groups".into(),
            None,
            HR,
        ),
        case(
            "POST",
            "/v1/payroll/pay-groups",
            "/v1/payroll/pay-groups".into(),
            Some(json!({"legal_entity_id": fresh_entity, "name_ar": "مجموعة جديدة"})),
            ADMINS,
        ),
        case(
            "PATCH",
            "/v1/payroll/pay-groups/{pay_group_id}",
            format!("/v1/payroll/pay-groups/{pay_group}"),
            Some(json!({"name_en": "Synthetic branch two"})),
            ADMINS,
        ),
        case(
            "POST",
            "/v1/payroll/pay-groups/{pay_group_id}/members",
            format!("/v1/payroll/pay-groups/{pay_group}/members"),
            Some(json!({"employee_id": employee, "from_month": "2031-01"})),
            ADMINS,
        ),
        case(
            "POST",
            "/v1/payroll/pay-groups/{pay_group_id}/runs",
            format!("/v1/payroll/pay-groups/{pay_group}/runs"),
            Some(json!({"month": "2026-07"})),
            ADMINS,
        ),
        // T-0250 S3: the approvers and the managers of a pay group. The bodies state what stands (nobody), so no version
        // moves; a role in a group, which none of these callers has, is tested in crates/payroll
        // tests/pay_group_people_db.rs.
        case(
            "GET",
            "/v1/payroll/pay-groups/{pay_group_id}/people",
            format!("/v1/payroll/pay-groups/{pay_group}/people"),
            None,
            HR,
        ),
        case(
            "PUT",
            "/v1/payroll/pay-groups/{pay_group_id}/approval",
            format!("/v1/payroll/pay-groups/{pay_group}/approval"),
            Some(
                json!({"approval_required": false, "approver_membership_ids": [], "expected_version": 1}),
            ),
            ADMINS,
        ),
        case(
            "PUT",
            "/v1/payroll/pay-groups/{pay_group_id}/managers",
            format!("/v1/payroll/pay-groups/{pay_group}/managers"),
            Some(json!({"managers": [], "expected_version": 1})),
            OWNER,
        ),
        // T-0288 S2b: nobody is named, so nothing moves.
        case(
            "PUT",
            "/v1/payroll/pay-groups/{pay_group_id}/attendance-reviewer",
            format!("/v1/payroll/pay-groups/{pay_group}/attendance-reviewer"),
            Some(json!({"membership_id": null, "expected_version": 1})),
            OWNER,
        ),
        // T-0280 S1: the people of a group, who could join it, and who can be chosen as approver or manager.
        case(
            "GET",
            "/v1/payroll/pay-groups/{pay_group_id}/members",
            format!("/v1/payroll/pay-groups/{pay_group}/members"),
            None,
            HR,
        ),
        case(
            "GET",
            "/v1/payroll/pay-groups/{pay_group_id}/candidates",
            format!("/v1/payroll/pay-groups/{pay_group}/candidates"),
            None,
            ADMINS,
        ),
        case(
            "GET",
            "/v1/payroll/my-pay-groups",
            "/v1/payroll/my-pay-groups".into(),
            None,
            EVERYONE,
        ),
        // T-0251 S1: the calculation settings of the company and of one pay group (reads `payroll.run.read`, writes
        // `payroll.component.manage`). The built-in value is stated, so no run is calculated differently.
        case(
            "GET",
            "/v1/payroll/calculation-settings",
            "/v1/payroll/calculation-settings".into(),
            None,
            HR,
        ),
        case(
            "PUT",
            "/v1/payroll/calculation-settings",
            "/v1/payroll/calculation-settings".into(),
            Some(json!({"day_basis": "DAYS_30", "proration": null})),
            ADMINS,
        ),
        case(
            "POST",
            "/v1/payroll/calculation-settings/preview",
            "/v1/payroll/calculation-settings/preview".into(),
            Some(json!({"day_basis": "DAYS_30", "proration": "BY_PARTS", "monthly_wage": 600_000})),
            HR,
        ),
        case(
            "GET",
            "/v1/payroll/pay-groups/{pay_group_id}/calculation-settings",
            format!("/v1/payroll/pay-groups/{pay_group}/calculation-settings"),
            None,
            HR,
        ),
        case(
            "PUT",
            "/v1/payroll/pay-groups/{pay_group_id}/calculation-settings",
            format!("/v1/payroll/pay-groups/{pay_group}/calculation-settings"),
            Some(json!({"proration": "CALENDAR_DAYS"})),
            ADMINS,
        ),
        // T-0280 S1: what the group chooses for itself. The same as untouched, so nothing changes for the other rows.
        case(
            "GET",
            "/v1/payroll/pay-groups/{pay_group_id}/settings",
            format!("/v1/payroll/pay-groups/{pay_group}/settings"),
            None,
            HR,
        ),
        case(
            "PUT",
            "/v1/payroll/pay-groups/{pay_group_id}/settings",
            format!("/v1/payroll/pay-groups/{pay_group}/settings"),
            Some(json!({
                "pay_day": null,
                "attendance_source": null,
                "payslip_sharing": {"enabled": true, "share_after_days": null, "email": true},
                "expected_version": 1,
            })),
            ADMINS,
        ),
        // T-0288: the cut-off day looked at, and the window of a month without any set (null), so nothing changes. The month
        // is the one after the run that the row of the group's runs opens above: an earlier one is refused.
        case(
            "GET",
            "/v1/payroll/pay-groups/{pay_group_id}/settings/cutoff-preview",
            format!("/v1/payroll/pay-groups/{pay_group}/settings/cutoff-preview?day=25"),
            None,
            HR,
        ),
        case(
            "PUT",
            "/v1/payroll/pay-groups/{pay_group_id}/windows/{month}",
            format!("/v1/payroll/pay-groups/{pay_group}/windows/2026-08"),
            Some(json!({"to": null, "expected_version": 1})),
            ADMINS,
        ),
        // T-0229: what stops the sending, the consent (null = none, so nothing changes), court decisions.
        case(
            "GET",
            "/v1/payroll/runs/{run_id}/sending-stops",
            format!("/v1/payroll/runs/{calculated}/sending-stops"),
            None,
            HR,
        ),
        case(
            "POST",
            "/v1/payroll/runs/{run_id}/attendance-differences/consent",
            format!("/v1/payroll/runs/{calculated}/attendance-differences/consent"),
            Some(json!({
                "employee_id": employee, "month": "2026-08", "amount": -100, "consent_on": null
            })),
            ADMINS,
        ),
        case(
            "GET",
            "/v1/payroll/employees/{employee_id}/court-decisions",
            format!("/v1/payroll/employees/{employee}/court-decisions"),
            None,
            HR,
        ),
        case(
            "POST",
            "/v1/payroll/employees/{employee_id}/court-decisions",
            format!("/v1/payroll/employees/{employee}/court-decisions"),
            Some(json!({"reference": "SYN-2", "decided_on": "2026-01-01", "share_bp": 6000})),
            ADMINS,
        ),
        case(
            "POST",
            "/v1/payroll/court-decisions/{decision_id}/end",
            format!("/v1/payroll/court-decisions/{court_decision}/end"),
            None,
            ADMINS,
        ),
        // T-0244 S7: who a calculated run leaves out; a salary hold from a month no run covers, and the
        // fixture's hold of another employee released.
        case(
            "GET",
            "/v1/payroll/runs/{run_id}/exclusions",
            format!("/v1/payroll/runs/{calculated}/exclusions"),
            None,
            HR,
        ),
        case(
            "GET",
            "/v1/payroll/employees/{employee_id}/salary-holds",
            format!("/v1/payroll/employees/{employee}/salary-holds"),
            None,
            HR,
        ),
        case(
            "POST",
            "/v1/payroll/employees/{employee_id}/salary-holds",
            format!("/v1/payroll/employees/{employee}/salary-holds"),
            Some(json!({
                "from_month": "2030-01", "reason_code": "COURT_ORDER",
                "document_reference": "SYN-COURT-2", "debt_kind": "OTHER", "share_bp": 2500, "reason": "Synthetic hold reason"
            })),
            ADMINS,
        ),
        // Before the release below: an ended hold answers 409.
        case(
            "GET",
            "/v1/payroll/employees/{employee_id}/salary-holds/{hold_id}/release-preview",
            format!(
                "/v1/payroll/employees/{salary_holder}/salary-holds/{salary_hold}/release-preview?mode=GIVE_BACK"
            ),
            None,
            ADMINS,
        ),
        case(
            "POST",
            "/v1/payroll/employees/{employee_id}/salary-holds/{hold_id}/release",
            format!("/v1/payroll/employees/{salary_holder}/salary-holds/{salary_hold}/release"),
            Some(json!({"reason": "Synthetic release reason"})),
            ADMINS,
        ),
        // T-0202: nobody has a run in 2026-03, so the check also calculates one and keeps nothing.
        case(
            "GET",
            "/v1/payroll/months/check",
            format!("/v1/payroll/months/check?legal_entity_id={entity}&month=2026-03"),
            None,
            HR,
        ),
        // T-0278: every pay group of the month.
        case(
            "GET",
            "/v1/payroll/months/overview",
            "/v1/payroll/months/overview?month=2026-03".into(),
            None,
            HR,
        ),
        case(
            "GET",
            "/v1/payroll/months/state",
            format!("/v1/payroll/months/state?legal_entity_id={entity}&month=2026-03"),
            None,
            HR,
        ),
        // T-0280: the months of a person, who came to a run and what was done with it.
        case(
            "GET",
            "/v1/payroll/months/of-employee",
            format!(
                "/v1/payroll/months/of-employee?employee_id={employee}&from=2026-01&to=2026-03"
            ),
            None,
            HR,
        ),
        case(
            "GET",
            "/v1/payroll/runs/{run_id}/added-people",
            format!("/v1/payroll/runs/{draft}/added-people"),
            None,
            HR,
        ),
        case(
            "GET",
            "/v1/payroll/runs/{run_id}/activity",
            format!("/v1/payroll/runs/{draft}/activity"),
            None,
            HR,
        ),
        case(
            "GET",
            "/v1/payroll/runs/{run_id}",
            format!("/v1/payroll/runs/{draft}"),
            None,
            HR,
        ),
        case(
            "GET",
            "/v1/payroll/runs/{run_id}/entries",
            format!("/v1/payroll/runs/{draft}/entries"),
            None,
            HR,
        ),
        // T-0278: who changed the amounts of a person: the right of the list above.
        case(
            "GET",
            "/v1/payroll/runs/{run_id}/employees/{employee_id}/entry-history",
            format!("/v1/payroll/runs/{draft}/employees/{employee}/entry-history"),
            None,
            HR,
        ),
        // T-0280 S5: notes are read as the run and written as its amounts. Each role has its own tenant, so DELETE names the
        // version the PATCH left.
        case(
            "GET",
            "/v1/payroll/runs/{run_id}/employees/{employee_id}/notes",
            format!("/v1/payroll/runs/{draft}/employees/{employee}/notes"),
            None,
            HR,
        ),
        case(
            "POST",
            "/v1/payroll/runs/{run_id}/employees/{employee_id}/notes",
            format!("/v1/payroll/runs/{draft}/employees/{employee}/notes"),
            Some(json!({"text": "Synthetic note"})),
            ADMINS,
        ),
        case(
            "PATCH",
            "/v1/payroll/runs/{run_id}/employees/{employee_id}/notes/{note_id}",
            format!("/v1/payroll/runs/{draft}/employees/{employee}/notes/{note}"),
            Some(json!({"expected_version": 1, "text": "Another note"})),
            ADMINS,
        ),
        case(
            "DELETE",
            "/v1/payroll/runs/{run_id}/employees/{employee_id}/notes/{note_id}",
            format!(
                "/v1/payroll/runs/{draft}/employees/{employee}/notes/{note}?expected_version=2"
            ),
            None,
            ADMINS,
        ),
        case(
            "POST",
            "/v1/payroll/runs/{run_id}/entries",
            // T-0244 S3: the place on the screen goes into the audit row.
            format!("/v1/payroll/runs/{draft}/entries?source=TABLE_CELL"),
            Some(json!({"employee_id": employee, "kind": "OVERTIME", "overtime_minutes": 60})),
            ADMINS,
        ),
        // T-0198: the same entry for several employees.
        case(
            "POST",
            "/v1/payroll/runs/{run_id}/entries/bulk",
            format!("/v1/payroll/runs/{draft}/entries/bulk"),
            Some(json!({"employee_ids": [employee], "kind": "OVERTIME", "overtime_minutes": 60})),
            ADMINS,
        ),
        case(
            "GET",
            "/v1/payroll/runs/{run_id}/entries-excel/template",
            format!("/v1/payroll/runs/{draft}/entries-excel/template"),
            None,
            ADMINS,
        ),
        case(
            "GET",
            "/v1/payroll/runs/{run_id}/entries-excel/refused",
            format!("/v1/payroll/runs/{draft}/entries-excel/refused"),
            None,
            ADMINS,
        ),
        case(
            "PATCH",
            "/v1/payroll/runs/{run_id}/entries/{entry_id}",
            format!("/v1/payroll/runs/{draft}/entries/{entry}?source=TABLE_CELL"),
            Some(json!({"expected_version": 1, "note": "Corrected"})),
            ADMINS,
        ),
        // q552-2: the version the PATCH above left (each role has its own tenant).
        case(
            "DELETE",
            "/v1/payroll/runs/{run_id}/entries/{entry_id}",
            format!(
                "/v1/payroll/runs/{draft}/entries/{entry}?expected_version=2&source=ENTRY_LIST"
            ),
            Some(json!({"reason": "Synthetic reason"})),
            ADMINS,
        ),
        case(
            "POST",
            "/v1/payroll/runs/{run_id}/calculate",
            format!("/v1/payroll/runs/{draft}/calculate"),
            None,
            ADMINS,
        ),
        case(
            "GET",
            "/v1/payroll/runs/{run_id}/payslips",
            format!("/v1/payroll/runs/{calculated}/payslips"),
            None,
            HR,
        ),
        case(
            "GET",
            "/v1/payroll/runs/{run_id}/payslips/{employee_id}",
            format!("/v1/payroll/runs/{calculated}/payslips/{employee}"),
            None,
            HR,
        ),
        // T-0126: HR downloads any payslip (the run is only calculated: DRAFT banner).
        case(
            "GET",
            "/v1/payroll/runs/{run_id}/payslips/{employee_id}/pdf",
            format!("/v1/payroll/runs/{calculated}/payslips/{employee}/pdf?language=EN"),
            None,
            HR,
        ),
        // T-0198: several payslips in one file, with the right of a single one.
        case(
            "POST",
            "/v1/payroll/runs/{run_id}/payslips/pdf",
            format!("/v1/payroll/runs/{calculated}/payslips/pdf"),
            Some(json!({"employee_ids": [employee], "language": "EN"})),
            HR,
        ),
        // T-0201: the salary table as Excel, with the right of the table itself.
        case(
            "POST",
            "/v1/payroll/runs/{run_id}/table/xlsx",
            format!("/v1/payroll/runs/{calculated}/table/xlsx"),
            Some(json!({
                "calculated_at": calculated_at, "employee_ids": [employee],
                "columns": [{"column": "NET"}, {"column": "DIFFERENCE"}],
            })),
            HR,
        ),
        // T-0280 S5: as a PDF, and the notes of the run as files, with the right of the table too.
        case(
            "POST",
            "/v1/payroll/runs/{run_id}/table/pdf",
            format!("/v1/payroll/runs/{calculated}/table/pdf"),
            Some(json!({
                "calculated_at": calculated_at, "employee_ids": [employee], "columns": [{"column": "NET"}],
            })),
            HR,
        ),
        case(
            "GET",
            "/v1/payroll/runs/{run_id}/notes/xlsx",
            format!("/v1/payroll/runs/{calculated}/notes/xlsx"),
            None,
            HR,
        ),
        case(
            "GET",
            "/v1/payroll/runs/{run_id}/notes/pdf",
            format!("/v1/payroll/runs/{calculated}/notes/pdf?language=EN"),
            None,
            HR,
        ),
        case(
            "GET",
            "/v1/payroll/pay-items",
            "/v1/payroll/pay-items?kind=DEDUCTION".to_owned(),
            None,
            HR,
        ),
        // Nothing differs, so it answers 200 for everybody who may.
        case(
            "PATCH",
            "/v1/payroll/pay-items/{kind}/{code}",
            "/v1/payroll/pay-items/ADDITION/BONUS".to_owned(),
            Some(json!({"expected_version": 0, "stopped": false})),
            ADMINS,
        ),
        // T-0280 S3a: what is saved is what is in force, so nothing changes for the other rows. The switch of the company is
        // the item's own, so 200 for everybody who may.
        case(
            "GET",
            "/v1/payroll/pay-items/{kind}/{code}/setting",
            "/v1/payroll/pay-items/ALLOWANCE/TRANSPORT/setting".to_owned(),
            None,
            HR,
        ),
        case(
            "PUT",
            "/v1/payroll/pay-items/{kind}/{code}/setting",
            "/v1/payroll/pay-items/ALLOWANCE/TRANSPORT/setting".to_owned(),
            Some(json!({"expected_version": 0, "enabled": true})),
            ADMINS,
        ),
        case(
            "GET",
            "/v1/payroll/pay-items/{kind}/{code}/formula-variables",
            "/v1/payroll/pay-items/ALLOWANCE/TRANSPORT/formula-variables".to_owned(),
            None,
            HR,
        ),
        case(
            "POST",
            "/v1/payroll/pay-items/{kind}/{code}/formula-check",
            "/v1/payroll/pay-items/ALLOWANCE/TRANSPORT/formula-check".to_owned(),
            Some(json!({"parts": [{"type": "VARIABLE", "key": "FIXED_AMOUNT"}]})),
            ADMINS,
        ),
        // T-0280 S3d: nothing stated before, nothing stated now.
        case(
            "GET",
            "/v1/payroll/attendance-items",
            "/v1/payroll/attendance-items".to_owned(),
            None,
            HR,
        ),
        case(
            "PUT",
            "/v1/payroll/attendance-items/{code}",
            "/v1/payroll/attendance-items/ABSENCE".to_owned(),
            Some(json!({"expected_version": 0})),
            ADMINS,
        ),
        case(
            "POST",
            "/v1/payroll/attendance-items/{code}/base-check",
            "/v1/payroll/attendance-items/ABSENCE/base-check".to_owned(),
            Some(json!({"base": [{"type": "VARIABLE", "key": "BASIC_SALARY"}]})),
            ADMINS,
        ),
        case(
            "GET",
            "/v1/payroll/ticket-policy",
            "/v1/payroll/ticket-policy".to_owned(),
            None,
            HR,
        ),
        case(
            "GET",
            "/v1/payroll/trip-policies",
            "/v1/payroll/trip-policies".to_owned(),
            None,
            HR,
        ),
        case(
            "GET",
            "/v1/payroll/trip-policies/candidates",
            "/v1/payroll/trip-policies/candidates".to_owned(),
            None,
            ADMINS,
        ),
        case(
            "GET",
            "/v1/payroll/hour-policies",
            "/v1/payroll/hour-policies".to_owned(),
            None,
            HR,
        ),
        case(
            "GET",
            "/v1/payroll/hour-policies/employees",
            "/v1/payroll/hour-policies/employees".to_owned(),
            None,
            HR,
        ),
        case(
            "GET",
            "/v1/payroll/trip-cities",
            "/v1/payroll/trip-cities".to_owned(),
            None,
            HR,
        ),
        // T-0270: everybody reads his own trips, so the list is open to everybody; the fixture employee is nobody of them.
        case(
            "GET",
            "/v1/payroll/trips",
            "/v1/payroll/trips".to_owned(),
            None,
            EVERYONE,
        ),
        case(
            "POST",
            "/v1/payroll/trips",
            "/v1/payroll/trips".to_owned(),
            Some(json!({
                "employee_id": employee, "city_id": trip_city, "first_day": trip_day, "last_day": trip_day,
                "purpose": "Matrix trip", "allowances": {"accommodation": true, "transport": false, "food": true}
            })),
            HR,
        ),
        case(
            "GET",
            "/v1/payroll/trips/form",
            format!("/v1/payroll/trips/form?employee_id={employee}"),
            None,
            HR,
        ),
        case(
            "GET",
            "/v1/payroll/trips/{trip_id}",
            format!("/v1/payroll/trips/{trip}"),
            None,
            HR,
        ),
        case(
            "PUT",
            "/v1/payroll/trips/{trip_id}/amount",
            format!("/v1/payroll/trips/{trip}/amount"),
            Some(json!({"paid_outside_run": true, "note": "Synthetic note"})),
            ADMINS,
        ),
        case(
            "POST",
            "/v1/payroll/trips/{trip_id}/withdrawal",
            format!("/v1/payroll/trips/{trip}/withdrawal"),
            Some(json!({"reason": "Synthetic reason"})),
            ADMINS,
        ),
        // T-0297: as the trips. A new request is for another employee: the fixture employee has his of this year.
        case(
            "GET",
            "/v1/payroll/tickets",
            "/v1/payroll/tickets".to_owned(),
            None,
            EVERYONE,
        ),
        case(
            "POST",
            "/v1/payroll/tickets",
            "/v1/payroll/tickets".to_owned(),
            Some(json!({
                "employee_id": salary_holder, "family_members": 0,
                "year": chrono::Datelike::year(&approvals::saudi_date(chrono::Utc::now())),
            })),
            HR,
        ),
        case(
            "GET",
            "/v1/payroll/tickets/form",
            format!("/v1/payroll/tickets/form?employee_id={employee}"),
            None,
            HR,
        ),
        case(
            "GET",
            "/v1/payroll/tickets/{ticket_id}",
            format!("/v1/payroll/tickets/{ticket}"),
            None,
            HR,
        ),
        case(
            "POST",
            "/v1/payroll/tickets/{ticket_id}/withdrawal",
            format!("/v1/payroll/tickets/{ticket}/withdrawal"),
            Some(json!({"reason": "Synthetic reason"})),
            ADMINS,
        ),
        case(
            "GET",
            "/v1/payroll/company-entry-names",
            "/v1/payroll/company-entry-names".to_owned(),
            None,
            ADMINS,
        ),
        case(
            "PATCH",
            "/v1/payroll/company-entry-names/{code}",
            format!("/v1/payroll/company-entry-names/NAME_{entry_name:016X}"),
            Some(json!({"stopped": true})),
            ADMINS,
        ),
        case(
            "GET",
            "/v1/payroll/company-entry-names/{code}/join",
            format!(
                "/v1/payroll/company-entry-names/{}/join?into={}",
                name(entry_name),
                name(joined_names[1])
            ),
            None,
            ADMINS,
        ),
        // Joined already: the same join again answers 200.
        case(
            "POST",
            "/v1/payroll/company-entry-names/{code}/join",
            format!(
                "/v1/payroll/company-entry-names/{}/join",
                name(joined_names[0])
            ),
            Some(json!({"into": name(joined_names[1]), "check": ""})),
            ADMINS,
        ),
        case(
            "GET",
            "/v1/payroll/entry-names",
            "/v1/payroll/entry-names?kind=DEDUCTION&q=till".to_owned(),
            None,
            ADMINS,
        ),
        case(
            "GET",
            "/v1/payroll/runs/{run_id}/attendance",
            format!("/v1/payroll/runs/{calculated}/attendance"),
            None,
            HR,
        ),
        case(
            "GET",
            "/v1/payroll/runs/{run_id}/columns",
            format!("/v1/payroll/runs/{calculated}/columns"),
            None,
            HR,
        ),
        case(
            "GET",
            "/v1/payroll/runs/{run_id}/comparison",
            format!("/v1/payroll/runs/{calculated}/comparison"),
            None,
            HR,
        ),
        // T-0244 S1: a run not yet sent has no approval parties: the payroll right only.
        case(
            "GET",
            "/v1/payroll/runs/{run_id}/summary",
            format!("/v1/payroll/runs/{calculated}/summary"),
            None,
            HR,
        ),
        // T-0244 S9: its PDF is an export, with the right of the bank file.
        case(
            "GET",
            "/v1/payroll/runs/{run_id}/summary/pdf",
            format!("/v1/payroll/runs/{calculated}/summary/pdf"),
            None,
            ADMINS,
        ),
        // T-0244 S9: the Mudad pre-check reads with the payroll right.
        case(
            "GET",
            "/v1/payroll/runs/{run_id}/mudad-check",
            format!("/v1/payroll/runs/{calculated}/mudad-check"),
            None,
            HR,
        ),
        case(
            "POST",
            "/v1/payroll/runs/{run_id}/review",
            format!("/v1/payroll/runs/{calculated}/review"),
            None,
            ADMINS,
        ),
        case(
            "POST",
            "/v1/payroll/runs/{run_id}/wps-file",
            format!("/v1/payroll/runs/{unpaid}/wps-file"),
            Some(json!({"employee_ids": [employee]})),
            ADMINS,
        ),
        // T-0261: the payment page, and one transfer: another day, paid, cancelled. Its salary is due again after that.
        case(
            "GET",
            "/v1/payroll/runs/{run_id}/payment-blocks",
            format!("/v1/payroll/runs/{unpaid}/payment-blocks"),
            None,
            HR,
        ),
        case(
            "GET",
            "/v1/payroll/runs/{run_id}/payment-blocks/export",
            format!("/v1/payroll/runs/{unpaid}/payment-blocks/export?way=DIRECT"),
            None,
            ADMINS,
        ),
        case(
            "GET",
            "/v1/payroll/transfers",
            "/v1/payroll/transfers?state=PREPARED".to_owned(),
            None,
            HR,
        ),
        case(
            "GET",
            "/v1/payroll/transfers/{transfer_id}",
            format!("/v1/payroll/transfers/{transfer}"),
            None,
            HR,
        ),
        case(
            "PATCH",
            "/v1/payroll/transfers/{transfer_id}",
            format!("/v1/payroll/transfers/{transfer}"),
            Some(json!({ "expected_version": 1, "planned_on": null })),
            ADMINS,
        ),
        case(
            "POST",
            "/v1/payroll/transfers/{transfer_id}/pay",
            format!("/v1/payroll/transfers/{transfer}/pay"),
            Some(json!({
                "expected_version": 2, "paid": {"paid_on": "2026-04-28", "reason": "Synthetic reason"}
            })),
            ADMINS,
        ),
        case(
            "POST",
            "/v1/payroll/transfers/{transfer_id}/cancel",
            format!("/v1/payroll/transfers/{transfer}/cancel"),
            Some(json!({ "expected_version": 3, "reason": "Synthetic reason" })),
            ADMINS,
        ),
        // T-0150: who was paid from a locked run.
        case(
            "GET",
            "/v1/payroll/runs/{run_id}/payments",
            format!("/v1/payroll/runs/{unpaid}/payments"),
            None,
            HR,
        ),
        case(
            "POST",
            "/v1/payroll/runs/{run_id}/payments/record",
            format!("/v1/payroll/runs/{unpaid}/payments/record"),
            Some(json!({
                "payslips": [{"payslip_id": unpaid_payslip, "expected_version": 2}],
                "paid_on": "2026-04-28", "method": "BANK_TRANSFER", "reference": "TRX-1",
                "idempotency_key": Uuid::now_v7()
            })),
            ADMINS,
        ),
        // In this order on one payment: the signed sheet, the sheet taken back, the payment taken back.
        case(
            "POST",
            "/v1/payroll/runs/{run_id}/payments/received",
            format!("/v1/payroll/runs/{paid}/payments/received"),
            Some(json!({
                "payslips": [{"payslip_id": paid_payslip, "expected_version": 1}],
                "received_on": "2026-03-31", "idempotency_key": Uuid::now_v7()
            })),
            ADMINS,
        ),
        case(
            "POST",
            "/v1/payroll/runs/{run_id}/payments/received/undo",
            format!("/v1/payroll/runs/{paid}/payments/received/undo"),
            Some(json!({
                "payslips": [{"payslip_id": paid_payslip, "expected_version": 2}],
                "reason": "Synthetic reason", "idempotency_key": Uuid::now_v7()
            })),
            ADMINS,
        ),
        case(
            "POST",
            "/v1/payroll/runs/{run_id}/payments/undo",
            format!("/v1/payroll/runs/{paid}/payments/undo"),
            Some(json!({
                "payslips": [{"payslip_id": paid_payslip, "expected_version": 3}],
                "reason": "Synthetic reason", "idempotency_key": Uuid::now_v7()
            })),
            ADMINS,
        ),
        // T-0150 slice 3, on the salary that the case before made due again: with the next one, and back.
        case(
            "POST",
            "/v1/payroll/runs/{run_id}/payments/carry",
            format!("/v1/payroll/runs/{paid}/payments/carry"),
            Some(json!({
                "payslips": [{"payslip_id": paid_payslip, "expected_version": 4}],
                "reason": "Synthetic reason", "idempotency_key": Uuid::now_v7()
            })),
            ADMINS,
        ),
        case(
            "POST",
            "/v1/payroll/runs/{run_id}/payments/carry/undo",
            format!("/v1/payroll/runs/{paid}/payments/carry/undo"),
            Some(json!({
                "payslips": [{"payslip_id": paid_payslip, "expected_version": 5}],
                "reason": "Synthetic reason", "idempotency_key": Uuid::now_v7()
            })),
            ADMINS,
        ),
        // T-0280 S7: a raise whose closed months are not paid, for whoever approves.
        case(
            "GET",
            "/v1/payroll/runs/{run_id}/raises-without-past-pay",
            format!("/v1/payroll/runs/{draft}/raises-without-past-pay"),
            None,
            HR,
        ),
        // T-0280 S7: who has months since he joined whose runs were locked without him.
        case(
            "GET",
            "/v1/payroll/runs/{run_id}/late-joiners",
            format!("/v1/payroll/runs/{draft}/late-joiners"),
            None,
            HR,
        ),
        // T-0280 S3m-3: what was paid by hand outside a locked run.
        case(
            "GET",
            "/v1/payroll/runs/{run_id}/outside-payments",
            format!("/v1/payroll/runs/{unpaid}/outside-payments"),
            None,
            HR,
        ),
        case(
            "POST",
            "/v1/payroll/runs/{run_id}/outside-payments/record",
            format!("/v1/payroll/runs/{unpaid}/outside-payments/record"),
            Some(json!({
                "items": [{"employee_id": employee, "code": "ADD_READY_BUSINESS_TRIP", "expected_amount": 40_000}],
                "paid_on": "2026-04-28", "idempotency_key": Uuid::now_v7()
            })),
            ADMINS,
        ),
        case(
            "POST",
            "/v1/payroll/runs/{run_id}/outside-payments/take-back",
            format!("/v1/payroll/runs/{paid}/outside-payments/take-back"),
            Some(json!({ "payment_ids": [paid_by_hand], "reason": "Synthetic reason" })),
            ADMINS,
        ),
        case(
            "GET",
            "/v1/payroll/runs/{run_id}/carried-salaries",
            format!("/v1/payroll/runs/{calculated}/carried-salaries"),
            None,
            HR,
        ),
        case(
            "GET",
            "/v1/payroll/payslips/{payslip_id}/payment-history",
            format!("/v1/payroll/payslips/{paid_payslip}/payment-history"),
            None,
            HR,
        ),
        case(
            "POST",
            "/v1/payroll/runs/{run_id}/lock",
            format!("/v1/payroll/runs/{approved}/lock"),
            None,
            ADMINS,
        ),
        // T-0244 S2: its own right, held by no default role (the owner holds every right).
        case(
            "POST",
            "/v1/payroll/runs/{run_id}/reopen",
            format!("/v1/payroll/runs/{reopenable}/reopen"),
            Some(json!({ "reason": "Synthetic reason to reopen", "expected_reopen_count": 0 })),
            OWNER,
        ),
        // d776-2: the payslips of the locked version, kept at the reopening (read right, as every run read).
        case(
            "GET",
            "/v1/payroll/runs/{run_id}/reopened-payslips",
            format!("/v1/payroll/runs/{reopenable}/reopened-payslips?reopen_count=1"),
            None,
            HR,
        ),
        // T-0203: corrections of locked payslips.
        case(
            "GET",
            "/v1/payroll/runs/{run_id}/payslips/{employee_id}/corrections",
            format!("/v1/payroll/runs/{corrected}/payslips/{employee}/corrections"),
            None,
            HR,
        ),
        case(
            "GET",
            "/v1/payroll/payslip-corrections",
            "/v1/payroll/payslip-corrections".into(),
            None,
            HR,
        ),
        // T-0231: as the payments of a run.
        case(
            "GET",
            "/v1/payroll/open-differences",
            "/v1/payroll/open-differences".into(),
            None,
            HR,
        ),
        case(
            "GET",
            "/v1/payroll/late-unpaid-leave",
            "/v1/payroll/late-unpaid-leave".into(),
            None,
            HR,
        ),
        case(
            "GET",
            "/v1/payroll/open-payments",
            "/v1/payroll/open-payments".into(),
            None,
            HR,
        ),
        case(
            "GET",
            "/v1/payroll/underpaid-sick-leave",
            "/v1/payroll/underpaid-sick-leave".into(),
            None,
            HR,
        ),
        case(
            "GET",
            "/v1/payroll/payslip-corrections/{correction_id}/pdf",
            format!("/v1/payroll/payslip-corrections/{correction}/pdf?language=EN"),
            None,
            HR,
        ),
        case(
            "POST",
            "/v1/payroll/runs/{run_id}/payslips/{employee_id}/corrections/preview",
            format!("/v1/payroll/runs/{locked}/payslips/{employee}/corrections/preview"),
            Some(correction_draft()),
            ADMINS,
        ),
        case(
            "POST",
            "/v1/payroll/runs/{run_id}/payslips/{employee_id}/corrections",
            format!("/v1/payroll/runs/{locked}/payslips/{employee}/corrections"),
            Some(json!({
                "draft": correction_draft(), "check": correction_check, "reason": "Synthetic reason"
            })),
            ADMINS,
        ),
        case(
            "POST",
            "/v1/payroll/payslip-corrections/{correction_id}/cancel",
            format!("/v1/payroll/payslip-corrections/{correction}/cancel"),
            Some(json!({ "reason": "MISTAKE" })),
            ADMINS,
        ),
        // T-0226: what it would do first, then the deletion. Last: the cases above use the draft.
        case(
            "GET",
            "/v1/payroll/runs/{run_id}/deletion",
            format!("/v1/payroll/runs/{draft}/deletion"),
            None,
            ADMINS,
        ),
        case(
            "DELETE",
            "/v1/payroll/runs/{run_id}",
            format!("/v1/payroll/runs/{draft}"),
            None,
            ADMINS,
        ),
    ]
}

/// Payroll runs in three states for the fixture employee's legal entity, an entry on the draft and
/// a recurring component, written through the payroll services by a separate owner (the approved
/// run is moved as the decision job would move it).
async fn payroll_ids(
    db: &TestDb,
    tenant: TenantContext,
    entity: Uuid,
    employee_id: Uuid,
) -> PayrollIds {
    static ACCESS: access::RoleAccess = access::RoleAccess;
    let owner = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::Owner).await;
    let as_owner = access::Caller {
        principal: owner,
        access: &ACCESS,
    };
    let module = payroll::Payroll::new(
        db.app_user().clone(),
        std::sync::Arc::new(kernel::SystemClock),
        std::sync::Arc::new(attendance::NoAbsences),
        None,
    );
    let meta = audit::RequestMeta::default();
    let run = |month: &str| payroll::runs::PayrollRunInput {
        legal_entity_id: entity,
        month: month.to_owned(),
    };
    let draft = create_run(&module, &as_owner, &meta, &run("2026-10"))
        .await
        .unwrap();
    let mut added = Vec::new();
    for name in ["اسم تجريبي", "اسم أول", "اسم ثان"] {
        let input = payroll::runs::RunEntryInput {
            days: None,
            employee_id,
            kind: payroll::runs::EntryKind::Addition,
            code: None,
            name_ar: Some(name.into()),
            name_en: None,
            amount: Some(kernel::Money::from_halalas(10_000)),
            overtime_minutes: None,
            note: None,
            idempotency_key: None,
            consent_on: None,
            reason: None,
            payment_way: None,
        };
        let entry = payroll::runs::add_entry(&module, &as_owner, &meta, draft.id, &input)
            .await
            .unwrap();
        added.push(entry);
    }
    let place = payroll::run_notes::NotePlace {
        run_id: draft.id,
        employee_id,
    };
    let text = payroll::run_notes::PayrollRunNoteInput {
        text: "Synthetic note".into(),
    };
    let note = payroll::run_notes::create(&module, &as_owner, &meta, place, &text)
        .await
        .unwrap()
        .id;
    let codes = [1, 2].map(|at: usize| added[at].code.clone());
    let shown = payroll::name_join::preview(&module, &as_owner, &codes[0], &codes[1])
        .await
        .unwrap();
    let join = payroll::name_join::EntryNameJoinInput {
        into: codes[1].clone(),
        check: shown.check,
    };
    payroll::name_join::join(&module, &as_owner, &meta, &codes[0], &join)
        .await
        .unwrap();
    let digits = |code: &str| u64::from_str_radix(code.trim_start_matches("NAME_"), 16).unwrap();
    let mut runs = Vec::new();
    for month in ["2026-09", "2026-08"] {
        let created = create_run(&module, &as_owner, &meta, &run(month))
            .await
            .unwrap();
        let done = payroll::runs::calculate_run(&module, &as_owner, &meta, created.id)
            .await
            .unwrap();
        runs.push((created.id, done.calculated_at.unwrap()));
    }
    let approved = runs[1].0;
    payroll::runs::review(&module, &as_owner, &meta, approved)
        .await
        .unwrap();
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    sqlx::query("UPDATE payroll_runs SET status = 'APPROVED', approved_at = now() WHERE id = $1")
        .bind(approved)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    // T-0203: two locked months; the first one has a correction that moves nothing between the totals.
    let mut closed = Vec::new();
    for month in ["2026-05", "2026-06"] {
        let id = create_run(&module, &as_owner, &meta, &run(month))
            .await
            .unwrap()
            .id;
        payroll::runs::calculate_run(&module, &as_owner, &meta, id)
            .await
            .unwrap();
        payroll::runs::review(&module, &as_owner, &meta, id)
            .await
            .unwrap();
        let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
        sqlx::query(
            "UPDATE payroll_runs SET status = 'APPROVED', approved_at = now() WHERE id = $1",
        )
        .bind(id)
        .execute(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
        payroll::runs::lock(&module, &as_owner, &meta, id)
            .await
            .unwrap();
        closed.push(id);
    }
    let draft_of = |value: Value| -> payroll::corrections::PayslipCorrectionDraft {
        serde_json::from_value(value).unwrap()
    };
    let both = json!({ "start_from": "PAID", "lines": [
        { "code": "BONUS", "amount": 5_000 }, { "code": "PHONE_BILL", "amount": 5_000 }
    ] });
    let shown = payroll::corrections::preview(
        &module,
        &as_owner,
        closed[0],
        employee_id,
        &draft_of(both.clone()),
    )
    .await
    .unwrap();
    let correction = payroll::corrections::create(
        &module,
        &as_owner,
        &meta,
        closed[0],
        employee_id,
        &payroll::corrections::PayslipCorrectionInput {
            draft: draft_of(both),
            check: shown.check,
            reason: "Synthetic reason".into(),
            consent_on: None,
        },
    )
    .await
    .unwrap();
    let shown = payroll::corrections::preview(
        &module,
        &as_owner,
        closed[1],
        employee_id,
        &draft_of(correction_draft()),
    )
    .await
    .unwrap();
    // T-0150: two locked months, the payment of the second one recorded.
    let mut locked = Vec::new();
    for month in ["2026-04", "2026-03"] {
        let id = create_run(&module, &as_owner, &meta, &run(month))
            .await
            .unwrap()
            .id;
        // T-0280 S3m-3: an amount he gets by hand outside the run.
        let trip = payroll::runs::RunEntryInput {
            employee_id,
            kind: payroll::runs::EntryKind::Addition,
            code: Some("ADD_READY_BUSINESS_TRIP".into()),
            name_ar: None,
            name_en: None,
            amount: Some(kernel::Money::from_halalas(40_000)),
            overtime_minutes: None,
            days: None,
            note: None,
            idempotency_key: None,
            consent_on: None,
            payment_way: None,
            reason: None,
        };
        payroll::runs::add_entry(&module, &as_owner, &meta, id, &trip)
            .await
            .unwrap();
        payroll::runs::calculate_run(&module, &as_owner, &meta, id)
            .await
            .unwrap();
        payroll::runs::review(&module, &as_owner, &meta, id)
            .await
            .unwrap();
        let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
        sqlx::query(
            "UPDATE payroll_runs SET status = 'APPROVED', approved_at = now() WHERE id = $1",
        )
        .bind(id)
        .execute(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
        payroll::runs::lock(&module, &as_owner, &meta, id)
            .await
            .unwrap();
        let payslip = payroll::payslips::get(&module, &as_owner, id, employee_id)
            .await
            .unwrap();
        locked.push((id, payslip.id));
    }
    let [(unpaid, unpaid_payslip), (paid, paid_payslip)] = locked[..] else {
        panic!("two locked runs");
    };
    let by_hand = payroll::outside_payments::record(
        &module,
        &as_owner,
        &meta,
        paid,
        &payroll::outside_payments::OutsidePaymentInput {
            items: vec![payroll::outside_payments::OutsidePaymentTarget {
                employee_id,
                code: "ADD_READY_BUSINESS_TRIP".into(),
                expected_amount: kernel::Money::from_halalas(40_000),
            }],
            paid_on: kernel::CivilDate::from_ymd(2026, 3, 30).unwrap(),
            reference: None,
            idempotency_key: Uuid::now_v7(),
        },
    )
    .await
    .unwrap();
    let paid_by_hand = by_hand.items[0].payment.as_ref().unwrap().id;
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let transfer: Uuid = sqlx::query_scalar(
        "INSERT INTO payroll_transfers (tenant_id, number, run_id, way, state, recorded_singly, created_by_membership_id) \
         SELECT r.tenant_id, 900001, r.id, 'DIRECT', 'PREPARED', true, m.id FROM payroll_runs r, \
         (SELECT id FROM user_memberships LIMIT 1) m WHERE r.id = $1 RETURNING id",
    )
    .bind(unpaid)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO payroll_transfer_people (tenant_id, transfer_id, run_id, employee_id, payslip_id, amount) \
         SELECT tenant_id, $1, run_id, employee_id, id, net_amount FROM payroll_payslips WHERE id = $2",
    )
    .bind(transfer)
    .bind(unpaid_payslip)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    payroll::payments::record(
        &module,
        &as_owner,
        &meta,
        paid,
        &payroll::payments::SalaryPaymentInput {
            payslips: vec![payroll::payments::SalaryPaymentTarget {
                payslip_id: paid_payslip,
                expected_version: 0,
            }],
            paid_on: kernel::CivilDate::from_ymd(2026, 3, 30).unwrap(),
            method: loans::loans::PayoutMethod::BankTransfer,
            reference: Some("TRX-1".into()),
            method_reason: None,
            note: None,
            idempotency_key: Uuid::now_v7(),
        },
    )
    .await
    .unwrap();
    // T-0229: an attendance difference that waits for a consent, as the calculation stores it (the pay of the run
    // does not change), and a court decision of another employee.
    let mut tx = db.migrator().begin().await.unwrap();
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(tenant.tenant_id.as_uuid().to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    let waiting = json!([{ "reason": "CONSENT_MISSING", "difference": {
        "month": "2026-08", "sheet_id": Uuid::now_v7(), "amount": -100, "difference_ids": [Uuid::now_v7()]
    } }]);
    let marked = sqlx::query(
        "UPDATE payroll_payslips SET facts = jsonb_set(facts, '{attendance,waiting}', $3) \
         WHERE run_id = $1 AND employee_id = $2",
    )
    .bind(runs[0].0)
    .bind(employee_id)
    .bind(waiting)
    .execute(&mut *tx)
    .await
    .unwrap();
    assert_eq!(marked.rows_affected(), 1);
    tx.commit().await.unwrap();
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let other: Uuid = sqlx::query_scalar(
        "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
         family_name_en, nationality, gender, hire_date, legal_entity_id) \
         VALUES ($1, 'COURT1', 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', '2027-01-01', $2) \
         RETURNING id",
    )
    .bind(tenant.tenant_id.as_uuid())
    .bind(entity)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let decision = payroll::deduction_limit::CourtDecisionInput {
        reference: "SYN-1".into(),
        decided_on: kernel::CivilDate::from_ymd(2026, 1, 1).unwrap(),
        month_amount: None,
        share_bp: Some(6_000),
    };
    let court_decision = payroll::deduction_limit::create_court_decision(
        &module, &as_owner, &meta, other, &decision,
    )
    .await
    .unwrap()
    .id;
    // T-0244 S7: his salary held from a month no run covers.
    let hold = payroll::holds::SalaryHoldInput {
        from_month: "2030-01".into(),
        reason_code: payroll::holds::SalaryHoldReasonCode::CourtOrder,
        document_reference: "SYN-COURT-1".into(),
        debt_kind: payroll::holds::SalaryHoldDebtKind::Other,
        share_bp: Some(2_500),
        month_amount: None,
        reason: "Synthetic hold reason".into(),
    };
    let salary_hold = payroll::holds::hold(&module, &as_owner, &meta, other, &hold)
        .await
        .unwrap()
        .id;
    let component = payroll::components::create(
        &module,
        &as_owner,
        &meta,
        employee_id,
        &payroll::components::PayComponentInput {
            code: Some("TRANSPORT".into()),
            name_ar: "بدل نقل".into(),
            name_en: Some("Transport".into()),
            amount: kernel::Money::from_halalas(50_000),
            // After the months of the runs: their pay must not change before they are sent (T-0217).
            effective_from: kernel::CivilDate::from_ymd(2026, 12, 1).unwrap(),
            effective_to: None,
        },
    )
    .await
    .unwrap();
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let fresh_entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en, status) \
         VALUES ($1, 'منشأة ثانية', 'Synthetic second', 'active') RETURNING id",
    )
    .bind(tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let reopenable = locked_elsewhere(db, &module, &as_owner, tenant).await;
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let trial_entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) \
         VALUES ($1, 'منشأة ثالثة', 'Synthetic Third') RETURNING id",
    )
    .bind(tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let pay_group = payroll::pay_groups::create(
        &module,
        &as_owner,
        &meta,
        &payroll::pay_groups::PayGroupInput {
            legal_entity_id: entity,
            name_ar: "مجموعة الفرع".into(),
            name_en: Some("Synthetic branch".into()),
        },
    )
    .await
    .unwrap()
    .id;
    let (trip_city, trip) = trip_of(db, &module, &as_owner, employee_id).await;
    let ticket = ticket_of(db, &module, &as_owner, employee_id).await;
    PayrollIds {
        fresh_entity,
        draft: draft.id,
        entry: added[0].id,
        note,
        calculated: runs[0].0,
        calculated_at: runs[0].1,
        approved,
        component: component.id,
        entry_name: digits(&added[0].code),
        joined_names: [digits(&codes[0]), digits(&codes[1])],
        corrected: closed[0],
        correction: correction.id,
        locked: closed[1],
        correction_check: Box::leak(shown.check.into_boxed_str()),
        unpaid,
        unpaid_payslip,
        paid,
        paid_payslip,
        paid_by_hand,
        transfer,
        court_decision,
        salary_hold,
        salary_holder: other,
        reopenable,
        trip_city,
        trip,
        ticket,
        trial_entity,
        pay_group,
    }
}

/// T-0297: a ticket policy that pays every year, and the request of this employee for this year, approved as the decision job would
/// approve one while no cost is written for his nationality: nothing is paid for it.
async fn ticket_of(
    db: &TestDb,
    module: &payroll::Payroll,
    as_owner: &access::Caller<'_>,
    employee_id: Uuid,
) -> Uuid {
    let meta = audit::RequestMeta::default();
    payroll::ticket_policy::set(
        module,
        as_owner,
        &meta,
        &payroll::ticket_policy::TicketPolicyInput {
            pays: payroll::ticket_policy::TicketPayment::Yearly,
            includes_family: false,
            max_family_members: 0,
            expected_version: 0,
        },
    )
    .await
    .unwrap();
    let ticket = payroll::tickets::submit(
        module,
        as_owner,
        &meta,
        &payroll::tickets::TicketInput {
            employee_id: Some(employee_id),
            year: chrono::Datelike::year(&module.today()),
            family_members: 0,
        },
    )
    .await
    .unwrap();
    let tenant = as_owner.principal.tenant;
    let mut tx = db.app_worker().begin_tenant(&tenant).await.unwrap();
    sqlx::query(
        "UPDATE payroll_ticket_requests SET status = 'APPROVED', decided_at = now(), amount_problem = 'NO_TICKET_COST' WHERE id = $1",
    )
    .bind(ticket.id)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    ticket.id
}

/// T-0270: a trip policy with one city and this employee, and his trip to it, approved as the decision job would approve one whose
/// policy changed in between: nothing is paid for it.
async fn trip_of(
    db: &TestDb,
    module: &payroll::Payroll,
    as_owner: &access::Caller<'_>,
    employee_id: Uuid,
) -> (Uuid, Uuid) {
    let meta = audit::RequestMeta::default();
    let city = payroll::trip_policies::add_city(
        module,
        as_owner,
        &meta,
        &payroll::trip_policies::TripCityInput {
            name: "Matrix city".into(),
        },
    )
    .await
    .unwrap();
    let money = kernel::Money::from_halalas;
    payroll::trip_policies::create(
        module,
        as_owner,
        &meta,
        &payroll::trip_policies::TripPolicyInput {
            name: "Matrix trips".into(),
            stay_basis: payroll::trip_policies::TripStayBasis::PerDay,
            destinations: vec![payroll::trip_policies::TripDestinationInput {
                city_id: city.id,
                travel_days: 1,
                accommodation: money(20_000),
                transport: money(10_000),
                food: money(5_000),
            }],
            employee_ids: vec![employee_id],
        },
    )
    .await
    .unwrap();
    let day = kernel::CivilDate::from_naive(
        (chrono::Utc::now() + chrono::Duration::days(30)).date_naive(),
    );
    let trip = payroll::trips::submit(
        module,
        as_owner,
        &meta,
        &payroll::trips::TripInput {
            employee_id: Some(employee_id),
            city_id: city.id,
            first_day: day,
            last_day: day,
            purpose: "Matrix trip".into(),
            allowances: payroll::trip_amount::TripAllowances {
                accommodation: true,
                transport: false,
                food: false,
            },
        },
    )
    .await
    .unwrap();
    let tenant = as_owner.principal.tenant;
    let mut tx = db.app_worker().begin_tenant(&tenant).await.unwrap();
    sqlx::query(
        "UPDATE payroll_trips SET status = 'APPROVED', decided_at = now(), amount_problem = 'NO_TRIP_POLICY' WHERE id = $1",
    )
    .bind(trip.id)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    (city.id, trip.id)
}

/// T-0244 S2: a run of January 2026 for a second legal entity with no employee, moved to LOCKED as the services and
/// the decision job would move it (the state machine of migration 0037 checks every step).
async fn locked_elsewhere(
    db: &TestDb,
    module: &payroll::Payroll,
    as_owner: &access::Caller<'_>,
    tenant: TenantContext,
) -> Uuid {
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) \
         VALUES ($1, 'منشأة ثانية', 'Synthetic Second') RETURNING id",
    )
    .bind(tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let input = payroll::runs::PayrollRunInput {
        legal_entity_id: entity,
        month: "2026-01".to_owned(),
    };
    let run = payroll::runs::create(module, as_owner, &audit::RequestMeta::default(), &input)
        .await
        .unwrap()
        .id;
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    for step in [
        "UPDATE payroll_runs SET status = 'CALCULATED', calculated_at = now() WHERE id = $1",
        "UPDATE payroll_runs SET status = 'REVIEWED', reviewed_at = now() WHERE id = $1",
        "UPDATE payroll_runs SET status = 'APPROVED', approved_at = now() WHERE id = $1",
        "UPDATE payroll_runs SET status = 'LOCKED', locked_at = now() WHERE id = $1",
    ] {
        sqlx::query(step).bind(run).execute(&mut *tx).await.unwrap();
    }
    tx.commit().await.unwrap();
    run
}

/// T-0122: `/v1/loans/*` + `/v1/eos/*`. Loans: the company list and the fixture employee's loan
/// need `loans.loan.read` covering him (HR: he is nobody's own and in no team); a request on his
/// behalf `loans.loan.request_on_behalf` (HR); early settlement `loans.loan.manage` (owner,
/// hr_admin). End of service is company-wide (scope ALL): reads `eos.settlement.read` (HR), writes
/// `eos.settlement.manage` / `eos.rule.manage` (owner, hr_admin). Order matters: the draft is read
/// and recalculated before it is submitted.
fn eos_loans_cases(fixture: &Fixture) -> Vec<Case> {
    let employee = fixture.employee_id;
    let EosIds {
        loan,
        unpaid_request,
        awaiting_payout,
        loan_to_cancel,
        loan_months: (months_loan, months_skip),
        loan_type,
        draft,
        to_submit,
        to_cancel,
        to_pay,
        to_reverse,
        free_employee,
        exit_free_employee,
        exit_case,
        exit_employee,
        exit_to_cancel,
        exit_to_close,
        award,
        award_edit,
        entry,
        remark,
    } = fixture.eos;
    // Today in Saudi Arabia (the payment date may not be in the future).
    let today = (chrono::Utc::now() + chrono::TimeDelta::hours(3)).date_naive();
    let case = |method, template, uri: String, body, allowed| Case {
        method,
        template,
        uri,
        body,
        allowed,
    };
    let mut rules = serde_json::to_value(eos::rules::default_rules()).unwrap();
    rules["first_rate_bp"] = json!(5_500);
    vec![
        case("GET", "/v1/loans", "/v1/loans".into(), None, HR),
        case(
            "POST",
            "/v1/loans",
            "/v1/loans".into(),
            Some(json!({
                "employee_id": employee, "kind": "ADVANCE", "principal": 100000, "installment_count": 1,
                "first_month": "2027-02"
            })),
            HR,
        ),
        case(
            "GET",
            "/v1/loans/{loan_id}",
            format!("/v1/loans/{loan}"),
            None,
            HR,
        ),
        // T-0154: the loan life after approval. Order: postpone (version 1 → 2), reschedule
        // (2 → 3), then the early settlement completes the loan.
        case(
            "POST",
            "/v1/loans/preview",
            "/v1/loans/preview".into(),
            Some(json!({
                "employee_id": employee, "kind": "ADVANCE", "principal": 100000, "installment_count": 1,
                "first_month": "2027-02"
            })),
            HR,
        ),
        case(
            "GET",
            "/v1/loans/summary",
            "/v1/loans/summary".into(),
            None,
            HR,
        ),
        case(
            "GET",
            "/v1/loan-types",
            "/v1/loan-types".into(),
            None,
            EVERYONE,
        ),
        // T-0280 S4c: nothing is stated, so nothing changes.
        case(
            "PUT",
            "/v1/loan-types/{loan_type_id}/legal-entities/{legal_entity_id}",
            format!(
                "/v1/loan-types/{loan_type}/legal-entities/{}",
                fixture.legal_entity_id
            ),
            Some(json!({"expected_version": 0})),
            ADMINS,
        ),
        // Read with `platform.settings.read` too, as the company's loan settings are; changed by who manages loans.
        case(
            "GET",
            "/v1/loan-policy",
            format!(
                "/v1/loan-policy?legal_entity_id={}",
                fixture.legal_entity_id
            ),
            None,
            HR,
        ),
        case(
            "GET",
            "/v1/loan-policy/legal-entities",
            "/v1/loan-policy/legal-entities".into(),
            None,
            HR,
        ),
        case(
            "PUT",
            "/v1/loan-policy/legal-entities/{legal_entity_id}",
            format!("/v1/loan-policy/legal-entities/{}", fixture.legal_entity_id),
            Some(json!({"expected_version": 0})),
            ADMINS,
        ),
        // Nothing differs, so it answers 200 for everybody who may.
        case(
            "PATCH",
            "/v1/loan-types/{loan_type_id}",
            format!("/v1/loan-types/{loan_type}"),
            Some(json!({"expected_version": 1, "stopped": false})),
            ADMINS,
        ),
        case(
            "GET",
            "/v1/loans/missing-consent",
            "/v1/loans/missing-consent".into(),
            None,
            HR,
        ),
        // T-0279 S5: the way it has already, so nothing changes.
        case(
            "POST",
            "/v1/loans/{loan_id}/payout-way",
            format!("/v1/loans/{loan_to_cancel}/payout-way"),
            Some(json!({"payout_way": "OUTSIDE"})),
            ADMINS,
        ),
        case(
            "POST",
            "/v1/loans/{loan_id}/disburse",
            format!("/v1/loans/{awaiting_payout}/disburse"),
            Some(json!({"paid_on": today.to_string(), "method": "CASH"})),
            ADMINS,
        ),
        // T-0196: the payment just recorded.
        case(
            "POST",
            "/v1/loans/{loan_id}/disbursement/corrections",
            format!("/v1/loans/{awaiting_payout}/disbursement/corrections"),
            Some(json!({
                "paid_on": today.to_string(), "method": "CHEQUE", "reference": "SYN-1",
                "reason": "Synthetic correction reason", "corrections_seen": 0
            })),
            ADMINS,
        ),
        case(
            "POST",
            "/v1/loans/{loan_id}/cancel",
            format!("/v1/loans/{loan_to_cancel}/cancel"),
            Some(json!({"reason": "Synthetic cancel reason"})),
            ADMINS,
        ),
        case(
            "POST",
            "/v1/loans/{loan_id}/reschedule/preview",
            format!("/v1/loans/{loan}/reschedule/preview"),
            Some(json!({"from_month": "2027-04", "installment_count": 2})),
            HR,
        ),
        case(
            "POST",
            "/v1/loans/{loan_id}/postpone",
            format!("/v1/loans/{loan}/postpone"),
            Some(json!({
                "installment_seqs": [1], "reason": "Synthetic postpone reason", "schedule_version": 1
            })),
            ADMINS,
        ),
        // T-0279, in this order: the amount (version 1 -> 2), the undo (2 -> 3: January is installment 5), a skip.
        case(
            "POST",
            "/v1/loans/{loan_id}/change-amount",
            format!("/v1/loans/{months_loan}/change-amount"),
            Some(json!({"installment_seq": 1, "amount": 100100, "schedule_version": 1})),
            ADMINS,
        ),
        case(
            "POST",
            "/v1/loans/{loan_id}/skipped-months/{skip_id}/undo",
            format!("/v1/loans/{months_loan}/skipped-months/{months_skip}/undo"),
            Some(json!({"schedule_version": 2})),
            ADMINS,
        ),
        case(
            "POST",
            "/v1/loans/{loan_id}/skipped-months",
            format!("/v1/loans/{months_loan}/skipped-months"),
            Some(json!({"installment_seq": 5, "schedule_version": 3})),
            ADMINS,
        ),
        // T-0279 S4: no ready role but the company owner's.
        case(
            "POST",
            "/v1/loans/{loan_id}/forgive",
            format!("/v1/loans/{months_loan}/forgive"),
            Some(json!({"reason": "Synthetic forgiving reason", "schedule_version": 4})),
            OWNER,
        ),
        case(
            "POST",
            "/v1/loans/{loan_id}/reschedule",
            format!("/v1/loans/{loan}/reschedule"),
            Some(json!({
                "from_month": "2027-04", "installment_count": 2,
                "reason": "Synthetic reschedule reason", "schedule_version": 2
            })),
            ADMINS,
        ),
        case(
            "GET",
            "/v1/loans/{loan_id}/consent",
            format!("/v1/loans/{loan}/consent"),
            None,
            HR,
        ),
        case(
            "GET",
            "/v1/loans/{loan_id}/change-requests",
            format!("/v1/loans/{loan}/change-requests"),
            None,
            HR,
        ),
        case(
            "GET",
            "/v1/loans/{loan_id}/timeline",
            format!("/v1/loans/{loan}/timeline"),
            None,
            HR,
        ),
        case(
            "GET",
            "/v1/loans/{loan_id}/settlements",
            format!("/v1/loans/{loan}/settlements"),
            None,
            HR,
        ),
        case(
            "POST",
            "/v1/loans/{loan_id}/additions",
            format!("/v1/loans/{loan}/additions"),
            Some(json!({"guarantor_names": "Synthetic Guarantor"})),
            ADMINS,
        ),
        case(
            "GET",
            "/v1/loans/{loan_id}/statement/pdf",
            format!("/v1/loans/{loan}/statement/pdf"),
            None,
            HR,
        ),
        // T-0196: closed first, or the settlement below would have to name it.
        case(
            "POST",
            "/v1/loans/{loan_id}/change-requests/{request_id}/close",
            format!("/v1/loans/{loan}/change-requests/{unpaid_request}/close"),
            Some(json!({"reason": "Synthetic closing reason"})),
            ADMINS,
        ),
        case(
            "POST",
            "/v1/loans/{loan_id}/settle",
            format!("/v1/loans/{loan}/settle"),
            None,
            ADMINS,
        ),
        case("GET", "/v1/eos/rules", "/v1/eos/rules".into(), None, HR),
        case(
            "POST",
            "/v1/eos/rules",
            "/v1/eos/rules".into(),
            Some(json!({"effective_from": "2031-01-01", "rules": rules})),
            ADMINS,
        ),
        // T-0290 S-C: nothing is stated, so nothing changes.
        case(
            "GET",
            "/v1/eos/settlement-settings",
            "/v1/eos/settlement-settings".into(),
            None,
            HR,
        ),
        case(
            "PUT",
            "/v1/eos/settlement-settings",
            "/v1/eos/settlement-settings".into(),
            Some(
                json!({"final_needs_sheet": false, "leave_needs_sheet": false, "advance_min_days": null,
                        "expected_version": 0}),
            ),
            ADMINS,
        ),
        case(
            "PUT",
            "/v1/eos/settlement-settings/groups/{pay_group_id}",
            format!(
                "/v1/eos/settlement-settings/groups/{}",
                fixture.payroll.pay_group
            ),
            Some(json!({"basis": "FULL", "allowance_codes": [], "expected_version": 0})),
            ADMINS,
        ),
        // T-0290 S-B: a month of wage for every year of service, which is more than the law.
        case(
            "GET",
            "/v1/eos/settlement-formulas",
            "/v1/eos/settlement-formulas".into(),
            None,
            HR,
        ),
        case(
            "POST",
            "/v1/eos/settlement-formulas/groups/{pay_group_id}",
            format!(
                "/v1/eos/settlement-formulas/groups/{}",
                fixture.payroll.pay_group
            ),
            Some(
                json!({"formula": "AWARD", "effective_from": "2031-01-01", "expected_last_id": null,
                "parts": [{"type": "VARIABLE", "key": "AWARD_WAGE"}, {"type": "OPERATOR", "name": "TIMES"},
                          {"type": "VARIABLE", "key": "SERVICE_YEARS"}]}),
            ),
            ADMINS,
        ),
        case(
            "POST",
            "/v1/eos/settlement-formulas/preview",
            "/v1/eos/settlement-formulas/preview".into(),
            Some(json!({"formula": "AWARD", "parts": [{"type": "VARIABLE", "key": "AWARD_WAGE"}]})),
            HR,
        ),
        case(
            "GET",
            "/v1/eos/settlements",
            "/v1/eos/settlements".into(),
            None,
            HR,
        ),
        // T-0290 S-D.
        case(
            "GET",
            "/v1/eos/settlements/xlsx",
            "/v1/eos/settlements/xlsx?status=DRAFT,CONFIRMED&sort=EMPLOYEE".into(),
            None,
            ADMINS,
        ),
        case(
            "POST",
            "/v1/eos/settlements",
            "/v1/eos/settlements".into(),
            Some(json!({
                "employee_id": free_employee, "termination_type": "CONTRACT_END",
                "last_working_day": "2026-12-31"
            })),
            ADMINS,
        ),
        case(
            "GET",
            "/v1/eos/settlements/{settlement_id}",
            format!("/v1/eos/settlements/{draft}"),
            None,
            HR,
        ),
        case(
            "GET",
            "/v1/eos/settlements/{settlement_id}/document",
            format!("/v1/eos/settlements/{draft}/document"),
            None,
            HR,
        ),
        // T-0290 S-G: what somebody puts into a draft by hand. Before the recalculation: the award is the one that was read.
        case(
            "GET",
            "/v1/eos/settlements/{settlement_id}/items",
            format!("/v1/eos/settlements/{draft}/items?kind=ADDITION"),
            None,
            ADMINS,
        ),
        case(
            "POST",
            "/v1/eos/settlements/{settlement_id}/entries",
            format!("/v1/eos/settlements/{draft}/entries"),
            Some(json!({
                "kind": "ADDITION", "code": "BONUS", "amount": 1_000, "idempotency_key": Uuid::now_v7()
            })),
            ADMINS,
        ),
        // It has this trip already: nothing changes.
        case(
            "POST",
            "/v1/eos/settlements/{settlement_id}/requests",
            format!("/v1/eos/settlements/{draft}/requests"),
            Some(json!({"requests": [{"kind": "BUSINESS_TRIP", "request_id": TAKEN_TRIP}]})),
            ADMINS,
        ),
        case(
            "PUT",
            "/v1/eos/settlements/{settlement_id}/entries/{entry_id}",
            format!("/v1/eos/settlements/{draft}/entries/{entry}"),
            Some(json!({"amount": 2_000, "expected_version": 1})),
            ADMINS,
        ),
        case(
            "DELETE",
            "/v1/eos/settlements/{settlement_id}/entries/{entry_id}",
            format!("/v1/eos/settlements/{draft}/entries/{entry}?expected_version=2"),
            None,
            ADMINS,
        ),
        // Back to the calculated amount, so that the draft is sent below after its recalculation.
        case(
            "PUT",
            "/v1/eos/settlements/{settlement_id}/amounts",
            format!("/v1/eos/settlements/{draft}/amounts"),
            Some(json!({
                "part": "AWARD", "amount": null, "seen_calculated": award, "expected_edit_id": award_edit,
                "reason": "Synthetic matrix reason"
            })),
            ADMINS,
        ),
        case(
            "GET",
            "/v1/eos/settlements/{settlement_id}/amounts",
            format!("/v1/eos/settlements/{draft}/amounts"),
            None,
            HR,
        ),
        case(
            "GET",
            "/v1/eos/settlements/{settlement_id}/attendance-sheet",
            format!("/v1/eos/settlements/{draft}/attendance-sheet"),
            None,
            HR,
        ),
        case(
            "POST",
            "/v1/eos/settlements/{settlement_id}/remarks",
            format!("/v1/eos/settlements/{draft}/remarks"),
            Some(json!({"body": "Synthetic remark", "idempotency_key": Uuid::now_v7()})),
            ADMINS,
        ),
        case(
            "PUT",
            "/v1/eos/settlements/{settlement_id}/remarks/{remark_id}",
            format!("/v1/eos/settlements/{draft}/remarks/{remark}"),
            Some(json!({"body": "Synthetic remark", "expected_version": 1})),
            ADMINS,
        ),
        case(
            "DELETE",
            "/v1/eos/settlements/{settlement_id}/remarks/{remark_id}",
            format!("/v1/eos/settlements/{draft}/remarks/{remark}?expected_version=2"),
            None,
            ADMINS,
        ),
        case(
            "POST",
            "/v1/eos/settlements/{settlement_id}/recalculate",
            format!("/v1/eos/settlements/{draft}/recalculate"),
            Some(json!({"termination_type": "RETIREMENT"})),
            ADMINS,
        ),
        // T-0125: the fixture employee holds un-returned custody (custody fixture), so the draft
        // is sent only after HR waives it.
        case(
            "PUT",
            "/v1/eos/settlements/{settlement_id}/custody",
            format!("/v1/eos/settlements/{draft}/custody"),
            Some(
                json!({"charges": [], "override_reason": "Synthetic matrix waiver of the custody"}),
            ),
            ADMINS,
        ),
        // T-0152 S2: what HR says about the exit lines of a draft (nothing to confirm on this one).
        case(
            "PUT",
            "/v1/eos/settlements/{settlement_id}/exit-lines",
            format!("/v1/eos/settlements/{draft}/exit-lines"),
            Some(json!({"deduct_notice_owed": false, "confirm_notice_and_compensation": false})),
            ADMINS,
        ),
        // T-0152 S2: the payment of a CONFIRMED settlement, `eos.settlement.manage` as its other writes.
        case(
            "POST",
            "/v1/eos/settlements/{settlement_id}/payment",
            format!("/v1/eos/settlements/{to_pay}/payment"),
            Some(json!({
                "paid_on": today, "method": "BANK_TRANSFER", "reference": "TRX-1",
                "idempotency_key": Uuid::now_v7()
            })),
            ADMINS,
        ),
        // The same key for everybody: the first one allowed reverses, the next one gets the same answer.
        case(
            "POST",
            "/v1/eos/settlements/{settlement_id}/payment/reversal",
            format!("/v1/eos/settlements/{}/payment/reversal", to_reverse.0),
            Some(json!({
                "payment_id": to_reverse.1, "reason": "Synthetic reason",
                "idempotency_key": Uuid::now_v7()
            })),
            ADMINS,
        ),
        case(
            "POST",
            "/v1/eos/settlements/{settlement_id}/submit",
            format!("/v1/eos/settlements/{to_submit}/submit"),
            None,
            ADMINS,
        ),
        case(
            "POST",
            "/v1/eos/settlements/{settlement_id}/cancel",
            format!("/v1/eos/settlements/{to_cancel}/cancel"),
            None,
            ADMINS,
        ),
        // T-0152: exit cases, `eos.exit.read` / `eos.exit.manage` (owner, hr_admin). Order: the case
        // is read and changed (version 1 → 2) before it is confirmed.
        case(
            "GET",
            "/v1/eos/exit-cases",
            "/v1/eos/exit-cases?status=DRAFT&sort=PROGRESS&overdue=false".into(),
            None,
            ADMINS,
        ),
        case(
            "POST",
            "/v1/eos/exit-cases",
            "/v1/eos/exit-cases".into(),
            Some(json!({
                "employee_id": exit_free_employee, "initiated_by": "EMPLOYER", "legal_reason": "CLOSURE",
                "notice_date": "2026-12-01", "last_working_day": "2026-12-31"
            })),
            ADMINS,
        ),
        case(
            "GET",
            "/v1/eos/exit-cases/{case_id}",
            format!("/v1/eos/exit-cases/{exit_case}"),
            None,
            ADMINS,
        ),
        case(
            "GET",
            "/v1/people/employees/{employee_id}/exit-case",
            format!("/v1/people/employees/{exit_employee}/exit-case"),
            None,
            ADMINS,
        ),
        case(
            "PATCH",
            "/v1/eos/exit-cases/{case_id}",
            format!("/v1/eos/exit-cases/{exit_case}"),
            Some(json!({"version": 1, "rehire_eligible": true})),
            ADMINS,
        ),
        case(
            "POST",
            "/v1/eos/exit-cases/{case_id}/confirm",
            format!("/v1/eos/exit-cases/{exit_case}/confirm"),
            Some(json!({"version": 2})),
            ADMINS,
        ),
        case(
            "POST",
            "/v1/eos/exit-cases/{case_id}/cancel",
            format!("/v1/eos/exit-cases/{exit_to_cancel}/cancel"),
            Some(json!({"version": 1, "reason": "DECIDED_OTHERWISE"})),
            ADMINS,
        ),
        case(
            "POST",
            "/v1/eos/exit-cases/{case_id}/close",
            format!("/v1/eos/exit-cases/{exit_to_close}/close"),
            Some(
                json!({"version": 2, "reason": "RECEIVED", "note": "Synthetic note of the matrix"}),
            ),
            ADMINS,
        ),
        // T-0257 S1: resignation requests. The caller's own list needs `approvals.request.submit` (every role; no
        // employee file: an empty list); HR's list and the company's switch need `eos.exit.read` (owner, hr_admin).
        case(
            "GET",
            "/v1/me/resignation-requests",
            "/v1/me/resignation-requests".into(),
            None,
            EVERYONE,
        ),
        case(
            "GET",
            "/v1/eos/resignation-settings",
            "/v1/eos/resignation-settings".into(),
            None,
            ADMINS,
        ),
        case(
            "GET",
            "/v1/eos/resignation-requests",
            "/v1/eos/resignation-requests?status=PENDING".into(),
            None,
            ADMINS,
        ),
    ]
}

/// An ACTIVE loan of the fixture employee (written as the decision job would activate it), two
/// settlement drafts (fixture employee + a second employee) and a third employee without one.
/// T-0123: `/v1/letters/*`. The company list, the fixture employee's letter and its PDF need
/// `letters.letter.read` covering him (HR: he is nobody's own and in no team); a request on his
/// behalf `letters.letter.request_on_behalf` (HR); revoke `letters.letter.revoke` (owner,
/// hr_admin); templates, kinds and numbering read HR, edit and preview owner + hr_admin; issue again
/// HR. Order: the PDF before the revoke.
fn letters_cases(fixture: &Fixture) -> Vec<Case> {
    let employee = fixture.employee_id;
    let letter = fixture.letter;
    let failed_letter = fixture.failed_letter;
    let case = |method, template, uri: String, body, allowed| Case {
        method,
        template,
        uri,
        body,
        allowed,
    };
    vec![
        case("GET", "/v1/letters", "/v1/letters".into(), None, HR),
        case(
            "POST",
            "/v1/letters",
            "/v1/letters".into(),
            Some(json!({
                "employee_id": employee, "letter_type": "EXPERIENCE", "language": "EN"
            })),
            HR,
        ),
        case(
            "GET",
            "/v1/letters/{letter_id}",
            format!("/v1/letters/{letter}"),
            None,
            HR,
        ),
        case(
            "GET",
            "/v1/letters/{letter_id}/pdf",
            format!("/v1/letters/{letter}/pdf"),
            None,
            HR,
        ),
        case(
            "POST",
            "/v1/letters/{letter_id}/revoke",
            format!("/v1/letters/{letter}/revoke"),
            None,
            ADMINS,
        ),
        case(
            "GET",
            "/v1/letters/templates",
            "/v1/letters/templates".into(),
            None,
            HR,
        ),
        case(
            "PUT",
            "/v1/letters/templates/{letter_type}/{language}",
            "/v1/letters/templates/NOC/AR".into(),
            Some(json!({
                "title": "خطاب عدم ممانعة", "body": "لا تمانع {{company.name}}: {{letter.purpose}}",
                "active": true
            })),
            ADMINS,
        ),
        // T-0176 S1: kinds, versions, the field catalog and the preview. Read = HR, write and
        // preview = owner + hr_admin. Order: the kind is created before it is changed.
        case(
            "GET",
            "/v1/letters/kinds",
            "/v1/letters/kinds".into(),
            None,
            HR,
        ),
        case(
            "POST",
            "/v1/letters/kinds",
            "/v1/letters/kinds".into(),
            Some(json!({
                "code": "co_matrix", "name_ar": "خطاب تجريبي", "name_en": "Matrix letter",
                "self_service": true, "needs_addressee": false, "needs_purpose": false,
                "answer_fields": [], "date_style": "COMPANY",
                "templates": {
                    "ar": {"title": "خطاب", "body": "{{employee.name}}"},
                    "en": {"title": "Letter", "body": "{{employee.name}}"}
                }
            })),
            ADMINS,
        ),
        case(
            "PATCH",
            "/v1/letters/kinds/{code}",
            "/v1/letters/kinds/co_matrix".into(),
            Some(json!({"self_service": false})),
            ADMINS,
        ),
        case(
            "PUT",
            "/v1/letters/kinds/{code}/templates/{language}",
            "/v1/letters/kinds/co_matrix/templates/EN".into(),
            Some(json!({"title": "Letter", "body": "{{employee.name}} {{letter.date}}"})),
            ADMINS,
        ),
        case(
            "GET",
            "/v1/letters/kinds/{code}/templates/{language}/versions",
            "/v1/letters/kinds/NOC/templates/AR/versions".into(),
            None,
            HR,
        ),
        case(
            "GET",
            "/v1/letters/placeholders",
            "/v1/letters/placeholders".into(),
            None,
            HR,
        ),
        case(
            "POST",
            "/v1/letters/preview",
            "/v1/letters/preview".into(),
            Some(json!({
                "language": "AR", "title": "خطاب", "body": "{{employee.name}}", "date_style": "BOTH"
            })),
            ADMINS,
        ),
        // T-0176 S2: the kinds one may request for the fixture employee (on behalf = HR), issuing
        // a letter whose issue failed once more (`letters.letter.reissue`: HR), and the numbering
        // (read HR, change owner + hr_admin).
        case(
            "GET",
            "/v1/letters/requestable",
            format!("/v1/letters/requestable?employee_id={employee}"),
            None,
            HR,
        ),
        case(
            "POST",
            "/v1/letters/{letter_id}/issue",
            format!("/v1/letters/{failed_letter}/issue"),
            None,
            HR,
        ),
        case(
            "GET",
            "/v1/letters/numbering",
            "/v1/letters/numbering".into(),
            None,
            HR,
        ),
        case(
            "PUT",
            "/v1/letters/numbering",
            "/v1/letters/numbering".into(),
            Some(json!({"mode": "OFF", "series": []})),
            ADMINS,
        ),
    ]
}

/// An ISSUED letter of the fixture employee, written the way the decision job does (the hash
/// derives from the letter id: unique across the per-role tenants).
async fn issued_letter(db: &TestDb, tenant: TenantContext, employee_id: Uuid) -> Uuid {
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let t = *tenant.tenant_id.as_uuid();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO hr_letters (tenant_id, employee_id, letter_type, language) \
         VALUES ($1, $2, 'SALARY_CERTIFICATE', 'AR') RETURNING id",
    )
    .bind(t)
    .bind(employee_id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE hr_letters SET status = 'ISSUED', decided_at = now(), issued_at = now(), issued_on = DATE '2026-12-12', \
         pdf = '\\x255044462d'::bytea, pdf_sha256 = sha256('\\x255044462d'::bytea), \
         verification_hash = sha256(convert_to(id::text, 'UTF8')) WHERE tenant_id = $1 AND id = $2",
    )
    .bind(t)
    .bind(id)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

/// A letter of the fixture employee whose issue failed on a missing value, tied to
/// `approval_request` (the letters module only needs the id of a request).
async fn failed_letter(
    db: &TestDb,
    tenant: TenantContext,
    employee_id: Uuid,
    approval_request: Uuid,
) -> Uuid {
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let t = *tenant.tenant_id.as_uuid();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO hr_letters (tenant_id, employee_id, letter_type, language) \
         VALUES ($1, $2, 'NOC', 'AR') RETURNING id",
    )
    .bind(t)
    .bind(employee_id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE hr_letters SET status = 'ISSUE_FAILED', decided_at = now(), approval_request_id = $3, \
         failure_code = 'MISSING_VALUE:employee.job_title' WHERE tenant_id = $1 AND id = $2",
    )
    .bind(t)
    .bind(id)
    .bind(approval_request)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

/// T-0279: [`EosIds::loan_months`].
async fn loan_months(db: &TestDb, tenant: TenantContext, entity: Uuid) -> (Uuid, Uuid) {
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let t = *tenant.tenant_id.as_uuid();
    let loan: Uuid = sqlx::query_scalar(
        "WITH e AS (INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
           family_name_en, nationality, gender, hire_date, legal_entity_id) \
         VALUES ($1, 'LNM01', 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2022-01-01', $2) \
         RETURNING id) \
         INSERT INTO loans (tenant_id, employee_id, kind, principal, installment_count, first_month) \
         SELECT $1, id, 'LOAN', 200000, 2, DATE '2032-01-01' FROM e RETURNING id",
    )
    .bind(t)
    .bind(entity)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let skip: Uuid = sqlx::query_scalar(
        "INSERT INTO loan_skipped_months (tenant_id, loan_id, month, amount, counted) \
         VALUES ($1, $2, DATE '2032-01-01', 100000, false) RETURNING id",
    )
    .bind(t)
    .bind(loan)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO loan_installments (tenant_id, loan_id, seq, due_month, amount, added_by_skip_id) \
         VALUES ($1, $2, 1, DATE '2032-02-01', 100000, NULL), ($1, $2, 2, DATE '2032-03-01', 100000, $3)",
    )
    .bind(t)
    .bind(loan)
    .bind(skip)
    .execute(&mut *tx)
    .await
    .unwrap();
    for sql in [
        "UPDATE loans SET status = 'ACTIVE', decided_at = now() WHERE id = $1",
        "UPDATE loans SET disbursed_on = CURRENT_DATE, disbursement_method = 'CASH', \
         disbursement_recorded_at = now() WHERE id = $1",
    ] {
        sqlx::query(sql).bind(loan).execute(&mut *tx).await.unwrap();
    }
    tx.commit().await.unwrap();
    (loan, skip)
}

/// A trip that the draft settlement of the fixture pays.
const TAKEN_TRIP: &str = "01900000-0000-7000-8000-000000000181";

async fn eos_ids(db: &TestDb, tenant: TenantContext, entity: Uuid, employee_id: Uuid) -> EosIds {
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let t = *tenant.tenant_id.as_uuid();
    let mut employees = Vec::new();
    for code in ["EOS01", "EOS02", "EOS03", "EOS04", "EOS05"] {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
             family_name_en, nationality, gender, hire_date, legal_entity_id) \
             VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2022-01-01', $3) \
             RETURNING id",
        )
        .bind(t)
        .bind(code)
        .bind(entity)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        employees.push(id);
    }
    let loan: Uuid = sqlx::query_scalar(
        "INSERT INTO loans (tenant_id, employee_id, kind, principal, installment_count, first_month) \
         VALUES ($1, $2, 'LOAN', 200000, 2, DATE '2027-01-01') RETURNING id",
    )
    .bind(t)
    .bind(employee_id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO loan_installments (tenant_id, loan_id, seq, due_month, amount) \
         VALUES ($1, $2, 1, DATE '2027-01-01', 100000), ($1, $2, 2, DATE '2027-02-01', 100000)",
    )
    .bind(t)
    .bind(loan)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query("UPDATE loans SET status = 'ACTIVE', decided_at = now() WHERE id = $1")
        .bind(loan)
        .execute(&mut *tx)
        .await
        .unwrap();
    // T-0154: paid out, so it is repaying (and owed at end of service, as before).
    sqlx::query(
        "UPDATE loans SET disbursed_on = CURRENT_DATE, disbursement_method = 'CASH', \
         disbursement_recorded_at = now() WHERE id = $1",
    )
    .bind(loan)
    .execute(&mut *tx)
    .await
    .unwrap();
    // T-0196: an approved early payment of it that HR did not record.
    let unpaid_request: Uuid = sqlx::query_scalar(
        "INSERT INTO loan_change_requests (tenant_id, loan_id, employee_id, kind, requested_by_membership_id) \
         SELECT $1, $2, $3, 'SETTLE', id FROM user_memberships WHERE tenant_id = $1 LIMIT 1 RETURNING id",
    )
    .bind(t)
    .bind(loan)
    .bind(employee_id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE loan_change_requests SET status = 'APPROVED', decided_at = now() WHERE id = $1",
    )
    .bind(unpaid_request)
    .execute(&mut *tx)
    .await
    .unwrap();
    // T-0154: two approved loans whose payment is not recorded (disburse, cancel). In years of their own:
    // together with another loan they would need his consent (T-0228).
    let mut awaiting = Vec::new();
    for year in [2029, 2030] {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO loans (tenant_id, employee_id, kind, principal, installment_count, first_month) \
             VALUES ($1, $2, 'ADVANCE', 50000, 1, DATE '2027-01-01') RETURNING id",
        )
        .bind(t)
        .bind(employee_id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO loan_installments (tenant_id, loan_id, seq, due_month, amount) \
             VALUES ($1, $2, 1, make_date($3, 1, 1), 50000)",
        )
        .bind(t)
        .bind(id)
        .bind(year)
        .execute(&mut *tx)
        .await
        .unwrap();
        sqlx::query("UPDATE loans SET status = 'ACTIVE', decided_at = now() WHERE id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await
            .unwrap();
        awaiting.push(id);
    }
    let last = chrono::NaiveDate::from_ymd_opt(2026, 12, 31).unwrap();
    let settlements = eos::Eos::new(
        db.app_user().clone(),
        std::sync::Arc::new(kernel::SystemClock),
    );
    let mut drafts = Vec::new();
    for who in [employee_id, employees[0]] {
        let draft = eos::settlements::create_in(
            &settlements,
            &mut tx,
            who,
            eos::rules::TerminationType::Resignation,
            last,
            None,
            None,
        )
        .await
        .unwrap();
        drafts.push((draft.id, draft.award_calculated));
    }
    let long_gone: Uuid = sqlx::query_scalar(
        "WITH e AS (INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
           family_name_en, nationality, gender, hire_date, legal_entity_id) \
         VALUES ($1, 'EOS09', 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2015-01-01', $2) \
         RETURNING id) \
         INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, end_date, weekly_hours, basic_salary) \
         SELECT $1, id, 'FIXED', DATE '2015-01-01', DATE '2016-12-31', 48, 500000 FROM e RETURNING employee_id",
    )
    .bind(t)
    .bind(entity)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE employees SET status = 'INACTIVE', end_date = DATE '2016-12-31' WHERE id = $1",
    )
    .bind(long_gone)
    .execute(&mut *tx)
    .await
    .unwrap();
    let to_submit = eos::settlements::create_in(
        &settlements,
        &mut tx,
        long_gone,
        eos::rules::TerminationType::ContractEnd,
        chrono::NaiveDate::from_ymd_opt(2016, 12, 31).unwrap(),
        None,
        None,
    )
    .await
    .unwrap()
    .id;
    let (draft, award) = drafts[0];
    let award_edit: Uuid = sqlx::query_scalar(
        "INSERT INTO eos_settlement_edits (tenant_id, settlement_id, part, calculated, amount, reason, edited_by_membership_id) \
         SELECT $1, $2, 'AWARD', $3::bigint, $3::bigint + 1, 'Synthetic matrix reason', m.id FROM user_memberships m \
         WHERE m.tenant_id = $1 ORDER BY m.id LIMIT 1 RETURNING id",
    )
    .bind(t)
    .bind(draft)
    .bind(award.halalas())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    // T-0290 S-G: an entry and a remark of the first one.
    let entry: Uuid = sqlx::query_scalar(
        "INSERT INTO eos_settlement_entries (tenant_id, settlement_id, kind, code, name_ar, amount, idempotency_key, \
         created_by_membership_id) \
         SELECT $1, $2, 'ADDITION', 'BONUS', 'إضافة', 100, gen_random_uuid(), m.id FROM user_memberships m \
         WHERE m.tenant_id = $1 ORDER BY m.id LIMIT 1 RETURNING id",
    )
    .bind(t)
    .bind(draft)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    // T-0290 (0181): an addition that pays a trip.
    sqlx::query(
        "WITH n AS (INSERT INTO eos_settlement_entries (tenant_id, settlement_id, kind, code, name_ar, amount, payment_way, \
           idempotency_key, created_by_membership_id) \
         SELECT $1, $2, 'ADDITION', 'ADD_READY_BUSINESS_TRIP', 'رحلة عمل', 100, 'OUTSIDE_RUN', gen_random_uuid(), m.id \
         FROM user_memberships m WHERE m.tenant_id = $1 ORDER BY m.id LIMIT 1 RETURNING id) \
         INSERT INTO eos_settlement_requests (tenant_id, settlement_id, entry_id, request_kind, request_id, first_day, last_day) \
         SELECT $1, $2, n.id, 'BUSINESS_TRIP', $3::uuid, DATE '2026-12-01', DATE '2026-12-02' FROM n",
    )
    .bind(t)
    .bind(draft)
    .bind(TAKEN_TRIP)
    .execute(&mut *tx)
    .await
    .unwrap();
    let remark: Uuid = sqlx::query_scalar(
        "INSERT INTO eos_settlement_remarks (tenant_id, settlement_id, body, idempotency_key, created_by_membership_id) \
         SELECT $1, $2, 'Synthetic', gen_random_uuid(), m.id FROM user_memberships m \
         WHERE m.tenant_id = $1 ORDER BY m.id LIMIT 1 RETURNING id",
    )
    .bind(t)
    .bind(draft)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    // T-0152 S2: two settlements, each of an employee of its own (EOS06, EOS07), confirmed the way the approval
    // decision leaves them, with a net to pay. The second is paid: its payment is the one to reverse.
    let mut confirmed = Vec::new();
    for code in ["EOS06", "EOS07"] {
        let settlement: Uuid = sqlx::query_scalar(
        "WITH e AS (INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
           family_name_en, nationality, gender, hire_date, legal_entity_id) \
         VALUES ($1, $3, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2022-01-01', $2) \
         RETURNING id) \
         INSERT INTO eos_settlements (tenant_id, employee_id, termination_type, last_working_day, service_days, \
           wage_base, award_amount, leave_encashment, loan_deduction, net_amount, calculation) \
         SELECT $1, e.id, 'CONTRACT_END', DATE '2026-12-31', 1826, 500000, 1250000, 0, 0, 1250000, \
           '{\"lines\": [], \"full_award\": 1250000, \"fraction\": [1, 1], \"leave_wage\": 0, \
             \"leave_days_x100\": 0, \"loans_in_payroll\": 0, \"rules_effective_from\": \"2005-01-01\", \
             \"service\": {\"years\": 5, \"months\": 0, \"days\": 0}}'::jsonb FROM e RETURNING id",
    )
    .bind(t)
    .bind(entity)
    .bind(code)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
        for status in ["PENDING_APPROVAL", "CONFIRMED"] {
            sqlx::query("UPDATE eos_settlements SET status = $2, confirmed_at = CASE WHEN $2 = 'CONFIRMED' THEN now() END \
             WHERE id = $1",
        )
            .bind(settlement)
            .bind(status)
            .execute(&mut *tx)
            .await
            .unwrap();
        }
        confirmed.push(settlement);
    }
    let paid: Uuid = sqlx::query_scalar(
        "INSERT INTO eos_settlement_payments (tenant_id, settlement_id, amount, paid_on, method, reference, \
         recorded_by_membership_id) \
         SELECT s.tenant_id, s.id, s.net_amount, DATE '2026-12-31', 'BANK_TRANSFER', 'TRX-0', \
           (SELECT m.id FROM user_memberships m WHERE m.tenant_id = s.tenant_id ORDER BY m.id LIMIT 1) \
         FROM eos_settlements s WHERE s.id = $1 RETURNING id",
    )
    .bind(confirmed[1])
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    // T-0152: two DRAFT exit cases (EOS04 to confirm, EOS05 to cancel); EOS03 has none.
    let mut cases = Vec::new();
    for who in [employees[3], employees[4]] {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO exit_cases (tenant_id, employee_id, initiated_by, legal_reason, notice_date, last_working_day, \
             notice_required_days, notice_given_days) \
             VALUES ($1, $2, 'NONE', 'RETIREMENT', DATE '2026-12-01', DATE '2026-12-31', 0, 30) RETURNING id",
        )
        .bind(t)
        .bind(who)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        cases.push(id);
    }
    // T-0290 S-H: EOS08 owes the company 50.00 by his confirmed settlement, and his case is under way.
    let owing: Uuid = sqlx::query_scalar(
        "WITH e AS (INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
           family_name_en, nationality, gender, hire_date, legal_entity_id) \
         VALUES ($1, 'EOS08', 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2022-01-01', $2) \
         RETURNING id) \
         INSERT INTO exit_cases (tenant_id, employee_id, initiated_by, legal_reason, notice_date, last_working_day, \
           notice_required_days, notice_given_days) \
         SELECT $1, e.id, 'NONE', 'RETIREMENT', DATE '2026-12-01', DATE '2026-12-31', 0, 30 FROM e RETURNING id",
    )
    .bind(t)
    .bind(entity)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    for sql in [
        "UPDATE exit_cases SET status = 'IN_PROGRESS', confirmed_at = now(), version = version + 1 WHERE id = $1",
        "INSERT INTO eos_settlements (tenant_id, employee_id, exit_case_id, termination_type, last_working_day, \
           service_days, wage_base, award_amount, leave_encashment, loan_deduction, net_amount, calculation) \
         SELECT c.tenant_id, c.employee_id, c.id, 'RETIREMENT', DATE '2026-12-31', 1826, 500000, 0, 0, 5000, -5000, \
           (SELECT s.calculation FROM eos_settlements s WHERE s.tenant_id = c.tenant_id LIMIT 1) \
         FROM exit_cases c WHERE c.id = $1",
        "UPDATE eos_settlements SET status = 'PENDING_APPROVAL' WHERE exit_case_id = $1",
        "UPDATE eos_settlements SET status = 'CONFIRMED', confirmed_at = now() WHERE exit_case_id = $1",
    ] {
        sqlx::query(sql)
            .bind(owing)
            .execute(&mut *tx)
            .await
            .unwrap();
    }
    let loan_type: Uuid = sqlx::query_scalar("SELECT loan_type_id FROM loans WHERE id = $1")
        .bind(loan)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    EosIds {
        loan,
        unpaid_request,
        awaiting_payout: awaiting[0],
        loan_to_cancel: awaiting[1],
        loan_months: loan_months(db, tenant, entity).await,
        loan_type,
        draft,
        award,
        award_edit,
        entry,
        remark,
        to_submit,
        to_cancel: drafts[1].0,
        to_pay: confirmed[0],
        to_reverse: (confirmed[1], paid),
        free_employee: employees[1],
        exit_free_employee: employees[2],
        exit_case: cases[0],
        exit_employee: employees[3],
        exit_to_cancel: cases[1],
        exit_to_close: owing,
    }
}

/// T-0124: `/v1/custody/*` + `/v1/discipline/*`. The catalog and every custody write: HR
/// (`custody.asset.*`, `custody.assignment.manage`); the fixture employee's custody reads need
/// `custody.assignment.read` covering him (HR: he is nobody's own and in no team); the
/// acknowledgement by someone other than the employee = the signed form (manage, HR). Discipline:
/// the table is readable by everyone, edited with `discipline.rule.manage` (owner, hr_admin);
/// recording / preview `discipline.violation.record` (HR); the company list and the fixture
/// employee's violation need read covering him (HR). Order matters: the asset is edited before it
/// is retired, the assignment acknowledged before it is returned.
fn custody_discipline_cases(fixture: &Fixture) -> Vec<Case> {
    let employee = fixture.employee_id;
    let CustodyIds {
        asset,
        free_asset,
        assignment,
        violation,
        custody_type,
        custody_request,
        disputed,
        disputed_too,
        to_transfer,
        broken,
        undecided,
        charged,
        charged_too,
        undertaking,
    } = fixture.custody;
    let free_employee = fixture.eos.free_employee;
    let case = |method, template, uri: String, body, allowed| Case {
        method,
        template,
        uri,
        body,
        allowed,
    };
    let today = (chrono::Utc::now() + chrono::Duration::hours(3)).date_naive();
    let recent = (today - chrono::Duration::days(3)).to_string();
    let asset_body = json!({"category": "PHONE", "name": "Matrix phone", "value": 100000});
    let penalties = json!([
        {"kind": "WRITTEN_WARNING"}, {"kind": "DEDUCTION", "deduction_bp": 500},
        {"kind": "SUSPENSION", "suspension_days": 1}, {"kind": "DISMISSAL_WITH_AWARD"}
    ]);
    vec![
        case(
            "GET",
            "/v1/custody/assets",
            "/v1/custody/assets?status=AVAILABLE".into(),
            None,
            HR,
        ),
        case(
            "POST",
            "/v1/custody/assets",
            "/v1/custody/assets".into(),
            Some(
                json!({"asset_code": "MATRIX-NEW", "category": "LAPTOP", "name": "Matrix laptop"}),
            ),
            HR,
        ),
        case(
            "GET",
            "/v1/custody/assets/{asset_id}",
            format!("/v1/custody/assets/{asset}"),
            None,
            HR,
        ),
        case(
            "PUT",
            "/v1/custody/assets/{asset_id}",
            format!("/v1/custody/assets/{asset}"),
            Some(asset_body),
            HR,
        ),
        case(
            "GET",
            "/v1/custody/types",
            "/v1/custody/types".into(),
            None,
            EVERYONE,
        ),
        case(
            "POST",
            "/v1/custody/types",
            "/v1/custody/types".into(),
            Some(json!({
                "category": "TOOL", "name_ar": "نوع المصفوفة", "name_en": "Matrix type", "number_kind": "SERIAL",
                "accessories": ["Case"]
            })),
            HR,
        ),
        case(
            "PUT",
            "/v1/custody/types/{type_id}",
            format!("/v1/custody/types/{custody_type}"),
            Some(json!({
                "name_ar": "نوع معدل", "name_en": "Edited type", "number_kind": "NONE", "undertaking_required": true,
                "accessories": [], "active": false
            })),
            HR,
        ),
        case(
            "GET",
            "/v1/custody/undertaking",
            "/v1/custody/undertaking".into(),
            None,
            EVERYONE,
        ),
        case(
            "PUT",
            "/v1/custody/undertaking",
            "/v1/custody/undertaking".into(),
            Some(json!({
                "text_ar": "تعهد تجريبي للمصفوفة", "text_en": "Synthetic matrix undertaking"
            })),
            HR,
        ),
        case(
            "GET",
            "/v1/custody/undertakings",
            "/v1/custody/undertakings".into(),
            None,
            HR,
        ),
        case(
            "GET",
            "/v1/custody/undertakings/{undertaking_id}",
            format!("/v1/custody/undertakings/{undertaking}"),
            None,
            EVERYONE,
        ),
        case(
            "GET",
            "/v1/custody/summary",
            "/v1/custody/summary".into(),
            None,
            HR,
        ),
        case(
            "GET",
            "/v1/custody/requests",
            "/v1/custody/requests?kind=ISSUE&status=APPROVED".into(),
            None,
            HR,
        ),
        case(
            "GET",
            "/v1/custody/requests/{request_id}",
            format!("/v1/custody/requests/{custody_request}"),
            None,
            HR,
        ),
        case(
            "POST",
            "/v1/custody/requests/{request_id}/cancel",
            format!("/v1/custody/requests/{custody_request}/cancel"),
            None,
            HR,
        ),
        // T-0154 B3: damage cases are the HR administrator's (and the owner's).
        case(
            "GET",
            "/v1/custody/damage-cases",
            "/v1/custody/damage-cases?status=OPEN&objection_open=false".into(),
            None,
            ADMINS,
        ),
        case(
            "POST",
            "/v1/custody/damage-cases",
            "/v1/custody/damage-cases".into(),
            Some(json!({
                "assignment_id": broken, "description": "Synthetic matrix damage", "estimated_cost": 5000
            })),
            ADMINS,
        ),
        case(
            "GET",
            "/v1/custody/damage-cases/{case_id}",
            format!("/v1/custody/damage-cases/{undecided}"),
            None,
            ADMINS,
        ),
        case(
            "PUT",
            "/v1/custody/damage-cases/{case_id}",
            format!("/v1/custody/damage-cases/{undecided}"),
            Some(json!({"description": "Synthetic matrix damage", "estimated_cost": 6000})),
            ADMINS,
        ),
        case(
            "POST",
            "/v1/custody/damage-cases/{case_id}/decision",
            format!("/v1/custody/damage-cases/{undecided}/decision"),
            Some(json!({
                "outcome": "CHARGE", "charge_amount": 6000, "recovery": "PAYROLL", "reason": "Synthetic"
            })),
            ADMINS,
        ),
        case(
            "POST",
            "/v1/custody/damage-cases/{case_id}/told",
            format!("/v1/custody/damage-cases/{charged}/told"),
            Some(json!({"told_on": today.to_string(), "told_via": "SIGNED_PAPER"})),
            ADMINS,
        ),
        case(
            "POST",
            "/v1/custody/damage-cases/{case_id}/waive",
            format!("/v1/custody/damage-cases/{charged}/waive"),
            Some(json!({"reason": "Synthetic"})),
            ADMINS,
        ),
        case(
            "POST",
            "/v1/custody/damage-cases/{case_id}/payment",
            format!("/v1/custody/damage-cases/{charged_too}/payment"),
            Some(json!({"amount": 1000, "paid_on": today.to_string()})),
            ADMINS,
        ),
        // The free employee holds nothing until the transfer below.
        case(
            "GET",
            "/v1/custody/employees/{employee_id}/clearance/pdf",
            format!("/v1/custody/employees/{free_employee}/clearance/pdf?language=EN"),
            None,
            HR,
        ),
        case(
            "POST",
            "/v1/custody/assignments/{assignment_id}/correct",
            format!("/v1/custody/assignments/{disputed}/correct"),
            Some(json!({"condition": "FAIR", "accessories": ["Charger"]})),
            HR,
        ),
        case(
            "POST",
            "/v1/custody/assignments/{assignment_id}/cancel",
            format!("/v1/custody/assignments/{disputed_too}/cancel"),
            None,
            HR,
        ),
        case(
            "POST",
            "/v1/custody/assignments/{assignment_id}/transfer",
            format!("/v1/custody/assignments/{to_transfer}/transfer"),
            Some(json!({
                "to_employee_id": free_employee, "transferred_on": today.to_string(), "condition": "GOOD"
            })),
            HR,
        ),
        case(
            "POST",
            "/v1/custody/assets/{asset_id}/maintenance",
            format!("/v1/custody/assets/{asset}/maintenance"),
            Some(json!({"in_maintenance": true})),
            HR,
        ),
        case(
            "POST",
            "/v1/custody/assets/{asset_id}/retire",
            format!("/v1/custody/assets/{asset}/retire"),
            None,
            HR,
        ),
        case(
            "GET",
            "/v1/custody/assignments",
            "/v1/custody/assignments".into(),
            None,
            HR,
        ),
        case(
            "POST",
            "/v1/custody/assignments",
            "/v1/custody/assignments".into(),
            Some(json!({
                "asset_id": free_asset, "employee_id": employee, "assigned_on": recent, "condition": "GOOD"
            })),
            HR,
        ),
        case(
            "GET",
            "/v1/custody/assignments/{assignment_id}",
            format!("/v1/custody/assignments/{assignment}"),
            None,
            HR,
        ),
        case(
            "POST",
            "/v1/custody/assignments/{assignment_id}/acknowledge",
            format!("/v1/custody/assignments/{assignment}/acknowledge"),
            None,
            HR,
        ),
        case(
            "GET",
            "/v1/custody/assignments/{assignment_id}/receipt/pdf",
            format!("/v1/custody/assignments/{assignment}/receipt/pdf?kind=HANDOVER"),
            None,
            HR,
        ),
        case(
            "POST",
            "/v1/custody/assignments/{assignment_id}/expected-return",
            format!("/v1/custody/assignments/{assignment}/expected-return"),
            Some(json!({"expected_return_on": (today + chrono::Duration::days(30)).to_string()})),
            HR,
        ),
        case(
            "POST",
            "/v1/custody/assignments/{assignment_id}/return",
            format!("/v1/custody/assignments/{assignment}/return"),
            Some(json!({"returned_on": today.to_string(), "condition": "GOOD"})),
            HR,
        ),
        case(
            "GET",
            "/v1/custody/employees/{employee_id}/clearance",
            format!("/v1/custody/employees/{employee}/clearance"),
            None,
            HR,
        ),
        case(
            "GET",
            "/v1/discipline/violation-types",
            "/v1/discipline/violation-types".into(),
            None,
            EVERYONE,
        ),
        case(
            "POST",
            "/v1/discipline/violation-types",
            "/v1/discipline/violation-types".into(),
            Some(json!({
                "code": "matrix_new", "category": "WORK_HOURS", "name_ar": "مخالفة", "name_en": "Matrix",
                "penalties": penalties, "active": true
            })),
            ADMINS,
        ),
        case(
            "PUT",
            "/v1/discipline/violation-types/{violation_code}",
            "/v1/discipline/violation-types/late_15_no_impact".into(),
            Some(json!({
                "category": "WORK_HOURS", "name_ar": "تأخر", "name_en": "Late", "penalties": penalties,
                "active": true
            })),
            ADMINS,
        ),
        case(
            "PUT",
            "/v1/discipline/violation-types/{violation_code}/active",
            "/v1/discipline/violation-types/late_15_no_impact/active".into(),
            Some(json!({"active": true})),
            ADMINS,
        ),
        case(
            "GET",
            "/v1/discipline/categories",
            "/v1/discipline/categories".into(),
            None,
            EVERYONE,
        ),
        case(
            "POST",
            "/v1/discipline/categories",
            "/v1/discipline/categories".into(),
            Some(json!({"code": "MATRIX_NEW", "name_ar": "فئة", "name_en": "Matrix"})),
            ADMINS,
        ),
        case(
            "PUT",
            "/v1/discipline/categories/{category_code}",
            "/v1/discipline/categories/MATRIX_NEW".into(),
            Some(json!({"name_ar": "فئة أخرى", "name_en": "Matrix again"})),
            ADMINS,
        ),
        case(
            "DELETE",
            "/v1/discipline/categories/{category_code}",
            "/v1/discipline/categories/MATRIX_NEW".into(),
            None,
            ADMINS,
        ),
        case(
            "GET",
            "/v1/discipline/severities",
            "/v1/discipline/severities".into(),
            None,
            EVERYONE,
        ),
        case(
            "POST",
            "/v1/discipline/severities",
            "/v1/discipline/severities".into(),
            Some(json!({"code": "MATRIX_NEW", "name_ar": "درجة", "name_en": "Matrix"})),
            ADMINS,
        ),
        case(
            "PUT",
            "/v1/discipline/severities/{severity_code}",
            "/v1/discipline/severities/MATRIX_NEW".into(),
            Some(json!({"name_ar": "درجة أخرى", "name_en": "Matrix again", "active": true})),
            ADMINS,
        ),
        // The rule the case above added.
        case(
            "DELETE",
            "/v1/discipline/violation-types/{violation_code}",
            "/v1/discipline/violation-types/matrix_new".into(),
            None,
            ADMINS,
        ),
        case(
            "POST",
            "/v1/discipline/violation-types/{violation_code}/reset",
            "/v1/discipline/violation-types/late_15_no_impact/reset".into(),
            Some(json!({"occurrence": 1})),
            ADMINS,
        ),
        case(
            "POST",
            "/v1/discipline/violations/preview",
            "/v1/discipline/violations/preview".into(),
            Some(
                json!({"employee_id": employee, "violation_code": "absence_day", "occurred_on": recent}),
            ),
            HR,
        ),
        case(
            "GET",
            "/v1/discipline/violations",
            "/v1/discipline/violations".into(),
            None,
            HR,
        ),
        case(
            "POST",
            "/v1/discipline/violations",
            "/v1/discipline/violations".into(),
            Some(json!({
                "employee_id": employee, "violation_code": "absence_day", "occurred_on": recent,
                "investigation_notes": "Matrix investigation"
            })),
            HR,
        ),
        case(
            "GET",
            "/v1/discipline/violations/{violation_id}",
            format!("/v1/discipline/violations/{violation}"),
            None,
            HR,
        ),
        case(
            "GET",
            "/v1/discipline/violations/{violation_id}/timeline",
            format!("/v1/discipline/violations/{violation}/timeline"),
            None,
            HR,
        ),
        // T-0299: each reader's log holds the people in his reach, so it opens for everyone; one entry needs him in reach.
        case(
            "GET",
            "/v1/discipline/log",
            "/v1/discipline/log?state=OPEN&sort=SEVERITY&order=ASC".into(),
            None,
            EVERYONE,
        ),
        case(
            "GET",
            "/v1/discipline/log/{violation_id}",
            format!("/v1/discipline/log/{violation}?state=OPEN"),
            None,
            HR,
        ),
        // T-0299: a manager's list holds what he sent; the fixture employee is in no team, so only HR reports about him.
        case(
            "GET",
            "/v1/discipline/reports",
            "/v1/discipline/reports?status=PENDING".into(),
            None,
            HR_AND_MANAGER,
        ),
        case(
            "POST",
            "/v1/discipline/reports",
            "/v1/discipline/reports".into(),
            Some(json!({
                "employee_id": employee, "violation_code": "absence_day", "occurred_on": recent,
                "description": "Matrix report"
            })),
            HR,
        ),
        case(
            "GET",
            "/v1/discipline/objections",
            "/v1/discipline/objections?overdue=true".into(),
            None,
            HR,
        ),
    ]
}

/// T-0242 S4: legal holds need `privacy.hold.manage` for the whole company (owner, hr_admin). Each allowed role runs
/// in its own tenant, so the fixture hold is lifted once per tenant; the rules are in crates/privacy tests/privacy_db.rs.
fn privacy_cases(fixture: &Fixture) -> Vec<Case> {
    let employee = fixture.employee_id;
    let hold = fixture.file.legal_hold;
    let case = |method, template, uri: String, body, allowed| Case {
        method,
        template,
        uri,
        body,
        allowed,
    };
    vec![
        case(
            "GET",
            "/v1/privacy/legal-holds",
            format!("/v1/privacy/legal-holds?employee_id={employee}"),
            None,
            ADMINS,
        ),
        case(
            "POST",
            "/v1/privacy/legal-holds",
            "/v1/privacy/legal-holds".into(),
            Some(json!({"employee_id": employee, "source": "MANUAL", "reason": "Matrix case"})),
            ADMINS,
        ),
        case(
            "GET",
            "/v1/privacy/legal-holds/{hold_id}",
            format!("/v1/privacy/legal-holds/{hold}"),
            None,
            ADMINS,
        ),
        case(
            "POST",
            "/v1/privacy/legal-holds/{hold_id}/lift",
            format!("/v1/privacy/legal-holds/{hold}/lift"),
            Some(json!({"reason": "Case closed"})),
            ADMINS,
        ),
    ]
}

/// Two AVAILABLE assets, a third one with an OPEN assignment of the fixture employee, and a
/// violation recorded for him through the discipline service by a separate owner.
async fn custody_ids(db: &TestDb, tenant: TenantContext, employee_id: Uuid) -> CustodyIds {
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let t = *tenant.tenant_id.as_uuid();
    let mut assets = Vec::new();
    for code in ["MX-1", "MX-2", "MX-3"] {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO custody_assets (tenant_id, asset_code, category, name) \
             VALUES ($1, $2, 'LAPTOP', 'Matrix laptop') RETURNING id",
        )
        .bind(t)
        .bind(code)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assets.push(id);
    }
    let assignment: Uuid = sqlx::query_scalar(
        "INSERT INTO custody_assignments (tenant_id, asset_id, employee_id, assigned_on, condition_out) \
         VALUES ($1, $2, $3, DATE '2026-02-01', 'GOOD') RETURNING id",
    )
    .bind(t)
    .bind(assets[2])
    .bind(employee_id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query("UPDATE custody_assets SET status = 'ASSIGNED' WHERE id = $1")
        .bind(assets[2])
        .execute(&mut *tx)
        .await
        .unwrap();
    // T-0154 B2: a company type, an approved request, two disputed hand-overs and one to move on.
    let custody_type: Uuid = sqlx::query_scalar(
        "INSERT INTO custody_types (tenant_id, category, name_ar, name_en) \
         VALUES ($1, 'LAPTOP', 'نوع المثبت', 'Fixture type') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let mut held = Vec::new();
    for (code, disputed) in [("MX-4", true), ("MX-5", true), ("MX-6", false)] {
        let id: Uuid = sqlx::query_scalar(
            "WITH a AS (INSERT INTO custody_assets (tenant_id, asset_code, category, name) \
                        VALUES ($1, $2, 'PHONE', 'Matrix phone') RETURNING id) \
             INSERT INTO custody_assignments (tenant_id, asset_id, employee_id, assigned_on, condition_out) \
             SELECT $1, a.id, $3, DATE '2026-02-01', 'GOOD' FROM a RETURNING id",
        )
        .bind(t)
        .bind(code)
        .bind(employee_id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        sqlx::query(
            "UPDATE custody_assignments SET disputed_at = now(), dispute_reason = 'OTHER' WHERE id = $1 AND $2",
        )
        .bind(id)
        .bind(disputed)
        .execute(&mut *tx)
        .await
        .unwrap();
        held.push(id);
    }
    sqlx::query(
        "UPDATE custody_assets SET status = 'ASSIGNED' WHERE asset_code IN ('MX-4', 'MX-5', 'MX-6')",
    )
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    static ACCESS: access::RoleAccess = access::RoleAccess;
    let owner = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::Owner).await;
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let custody_request: Uuid = sqlx::query_scalar(
        "INSERT INTO custody_requests (tenant_id, employee_id, kind, type_id, wanted_on, status, \
         requested_by_membership_id, decided_at) \
         VALUES ($1, $2, 'ISSUE', $3, DATE '2027-01-01', 'APPROVED', $4, now()) RETURNING id",
    )
    .bind(t)
    .bind(employee_id)
    .bind(custody_type)
    .bind(owner.membership_id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let undertaking: Uuid = sqlx::query_scalar(
        "INSERT INTO custody_undertakings (tenant_id, version, text_ar, text_en) \
         VALUES ($1, 1, 'تعهد تجريبي للمصفوفة', 'Synthetic matrix undertaking') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let mut broken = Vec::new();
    for code in ["MX-7", "MX-8", "MX-9", "MX-10"] {
        let id: Uuid = sqlx::query_scalar(
            "WITH a AS (INSERT INTO custody_assets (tenant_id, asset_code, category, name) \
                        VALUES ($1, $2, 'PHONE', 'Matrix phone') RETURNING id) \
             INSERT INTO custody_assignments (tenant_id, asset_id, employee_id, assigned_on, condition_out) \
             SELECT $1, a.id, $3, DATE '2026-02-01', 'GOOD' FROM a RETURNING id",
        )
        .bind(t)
        .bind(code)
        .bind(employee_id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        sqlx::query(
            "UPDATE custody_assignments SET status = 'RETURNED', returned_on = DATE '2026-03-01', \
             condition_in = 'DAMAGED' WHERE id = $1",
        )
        .bind(id)
        .execute(&mut *tx)
        .await
        .unwrap();
        broken.push(id);
    }
    let mut cases = Vec::new();
    for (assignment, charge) in [(broken[1], false), (broken[2], true), (broken[3], true)] {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO custody_damage_cases (tenant_id, assignment_id, employee_id, cause, description, estimated_cost, \
             opened_by_membership_id) VALUES ($1, $2, $3, 'DAMAGED', 'Matrix damage', 1000, $4) RETURNING id",
        )
        .bind(t)
        .bind(assignment)
        .bind(employee_id)
        .bind(owner.membership_id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        if charge {
            sqlx::query(
                "UPDATE custody_damage_cases SET status = 'CHARGED', decided_at = now() - interval '1 day', \
                 decided_by_membership_id = $2, decision_reason = 'Synthetic', charge_amount = 1000, due_amount = 1000, \
                 recovery = 'DIRECT' WHERE id = $1",
            )
            .bind(id)
            .bind(owner.membership_id)
            .execute(&mut *tx)
            .await
            .unwrap();
        }
        cases.push(id);
    }
    tx.commit().await.unwrap();
    let as_owner = access::Caller {
        principal: owner,
        access: &ACCESS,
    };
    let module = discipline::Discipline::new(
        db.app_user().clone(),
        std::sync::Arc::new(kernel::SystemClock),
    );
    let today = module.today();
    let violation = discipline::violations::record(
        &module,
        &as_owner,
        &audit::RequestMeta::default(),
        &discipline::violations::ViolationInput {
            employee_id,
            violation_code: "late_15_no_impact".into(),
            occurred_on: kernel::CivilDate::from_naive(today - chrono::Duration::days(2)),
            discovered_on: None,
            investigation_notes: Some("Matrix investigation".into()),
            occurred_time: None,
            severity: None,
            share_with_employee: None,
            attachment_file_ids: None,
        },
    )
    .await
    .unwrap();
    CustodyIds {
        asset: assets[0],
        free_asset: assets[1],
        assignment,
        violation: violation.id,
        custody_type,
        custody_request,
        disputed: held[0],
        disputed_too: held[1],
        to_transfer: held[2],
        broken: broken[0],
        undecided: cases[0],
        charged: cases[1],
        charged_too: cases[2],
        undertaking,
    }
}

/// T-0117: `/v1/people/*`. Reads and writes: owner, hr_admin, hr_officer. Order matters inside one
/// tenant: updates before deactivate / deletes.
fn people_cases(fixture: &Fixture) -> Vec<Case> {
    let entity = fixture.legal_entity_id;
    let employee = fixture.employee_id;
    let unit = fixture.org_unit_id;
    let position = fixture.position_id;
    let document = fixture.document_id;
    let contract = fixture.contract_id;
    let employee_body = |code: &str| {
        json!({
            "employee_code": code,
            "first_name_ar": "موظف",
            "family_name_ar": "تجريبي",
            "first_name_en": "Synthetic",
            "family_name_en": "Employee",
            "nationality": "SAU",
            "gender": "MALE",
            "hire_date": "2026-01-01",
            "legal_entity_id": entity
        })
    };
    let contract_body = json!({
        "contract_type": "INDEFINITE",
        "start_date": "2026-01-01",
        "weekly_hours": 48,
        "basic_salary": 500000,
        "housing_allowance": 125000,
        "other_allowances": 0
    });
    let document_body = json!({
        "document_type": "PASSPORT",
        "number": "X0000001",
        "expiry_date": {"gregorian": "2030-01-01", "hijri": null, "calendar_source": "GREGORIAN"}
    });
    let unit_body = json!({"name_ar": "وحدة", "name_en": "Unit"});
    let position_body = json!({"title_ar": "وظيفة", "title_en": "Position"});
    let case = |method, template, uri: String, body| Case {
        method,
        template,
        uri,
        body,
        allowed: HR,
    };
    let mut cases =
        vec![
        case(
            "GET",
            "/v1/people/employees",
            "/v1/people/employees?q=synth&status=ACTIVE".into(),
            None,
        ),
        // T-0239: the count cards and the saved views of the list (each role saves its own view).
        case(
            "GET",
            "/v1/people/employees/counts",
            "/v1/people/employees/counts?employment_state=ACTIVE".into(),
            None,
        ),
        // T-0264 S4: the invitation tracker. Reading follows the employee list. The bulk actions need the read
        // right and `people.employee.write` (drafts) or `platform.role.assign` (employees): an id that is no
        // row answers 200 NOT_FOUND, so every HR role passes here; what each role may do with a real row is in
        // tests/invitations_api.rs (fake Keycloak).
        case(
            "GET",
            "/v1/people/invitations",
            "/v1/people/invitations?state=WAITING".into(),
            None,
        ),
        case(
            "GET",
            "/v1/people/invitations/counts",
            "/v1/people/invitations/counts".into(),
            None,
        ),
        case(
            "POST",
            "/v1/people/invitations/send",
            "/v1/people/invitations/send".into(),
            Some(json!({"ids": [Uuid::now_v7()], "role_codes": ["employee"]})),
        ),
        case(
            "POST",
            "/v1/people/invitations/resend",
            "/v1/people/invitations/resend".into(),
            Some(json!({"ids": [Uuid::now_v7()]})),
        ),
        case(
            "POST",
            "/v1/people/invitations/cancel",
            "/v1/people/invitations/cancel".into(),
            Some(json!({"ids": [Uuid::now_v7()]})),
        ),
        case(
            "GET",
            "/v1/people/employee-views",
            "/v1/people/employee-views".into(),
            None,
        ),
        case(
            "POST",
            "/v1/people/employee-views",
            "/v1/people/employee-views".into(),
            Some(
                json!({"name": "Probation", "columns": ["NAME_AR", "PROBATION_END"],
                "filters": {"employment_state": "PROBATION"}, "sort": {"column": "PROBATION_END"}}),
            ),
        ),
        // T-0210: half-entered people, and the printed summary with a private part.
        case(
            "GET",
            "/v1/people/employee-drafts",
            "/v1/people/employee-drafts".into(),
            None,
        ),
        case(
            "POST",
            "/v1/people/employee-drafts",
            "/v1/people/employee-drafts".into(),
            Some(json!({"first_name_en": "Synthetic"})),
        ),
        case(
            "POST",
            "/v1/people/employees/{employee_id}/summary/pdf",
            format!("/v1/people/employees/{employee}/summary/pdf"),
            Some(json!({"parts": ["JOB", "EMERGENCY"]})),
        ),
        case(
            "GET",
            "/v1/people/employees/xlsx",
            "/v1/people/employees/xlsx?nationality=SAU&columns=NAME_AR,CONTRACT_END".into(),
            None,
        ),
        case(
            "GET",
            "/v1/people/employees/file-update/export",
            "/v1/people/employees/file-update/export?columns=WORK_EMAIL,MOBILE&lacking_only=true"
                .into(),
            None,
        ),
        case(
            "POST",
            "/v1/people/employees",
            "/v1/people/employees".into(),
            Some(employee_body("NEW-1")),
        ),
        case(
            "GET",
            "/v1/people/employees/{employee_id}",
            format!("/v1/people/employees/{employee}"),
            None,
        ),
        case(
            "PUT",
            "/v1/people/employees/{employee_id}",
            format!("/v1/people/employees/{employee}"),
            Some(employee_body("SEED-1")),
        ),
        // T-0210: the page opens with the right to the file; its parts follow their own rights
        // (crates/today tests/person_db.rs).
        case(
            "GET",
            "/v1/people/employees/{employee_id}/overview",
            format!("/v1/people/employees/{employee}/overview"),
            None,
        ),
        case(
            "GET",
            "/v1/people/employees/{employee_id}/events",
            format!("/v1/people/employees/{employee}/events"),
            None,
        ),
        // T-0280 S7: nobody is told, as he has no user; the line of the pay change is his.
        case(
            "POST",
            "/v1/people/employees/{employee_id}/events/{event_id}/notify",
            format!("/v1/people/employees/{employee}/events/{}/notify", fixture.pay_change),
            Some(json!({"employee_ids": [employee]})),
        ),
        case(
            "GET",
            "/v1/people/employees/{employee_id}/documents",
            format!("/v1/people/employees/{employee}/documents"),
            None,
        ),
        case(
            "POST",
            "/v1/people/employees/{employee_id}/documents",
            format!("/v1/people/employees/{employee}/documents"),
            Some(document_body.clone()),
        ),
        case(
            "PUT",
            "/v1/people/employees/{employee_id}/documents/{document_id}",
            format!("/v1/people/employees/{employee}/documents/{document}"),
            Some(document_body),
        ),
        // T-0116 q818-1: the whole document number has the reveal right (before the DELETE ends it).
        Case {
            allowed: ADMINS,
            ..case(
                "POST",
                "/v1/people/employees/{employee_id}/documents/{document_id}/reveal",
                format!("/v1/people/employees/{employee}/documents/{document}/reveal"),
                None,
            )
        },
        case(
            "DELETE",
            "/v1/people/employees/{employee_id}/documents/{document_id}",
            format!("/v1/people/employees/{employee}/documents/{document}"),
            None,
        ),
        case(
            "GET",
            "/v1/people/documents/expiring",
            "/v1/people/documents/expiring?within_days=60".into(),
            None,
        ),
        case(
            "GET",
            "/v1/people/employees/{employee_id}/contracts",
            format!("/v1/people/employees/{employee}/contracts"),
            None,
        ),
        // T-0211 S1: the fixture contract has a probation of 90 days (always open to CONFIRM), before
        // the contract cases below add a newer contract (the list reads the latest one).
        case(
            "GET",
            "/v1/people/employees/{employee_id}/contracts/{contract_id}/end-terms",
            format!("/v1/people/employees/{employee}/contracts/{contract}/end-terms"),
            None,
        ),
        case(
            "PUT",
            "/v1/people/employees/{employee_id}/contracts/{contract_id}/end-terms",
            format!("/v1/people/employees/{employee}/contracts/{contract}/end-terms"),
            Some(json!({"probation_periods": [90], "renewal_clause_months": null})),
        ),
        case(
            "GET",
            "/v1/people/contract-reviews",
            "/v1/people/contract-reviews?within_days=365".into(),
            None,
        ),
        case(
            "POST",
            "/v1/people/contract-reviews/opinion",
            "/v1/people/contract-reviews/opinion".into(),
            Some(json!({
                "employee_id": employee,
                "contract_id": contract,
                "subject": "PROBATION_END",
                "opinion": "CONFIRM",
                "note": "Synthetic note"
            })),
        ),
        case(
            "POST",
            "/v1/people/contract-reviews/decision",
            "/v1/people/contract-reviews/decision".into(),
            Some(json!({
                "employee_id": employee,
                "contract_id": contract,
                "subject": "PROBATION_END",
                "decision": "CONFIRM",
                "reason": "Synthetic reason"
            })),
        ),
        case(
            "POST",
            "/v1/people/employees/{employee_id}/contracts",
            format!("/v1/people/employees/{employee}/contracts"),
            Some(contract_body.clone()),
        ),
        case(
            "PUT",
            "/v1/people/employees/{employee_id}/contracts/{contract_id}",
            format!("/v1/people/employees/{employee}/contracts/{contract}"),
            Some(contract_body),
        ),
        // T-0244 S8: where the salary goes, with the rights of the IBAN.
        case(
            "GET",
            "/v1/people/employees/{employee_id}/payroll-details",
            format!("/v1/people/employees/{employee}/payroll-details"),
            None,
        ),
        case(
            "PUT",
            "/v1/people/employees/{employee_id}/payroll-details",
            format!("/v1/people/employees/{employee}/payroll-details"),
            Some(json!({
                "salary_destination": "BANK_ACCOUNT_KSA", "gosi_prior_periods": true,
                "gosi_change_reason": "As GOSI shows it"
            })),
        ),
        // T-0116 s788-1: a whole account number has its own right, held by HR admin by default.
        Case {
            allowed: ADMINS,
            ..case(
                "POST",
                "/v1/people/employees/{employee_id}/payroll-details/reveal",
                format!("/v1/people/employees/{employee}/payroll-details/reveal"),
                Some(json!({"field": "IBAN"})),
            )
        },
        // T-0116 q818-1: a whole identity number, with the same right.
        Case {
            allowed: ADMINS,
            ..case(
                "POST",
                "/v1/people/employees/{employee_id}/identity-numbers/reveal",
                format!("/v1/people/employees/{employee}/identity-numbers/reveal"),
                Some(json!({"field": "NATIONAL_ID"})),
            )
        },
    ];
    cases.extend(employee_file_cases(fixture));
    cases.extend([
        // T-0263 S2: the people chart within the reader's reach, before the fixture employee is
        // deactivated (an inactive person is 404; out of reach too: crates/people tests/chart_db.rs).
        case("GET", "/v1/people/chart", "/v1/people/chart".into(), None),
        case(
            "GET",
            "/v1/people/chart/{employee_id}",
            format!("/v1/people/chart/{employee}"),
            None,
        ),
        case(
            "GET",
            "/v1/people/chart/{employee_id}/reports",
            format!("/v1/people/chart/{employee}/reports"),
            None,
        ),
        case(
            "POST",
            "/v1/people/employees/{employee_id}/deactivate",
            format!("/v1/people/employees/{employee}/deactivate"),
            Some(json!({"end_date": "2026-12-31"})),
        ),
        case(
            "GET",
            "/v1/people/org-units",
            "/v1/people/org-units".into(),
            None,
        ),
        case(
            "POST",
            "/v1/people/org-units",
            "/v1/people/org-units".into(),
            Some(unit_body.clone()),
        ),
        case(
            "GET",
            "/v1/people/org-units/{org_unit_id}",
            format!("/v1/people/org-units/{unit}"),
            None,
        ),
        case(
            "PUT",
            "/v1/people/org-units/{org_unit_id}",
            format!("/v1/people/org-units/{unit}"),
            Some(unit_body),
        ),
        case(
            "GET",
            "/v1/people/org-units/without-head",
            "/v1/people/org-units/without-head".into(),
            None,
        ),
        // T-0263: the structure overview; a narrow reader is answered within his reach, and
        // assigning needs the company-wide write right.
        case(
            "GET",
            "/v1/people/structure",
            "/v1/people/structure".into(),
            None,
        ),
        case(
            "GET",
            "/v1/people/structure/gaps",
            "/v1/people/structure/gaps?gap=WITHOUT_MANAGER".into(),
            None,
        ),
        case(
            "POST",
            "/v1/people/structure/assign",
            "/v1/people/structure/assign".into(),
            Some(json!({
                "field": "ORG_UNIT",
                "value": unit,
                "effective_date": "2026-02-01",
                "reason": "Synthetic assignment",
                "employee_ids": [employee]
            })),
        ),
        case(
            "PUT",
            "/v1/people/org-units/{org_unit_id}/head",
            format!("/v1/people/org-units/{unit}/head"),
            Some(json!({"employee_id": null})),
        ),
        case(
            "DELETE",
            "/v1/people/org-units/{org_unit_id}",
            format!("/v1/people/org-units/{unit}"),
            None,
        ),
        case(
            "GET",
            "/v1/people/positions",
            "/v1/people/positions".into(),
            None,
        ),
        case(
            "POST",
            "/v1/people/positions",
            "/v1/people/positions".into(),
            Some(position_body.clone()),
        ),
        case(
            "GET",
            "/v1/people/positions/{position_id}",
            format!("/v1/people/positions/{position}"),
            None,
        ),
        case(
            "PUT",
            "/v1/people/positions/{position_id}",
            format!("/v1/people/positions/{position}"),
            Some(position_body),
        ),
        case(
            "DELETE",
            "/v1/people/positions/{position_id}",
            format!("/v1/people/positions/{position}"),
            None,
        ),
        // T-0118: the employee ↔ user link.
        case(
            "PUT",
            "/v1/people/employees/{employee_id}/user-link",
            format!("/v1/people/employees/{employee}/user-link"),
            Some(json!({"membership_id": fixture.target.membership_id})),
        ),
    ]);
    cases
}

/// T-0200: the employee file. Home, emergency and family data need `people.personal.*`, the rest
/// `people.employee.*`; the same default roles hold both.
fn employee_file_cases(fixture: &Fixture) -> Vec<Case> {
    let employee = fixture.employee_id;
    let FileIds {
        work_location,
        emergency_contact,
        dependant,
        qualification,
        change,
        group,
        custom_field,
        business_unit,
        grade,
        area,
        ..
    } = fixture.file;
    let case = |method, template: &'static str, row: Uuid, body| Case {
        method,
        template,
        uri: template
            .replace("{employee_id}", &employee.to_string())
            .replace("{contact_id}", &row.to_string())
            .replace("{dependant_id}", &row.to_string())
            .replace("{qualification_id}", &row.to_string())
            .replace("{work_location_id}", &row.to_string())
            .replace("{change_id}", &row.to_string())
            .replace("{field_id}", &row.to_string())
            .replace("{business_unit_id}", &row.to_string())
            .replace("{grade_id}", &row.to_string())
            .replace("{area_id}", &row.to_string()),
        body,
        allowed: HR,
    };
    let none = Uuid::nil();
    let contact = json!({"name": "Synthetic Sibling", "relationship": "SIBLING", "phone": "+966500000002", "call_order": 1});
    let child = json!({"name": "Synthetic Child", "relationship": "SON", "purposes": ["MEDICAL_INSURANCE"]});
    let degree = json!({"level": "BACHELOR", "subject": "Accounting"});
    let location = json!({"name_ar": "موقع", "name_en": "Location", "status": "ACTIVE"});
    let unit_body = json!({"code": null, "name_ar": "وحدة عمل", "name_en": "Business unit", "manager_employee_id": null, "active": true});
    let grade_body = json!({"code": null, "name_ar": "درجة", "name_en": "Grade", "sort_order": 1, "active": true});
    let area_body = json!({"code": null, "name_ar": "منطقة", "name_en": "Area", "country": "SAU", "manager_employee_id": null, "active": true});
    vec![
        case(
            "GET",
            "/v1/people/employees/{employee_id}/contact",
            none,
            None,
        ),
        case(
            "PUT",
            "/v1/people/employees/{employee_id}/contact",
            none,
            Some(json!({"work_email": "synthetic@example.test"})),
        ),
        case("GET", "/v1/people/employees/{employee_id}/home", none, None),
        case(
            "PUT",
            "/v1/people/employees/{employee_id}/home",
            none,
            Some(json!({"national_address": {"city": "Riyadh"}})),
        ),
        case(
            "GET",
            "/v1/people/employees/{employee_id}/emergency-contacts",
            none,
            None,
        ),
        case(
            "POST",
            "/v1/people/employees/{employee_id}/emergency-contacts",
            none,
            Some(contact.clone()),
        ),
        case(
            "PUT",
            "/v1/people/employees/{employee_id}/emergency-contacts/{contact_id}",
            emergency_contact,
            Some(contact),
        ),
        case(
            "DELETE",
            "/v1/people/employees/{employee_id}/emergency-contacts/{contact_id}",
            emergency_contact,
            None,
        ),
        case(
            "GET",
            "/v1/people/employees/{employee_id}/dependants",
            none,
            None,
        ),
        case(
            "POST",
            "/v1/people/employees/{employee_id}/dependants",
            none,
            Some(child.clone()),
        ),
        case(
            "PUT",
            "/v1/people/employees/{employee_id}/dependants/{dependant_id}",
            dependant,
            Some(child),
        ),
        case(
            "DELETE",
            "/v1/people/employees/{employee_id}/dependants/{dependant_id}",
            dependant,
            None,
        ),
        case(
            "GET",
            "/v1/people/employees/{employee_id}/qualifications",
            none,
            None,
        ),
        case(
            "POST",
            "/v1/people/employees/{employee_id}/qualifications",
            none,
            Some(degree.clone()),
        ),
        case(
            "PUT",
            "/v1/people/employees/{employee_id}/qualifications/{qualification_id}",
            qualification,
            Some(degree),
        ),
        case(
            "DELETE",
            "/v1/people/employees/{employee_id}/qualifications/{qualification_id}",
            qualification,
            None,
        ),
        case("GET", "/v1/people/work-locations", none, None),
        case(
            "POST",
            "/v1/people/work-locations",
            none,
            Some(location.clone()),
        ),
        case(
            "PUT",
            "/v1/people/work-locations/{work_location_id}",
            work_location,
            Some(location),
        ),
        // T-0236: the PUT above sends the fixture's own values, so the version is still 1.
        case(
            "PUT",
            "/v1/people/work-locations/{work_location_id}/head",
            work_location,
            Some(json!({"employee_id": null, "expected_version": 1})),
        ),
        // T-0242: the fence moves the version to 2; clearing it names 2.
        case(
            "PUT",
            "/v1/people/work-locations/{work_location_id}/fence",
            work_location,
            Some(json!({"latitude": "24.7136", "longitude": "46.6753", "radius_m": 150, "expected_version": 1})),
        ),
        Case {
            uri: format!("/v1/people/work-locations/{work_location}/fence?expected_version=2"),
            ..case(
                "DELETE",
                "/v1/people/work-locations/{work_location_id}/fence",
                work_location,
                None,
            )
        },
        // T-0249 S1: the company's business units and grades; the fixture rows are unused, so DELETE removes them.
        case("GET", "/v1/people/business-units", none, None),
        case(
            "POST",
            "/v1/people/business-units",
            none,
            Some(unit_body.clone()),
        ),
        case(
            "PUT",
            "/v1/people/business-units/{business_unit_id}",
            business_unit,
            Some(unit_body),
        ),
        case(
            "DELETE",
            "/v1/people/business-units/{business_unit_id}",
            business_unit,
            None,
        ),
        case("GET", "/v1/people/grades", none, None),
        case("POST", "/v1/people/grades", none, Some(grade_body.clone())),
        case(
            "PUT",
            "/v1/people/grades/{grade_id}",
            grade,
            Some(grade_body),
        ),
        case("DELETE", "/v1/people/grades/{grade_id}", grade, None),
        // T-0249 S2: the company's areas; the fixture row is unused, so DELETE removes it.
        case("GET", "/v1/people/areas", none, None),
        case("POST", "/v1/people/areas", none, Some(area_body.clone())),
        case("PUT", "/v1/people/areas/{area_id}", area, Some(area_body)),
        case("DELETE", "/v1/people/areas/{area_id}", area, None),
        // T-0238: the company's own fields. The PUT sends the fixture's values (version stays 1), the value makes the
        // DELETE archive the field; restoring an active field changes nothing.
        case("GET", "/v1/people/custom-fields", none, None),
        case(
            "POST",
            "/v1/people/custom-fields",
            none,
            Some(
                json!({"field_type": "YES_NO", "category": "JOB", "label_ar": "عن بعد", "label_en": "Remote"}),
            ),
        ),
        case(
            "PUT",
            "/v1/people/custom-fields/{field_id}",
            custom_field,
            Some(
                json!({"field_type": "TEXT", "category": "JOB", "label_ar": "حقل", "label_en": "Field",
                "required": false, "position": 1, "expected_version": 1}),
            ),
        ),
        case(
            "GET",
            "/v1/people/employees/{employee_id}/custom-fields",
            none,
            None,
        ),
        case(
            "PUT",
            "/v1/people/employees/{employee_id}/custom-fields",
            none,
            Some(json!({"values": [{"field_id": custom_field, "value": {"text": "A-1"}}]})),
        ),
        Case {
            uri: format!("/v1/people/custom-fields/{custom_field}/restore?expected_version=1"),
            ..case(
                "POST",
                "/v1/people/custom-fields/{field_id}/restore",
                custom_field,
                None,
            )
        },
        Case {
            uri: format!("/v1/people/custom-fields/{custom_field}?expected_version=1"),
            ..case(
                "DELETE",
                "/v1/people/custom-fields/{field_id}",
                custom_field,
                None,
            )
        },
        case(
            "GET",
            "/v1/people/employees/{employee_id}/employment-changes",
            none,
            None,
        ),
        case(
            "POST",
            "/v1/people/employees/{employee_id}/employment-changes",
            none,
            Some(json!({
                "effective_date": "2026-02-01",
                "reason": "Synthetic move",
                "changes": [{"field": "WORK_LOCATION", "value": work_location}]
            })),
        ),
        case(
            "POST",
            "/v1/people/employees/{employee_id}/employment-changes/{change_id}/cancel",
            change,
            None,
        ),
        case("GET", "/v1/people/employment-changes", none, None),
        // T-0172: employee groups. The PUT sends the fixture group's own values (version stays 1);
        // the DELETE comes last.
        case("GET", "/v1/people/groups", none, None),
        case(
            "POST",
            "/v1/people/groups",
            none,
            Some(json!({"name_ar": "مجموعة جديدة", "name_en": "New group", "kind": "DYNAMIC"})),
        ),
        case(
            "POST",
            "/v1/people/groups/preview",
            none,
            Some(
                json!({"kind": "STATIC", "people": [{"employee_id": employee, "mode": "INCLUDE"}]}),
            ),
        ),
        case("GET", "/v1/people/groups/{group_id}", none, None),
        case("GET", "/v1/people/groups/{group_id}/members", none, None),
        case("GET", "/v1/people/groups/{group_id}/uses", none, None),
        Case {
            method: "PUT",
            template: "/v1/people/groups/{group_id}",
            uri: format!("/v1/people/groups/{group}?expected_version=1"),
            body: Some(json!({"name_ar": "مجموعة", "name_en": "Matrix group", "kind": "STATIC"})),
            allowed: HR,
        },
        Case {
            method: "DELETE",
            template: "/v1/people/groups/{group_id}",
            uri: format!("/v1/people/groups/{group}?expected_version=1"),
            body: None,
            allowed: HR,
        },
    ]
    .into_iter()
    .map(|mut case| {
        case.uri = case.uri.replace("{group_id}", &group.to_string());
        case
    })
    .collect()
}

/// T-0118: `/v1/leave/*`. Reads of the company's leave data: everyone; an employee's balances and
/// requests: HR scope (the fixture employee is nobody's own and in no team); configuration and
/// adjustments: `leave.type.manage` (owner, hr_admin); a request for the employee: HR (on behalf).
fn leave_cases(fixture: &Fixture) -> Vec<Case> {
    let employee = fixture.employee_id;
    let (holiday, request) = (fixture.leave.holiday, fixture.leave.request);
    let entitlement = fixture.leave.entitlement;
    let approved = fixture.leave.approved;
    let case = |method, template, uri: String, body, allowed| Case {
        method,
        template,
        uri,
        body,
        allowed,
    };
    let version = json!({
        "effective_from": "2027-01-01", "name_ar": "إجازة سنوية", "name_en": "Annual leave", "enabled": true,
        "balance_rule": "ACCRUAL", "day_count": "WORKING", "annual_days": 21, "annual_days_after": 30,
        "threshold_years": 5, "pay_tiers": null, "pay_bp": 10000, "min_days": null, "max_days": null,
        "once_per_employment": false, "min_service_days": 0, "gender": null
    });
    vec![
        case(
            "GET",
            "/v1/leave/types",
            "/v1/leave/types".into(),
            None,
            EVERYONE,
        ),
        case(
            "POST",
            "/v1/leave/types",
            "/v1/leave/types".into(),
            Some(json!({
                "code": "co_matrix_day", "name_ar": "يوم المنشأة", "name_en": "Company day off",
                "effective_from": "2027-01-01", "day_count": "CALENDAR", "pay_bp": 10000, "max_days": 1,
                "once_per_employment": false, "min_service_days": 0, "event_rule": "NONE", "private": false,
                "self_service": true
            })),
            ADMINS,
        ),
        case(
            "POST",
            "/v1/leave/types/{leave_type_code}/versions",
            "/v1/leave/types/annual/versions".into(),
            Some(version),
            ADMINS,
        ),
        case(
            "GET",
            "/v1/leave/holidays",
            "/v1/leave/holidays?year=2026".into(),
            None,
            EVERYONE,
        ),
        case(
            "POST",
            "/v1/leave/holidays",
            "/v1/leave/holidays".into(),
            Some(
                json!({"holiday_date": "2026-12-31", "code": "COMPANY_DAY", "name_ar": "يوم الشركة", "name_en": "Company day"}),
            ),
            ADMINS,
        ),
        case(
            "PUT",
            "/v1/leave/holidays/{holiday_id}",
            format!("/v1/leave/holidays/{holiday}"),
            Some(
                json!({"holiday_date": "2026-12-30", "end_date": "2026-12-31", "code": "MATRIX_DAY", "name_ar": "يوم", "name_en": "Matrix day"}),
            ),
            ADMINS,
        ),
        case(
            "DELETE",
            "/v1/leave/holidays/{holiday_id}",
            format!("/v1/leave/holidays/{holiday}"),
            None,
            ADMINS,
        ),
        case(
            "GET",
            "/v1/leave/employees/{employee_id}/balances",
            format!("/v1/leave/employees/{employee}/balances?as_of=2026-12-01"),
            None,
            HR,
        ),
        case(
            "POST",
            "/v1/leave/employees/{employee_id}/balance-adjustments",
            format!("/v1/leave/employees/{employee}/balance-adjustments"),
            Some(json!({"leave_type_code": "annual", "days_x100": 250})),
            ADMINS,
        ),
        case(
            "GET",
            "/v1/leave/entitlements",
            "/v1/leave/entitlements".into(),
            None,
            ADMINS,
        ),
        case(
            "POST",
            "/v1/leave/entitlements",
            "/v1/leave/entitlements".into(),
            Some(json!({"name_ar": "ثلاثون", "name_en": "Thirty", "days_per_year": 30})),
            ADMINS,
        ),
        case(
            "PUT",
            "/v1/leave/entitlements/{entitlement_id}",
            format!("/v1/leave/entitlements/{entitlement}"),
            Some(
                json!({"name_ar": "استحقاق", "name_en": "Matrix entitlement", "days_per_year": 26, "is_default": true}),
            ),
            ADMINS,
        ),
        case(
            "GET",
            "/v1/leave/employees/{employee_id}/entitlements",
            format!("/v1/leave/employees/{employee}/entitlements"),
            None,
            HR,
        ),
        case(
            "POST",
            "/v1/leave/employees/{employee_id}/entitlements",
            format!("/v1/leave/employees/{employee}/entitlements"),
            Some(json!({"entitlement_id": entitlement, "effective_from": "2027-01-01"})),
            ADMINS,
        ),
        case(
            "GET",
            "/v1/leave/employees/{employee_id}/balance-year",
            format!("/v1/leave/employees/{employee}/balance-year"),
            None,
            HR,
        ),
        case(
            "PUT",
            "/v1/leave/employees/{employee_id}/balance-year",
            format!("/v1/leave/employees/{employee}/balance-year"),
            Some(json!({"own": {"kind": "CALENDAR"}})),
            ADMINS,
        ),
        case(
            "POST",
            "/v1/leave/employees/{employee_id}/year-end-corrections",
            format!("/v1/leave/employees/{employee}/year-end-corrections"),
            Some(
                json!({"leave_type_code": "annual", "year_end": "2026-01-01", "lapsed_x100": 0, "reason": "Matrix"}),
            ),
            ADMINS,
        ),
        case(
            "POST",
            "/v1/leave/entitlement-recalculations/preview",
            "/v1/leave/entitlement-recalculations/preview".into(),
            Some(json!({"employee_id": employee})),
            ADMINS,
        ),
        case(
            "POST",
            "/v1/leave/entitlement-recalculations",
            "/v1/leave/entitlement-recalculations".into(),
            Some(json!({"employee_id": employee})),
            ADMINS,
        ),
        case("GET", "/v1/leave/me", "/v1/leave/me".into(), None, EVERYONE),
        case(
            "GET",
            "/v1/leave/day-count",
            "/v1/leave/day-count?leave_type_code=annual&start_date=2027-01-03&end_date=2027-01-09"
                .into(),
            None,
            EVERYONE,
        ),
        // T-0254 S5: the team calendar, `leave.request.read` at any scope.
        case(
            "GET",
            "/v1/leave/calendar",
            "/v1/leave/calendar?from=2026-12-01&to=2026-12-31".into(),
            None,
            EVERYONE,
        ),
        case(
            "GET",
            "/v1/leave/requests",
            "/v1/leave/requests".into(),
            None,
            EVERYONE,
        ),
        case(
            "POST",
            "/v1/leave/requests",
            "/v1/leave/requests".into(),
            Some(
                json!({"employee_id": employee, "leave_type_code": "exam", "start_date": "2027-01-04", "end_date": "2027-01-04"}),
            ),
            HR,
        ),
        case(
            "GET",
            "/v1/leave/requests/{leave_request_id}",
            format!("/v1/leave/requests/{request}"),
            None,
            HR,
        ),
        // T-0221: what cancelling would do; the cancelling itself comes last.
        case(
            "GET",
            "/v1/leave/requests/{leave_request_id}/cancellation",
            format!("/v1/leave/requests/{approved}/cancellation"),
            None,
            ADMINS,
        ),
        // T-0153: the changes of an approved leave. The lists give everyone what his `leave.request.read` covers; the
        // leave of somebody else is changed with `leave.request.submit_on_behalf`.
        case(
            "GET",
            "/v1/leave/changes",
            "/v1/leave/changes".into(),
            None,
            EVERYONE,
        ),
        case(
            "GET",
            "/v1/leave/not-back",
            "/v1/leave/not-back".into(),
            None,
            EVERYONE,
        ),
        case(
            "GET",
            "/v1/leave/requests/{leave_request_id}/changes",
            format!("/v1/leave/requests/{approved}/changes"),
            None,
            HR,
        ),
        case(
            "POST",
            "/v1/leave/requests/{leave_request_id}/changes/preview",
            format!("/v1/leave/requests/{approved}/changes/preview"),
            Some(json!({"kind": "CANCEL"})),
            HR,
        ),
        case(
            "POST",
            "/v1/leave/requests/{leave_request_id}/changes",
            format!("/v1/leave/requests/{approved}/changes"),
            Some(json!({"kind": "CANCEL", "reason": "Synthetic cancelling reason"})),
            HR,
        ),
        // T-0221: after the changes, which need a leave that stands; it closes the change that waits by now.
        case(
            "POST",
            "/v1/leave/requests/{leave_request_id}/cancellation",
            format!("/v1/leave/requests/{approved}/cancellation"),
            Some(json!({"reason": "Synthetic cancelling reason"})),
            ADMINS,
        ),
    ]
}

/// T-0119: `/v1/today/*` needs `today.board.read` (owner, hr_admin, hr_officer, manager). The
/// fixture alert is about the fixture employee, who is in no manager's team: read / dismiss of it
/// is refused (403) for the manager.
fn today_cases(fixture: &Fixture) -> Vec<Case> {
    const BOARD: &[&str] = &["owner", "hr_admin", "hr_officer", "manager"];
    let alert = fixture.today_alert;
    let get = |template: &'static str, uri: &str| Case {
        method: "GET",
        template,
        uri: uri.into(),
        body: None,
        allowed: BOARD,
    };
    let mut cases = vec![
        get("/v1/today/summary", "/v1/today/summary"),
        get(
            "/v1/today/documents",
            "/v1/today/documents?within_days=60&document_type=NATIONAL_ID",
        ),
        get("/v1/today/contracts", "/v1/today/contracts?within_days=30"),
        get("/v1/today/absences", "/v1/today/absences"),
        get("/v1/today/people-events", "/v1/today/people-events"),
        get("/v1/today/headcount", "/v1/today/headcount"),
        get(
            "/v1/today/alerts",
            "/v1/today/alerts?unread_only=true&limit=10",
        ),
    ];
    for action in ["read", "dismiss"] {
        cases.push(Case {
            method: "POST",
            template: if action == "read" {
                "/v1/today/alerts/{alert_id}/read"
            } else {
                "/v1/today/alerts/{alert_id}/dismiss"
            },
            uri: format!("/v1/today/alerts/{alert}/{action}"),
            body: None,
            allowed: HR,
        });
    }
    cases
}

/// T-0113. Request endpoints have no single permission: every one needs `approvals.type.read`
/// (module gate), then the rule of the operation (requester / assignee / HR scope).
fn approval_cases(fixture: &Fixture) -> Vec<Case> {
    let ids = fixture.approvals;
    let target = fixture.target.membership_id;
    let (type_id, chain, decide, cancel, returned, delegation) = (
        ids.request_type,
        ids.chain,
        ids.to_decide,
        ids.to_cancel,
        ids.returned,
        ids.delegation,
    );
    let chain_body = json!({
        "name": "Matrix chain",
        "priority": 7,
        "condition": {"field": "request.days", "op": "gt", "value": 30},
        "steps": [{"actor": "ROLE", "role_code": "owner", "sla_days": 0, "on_timeout": "ESCALATE"}],
        "active": true
    });
    let case = |method, template, uri: String, body, allowed| Case {
        method,
        template,
        uri,
        body,
        allowed,
    };
    vec![
        case(
            "GET",
            "/v1/approvals/request-types",
            "/v1/approvals/request-types".into(),
            None,
            EVERYONE,
        ),
        case(
            "POST",
            "/v1/approvals/request-types",
            "/v1/approvals/request-types".into(),
            Some(
                json!({"code": "matrix_new", "name_ar": "نوع", "name_en": "Type", "enabled": true, "submit_mode": "BOTH"}),
            ),
            ADMINS,
        ),
        case(
            "PUT",
            "/v1/approvals/request-types/{request_type_id}",
            format!("/v1/approvals/request-types/{type_id}"),
            Some(
                json!({"name_ar": "نوع", "name_en": "Matrix type", "enabled": true, "submit_mode": "BOTH"}),
            ),
            ADMINS,
        ),
        case(
            "GET",
            "/v1/approvals/request-types/{request_type_id}/chains",
            format!("/v1/approvals/request-types/{type_id}/chains"),
            None,
            ADMINS,
        ),
        // T-0209: the company's tasks and what a path opens follow `tasks.rule.manage`.
        case(
            "GET",
            "/v1/company-tasks",
            "/v1/company-tasks".into(),
            None,
            ADMINS,
        ),
        // Nobody is named: an earlier case ends the employment of `target`.
        case(
            "POST",
            "/v1/company-tasks",
            "/v1/company-tasks".into(),
            Some(json!({
                "module": "GENERAL", "name_ar": "مهمة تجريبية", "name_en": "Synthetic task",
                "assignee": null
            })),
            ADMINS,
        ),
        case(
            "GET",
            "/v1/approvals/request-types/{request_type_id}/chain-tasks",
            format!("/v1/approvals/request-types/{type_id}/chain-tasks"),
            None,
            ADMINS,
        ),
        // T-0236 slice 6: the catalogue of condition facts is designer configuration.
        case(
            "GET",
            "/v1/approvals/request-types/{request_type_id}/condition-facts",
            format!("/v1/approvals/request-types/{type_id}/condition-facts"),
            None,
            ADMINS,
        ),
        // T-0147 request designer: configuration = approvals.type.manage; picker / dry-run = the
        // submit permissions (everyone submits for himself); one type = approvals.type.read.
        case(
            "GET",
            "/v1/approvals/request-types/{request_type_id}",
            format!("/v1/approvals/request-types/{type_id}"),
            None,
            EVERYONE,
        ),
        case(
            "GET",
            "/v1/approvals/request-types/{request_type_id}/form",
            format!("/v1/approvals/request-types/{type_id}/form"),
            None,
            ADMINS,
        ),
        case(
            "POST",
            "/v1/approvals/request-types/{request_type_id}/audience/preview",
            format!("/v1/approvals/request-types/{type_id}/audience/preview"),
            Some(json!({})),
            ADMINS,
        ),
        case(
            "POST",
            "/v1/approvals/request-types/{request_type_id}/publish/check",
            format!("/v1/approvals/request-types/{type_id}/publish/check"),
            None,
            ADMINS,
        ),
        case(
            "GET",
            "/v1/approvals/request-types/available",
            "/v1/approvals/request-types/available".into(),
            None,
            EVERYONE,
        ),
        case(
            "POST",
            "/v1/approvals/requests/dry-run",
            "/v1/approvals/requests/dry-run".into(),
            Some(json!({"request_type_id": type_id})),
            EVERYONE,
        ),
        case(
            "PUT",
            "/v1/approvals/request-types/{request_type_id}/form",
            format!("/v1/approvals/request-types/{type_id}/form"),
            Some(json!({"fields": [{"field_type": "YES_NO", "label_ar": "س", "label_en": "Q"}]})),
            ADMINS,
        ),
        case(
            "DELETE",
            "/v1/approvals/request-types/{request_type_id}/form",
            format!("/v1/approvals/request-types/{type_id}/form"),
            None,
            ADMINS,
        ),
        case(
            "PUT",
            "/v1/approvals/request-types/{request_type_id}/audience",
            format!("/v1/approvals/request-types/{type_id}/audience"),
            Some(json!({})),
            ADMINS,
        ),
        case(
            "PUT",
            "/v1/approvals/request-types/{request_type_id}/after-approval",
            format!("/v1/approvals/request-types/{type_id}/after-approval"),
            Some(json!({})),
            ADMINS,
        ),
        case(
            "POST",
            "/v1/approvals/request-types/{request_type_id}/publish",
            format!("/v1/approvals/request-types/{}/publish", ids.designer),
            Some(json!({"expected_draft_version": 1})),
            ADMINS,
        ),
        case(
            "DELETE",
            "/v1/approvals/request-types/{request_type_id}",
            format!("/v1/approvals/request-types/{}", ids.draft_type),
            None,
            ADMINS,
        ),
        case(
            "POST",
            "/v1/approvals/request-types/{request_type_id}/chains",
            format!("/v1/approvals/request-types/{type_id}/chains"),
            Some(chain_body.clone()),
            ADMINS,
        ),
        case(
            "POST",
            "/v1/approvals/chains/{chain_id}/copy",
            format!("/v1/approvals/chains/{chain}/copy"),
            Some(json!({"name": "Fallback copy"})),
            ADMINS,
        ),
        case(
            "PUT",
            "/v1/approvals/chains/{chain_id}",
            format!("/v1/approvals/chains/{chain}"),
            Some(json!({
                "name": "Fallback",
                "priority": 0,
                "condition": null,
                "steps": [{"actor": "ROLE", "role_code": "owner", "sla_days": 0, "on_timeout": "ESCALATE"}],
                "active": true
            })),
            ADMINS,
        ),
        case(
            "GET",
            "/v1/approvals/requests",
            "/v1/approvals/requests".into(),
            None,
            EVERYONE,
        ),
        case(
            "POST",
            "/v1/approvals/requests",
            "/v1/approvals/requests".into(),
            Some(json!({"request_type_code": "matrix", "facts": {"days": 2}})),
            EVERYONE,
        ),
        // T-0298: every row of the answer says whether it was decided; who may is tested in crates/approvals.
        case(
            "GET",
            "/v1/approvals/requests/counts",
            "/v1/approvals/requests/counts".into(),
            None,
            EVERYONE,
        ),
        case(
            "POST",
            "/v1/approvals/requests/decisions",
            "/v1/approvals/requests/decisions".into(),
            Some(
                json!({"decision": "APPROVE", "requests": [{"request_id": Uuid::now_v7(), "activation": 1}]}),
            ),
            EVERYONE,
        ),
        case(
            "GET",
            "/v1/approvals/all-requests/counts",
            "/v1/approvals/all-requests/counts?overdue=false".into(),
            None,
            HR,
        ),
        // T-0206: every request of the people in the reader's reach.
        case(
            "GET",
            "/v1/approvals/all-requests",
            "/v1/approvals/all-requests?status=IN_APPROVAL&overdue=false&from=2026-01-01".into(),
            None,
            HR,
        ),
        case(
            "GET",
            "/v1/approvals/all-requests/xlsx",
            "/v1/approvals/all-requests/xlsx?q=synthetic".into(),
            None,
            HR,
        ),
        // `target`'s request: HR scope reads it, the `owner` role pool also may decide it.
        case(
            "GET",
            "/v1/approvals/requests/{request_id}",
            format!("/v1/approvals/requests/{decide}"),
            None,
            HR,
        ),
        // T-0209: whoever may open the request reads what its approval opens.
        case(
            "GET",
            "/v1/approvals/requests/{request_id}/tasks-after-approval",
            format!("/v1/approvals/requests/{decide}/tasks-after-approval"),
            None,
            HR,
        ),
        case(
            "GET",
            "/v1/approvals/requests/{request_id}/pdf",
            format!("/v1/approvals/requests/{decide}/pdf?language=EN"),
            None,
            HR,
        ),
        case(
            "POST",
            "/v1/approvals/requests/{request_id}/decision",
            format!("/v1/approvals/requests/{decide}/decision"),
            Some(json!({"decision": "APPROVE", "activation": 1})),
            OWNER,
        ),
        case(
            "POST",
            "/v1/approvals/requests/{request_id}/cancel",
            format!("/v1/approvals/requests/{cancel}/cancel"),
            Some(json!({})),
            ADMINS,
        ),
        case(
            "POST",
            "/v1/approvals/requests/{request_id}/resubmit",
            format!("/v1/approvals/requests/{returned}/resubmit"),
            Some(json!({})),
            NOBODY,
        ),
        case(
            "GET",
            "/v1/approvals/inbox",
            "/v1/approvals/inbox".into(),
            None,
            EVERYONE,
        ),
        // T-0298: each reads only what waits for him or what he decided; tested in crates/approvals.
        case(
            "GET",
            "/v1/approvals/my-approvals",
            "/v1/approvals/my-approvals".into(),
            None,
            EVERYONE,
        ),
        case(
            "GET",
            "/v1/approvals/my-approvals/counts",
            "/v1/approvals/my-approvals/counts".into(),
            None,
            EVERYONE,
        ),
        case(
            "GET",
            "/v1/approvals/history",
            format!("/v1/approvals/history?actor_membership_id={target}"),
            None,
            HR,
        ),
        case(
            "GET",
            "/v1/approvals/delegations",
            "/v1/approvals/delegations".into(),
            None,
            EVERYONE,
        ),
        case(
            "POST",
            "/v1/approvals/delegations",
            "/v1/approvals/delegations".into(),
            Some(
                json!({"to_membership_id": target, "starts_on": "2026-12-01", "ends_on": "2026-12-31"}),
            ),
            EVERYONE,
        ),
        case(
            "POST",
            "/v1/approvals/delegations/{delegation_id}/revoke",
            format!("/v1/approvals/delegations/{delegation}/revoke"),
            None,
            ADMINS,
        ),
    ]
}

/// A tenant with default roles, one legal entity, a target member and one row of each people table
/// (the document without a number, written directly; unit and position unused, so deletable).
async fn make_fixture(db: &TestDb) -> (TenantContext, Fixture) {
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &PERMISSION_REGISTRY).await;
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let legal_entity_id = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en, status) \
         VALUES ($1, 'منشأة', 'Synthetic', 'active') RETURNING id",
    )
    .bind(tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    // The month is paid from live attendance: the confirmed sheet has its own tests (T-0149).
    sqlx::query(
        "INSERT INTO tenant_settings (tenant_id, key, value_type, value) \
         VALUES ($1, 'payroll.attendance_source', 'string', '\"LIVE\"')",
    )
    .bind(tenant.tenant_id.as_uuid())
    .execute(&mut *tx)
    .await
    .unwrap();
    let tenant_uuid = *tenant.tenant_id.as_uuid();
    let one = |sql: &'static str| sqlx::query_scalar::<_, Uuid>(sql).bind(tenant_uuid);
    let org_unit_id = one("INSERT INTO org_units (tenant_id, name_ar, name_en) VALUES ($1, 'وحدة', 'Unit') RETURNING id")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let position_id = one("INSERT INTO positions (tenant_id, title_ar, title_en) VALUES ($1, 'وظيفة', 'Position') RETURNING id")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let employee_id = one(
        "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, family_name_en, \
           nationality, gender, hire_date, legal_entity_id) \
         SELECT $1, 'SEED-1', 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2026-01-01', id \
         FROM legal_entities WHERE tenant_id = $1 RETURNING id",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let document_id = one(
        "INSERT INTO identity_documents (tenant_id, employee_id, document_type, expiry_date) \
         SELECT $1, id, 'NATIONAL_ID', DATE '2026-12-31' FROM employees WHERE tenant_id = $1 RETURNING id",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let contract_id = one(
        "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, probation_end_date, weekly_hours, \
           basic_salary) \
         SELECT $1, id, 'INDEFINITE', DATE '2026-01-01', DATE '2026-03-31', 48, 500000 FROM employees \
         WHERE tenant_id = $1 RETURNING id",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let pay_change = one(
        "INSERT INTO employment_events (tenant_id, employee_id, event_type, effective_date) \
         SELECT $1, id, 'SALARY_CHANGE', DATE '2026-02-01' FROM employees WHERE tenant_id = $1 RETURNING id",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    // As the daily job would write it (the job itself is tested in the today crate).
    let today_alert = one(
        "INSERT INTO today_alerts (tenant_id, kind, threshold_days, employee_id, subject_id, detail_code, due_date) \
         SELECT $1, 'DOCUMENT_EXPIRING', 30, employee_id, id, document_type, expiry_date \
         FROM identity_documents WHERE tenant_id = $1 RETURNING id",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO roles (tenant_id, code, name_ar, name_en) VALUES ($1, $2, 'دور للحذف', 'Role to delete')",
    )
    .bind(tenant_uuid)
    .bind(MATRIX_ROLE)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let target = member(
        db.migrator(),
        db.app_user(),
        tenant,
        &[("manager", DataScope::Team)],
    )
    .await;
    let approvals = approval_ids(db, tenant, target).await;
    let leave = leave_ids(db, tenant, employee_id).await;
    let time = time_ids(db, tenant, legal_entity_id, employee_id).await;
    let eos = eos_ids(db, tenant, legal_entity_id, employee_id).await;
    let letter = issued_letter(db, tenant, employee_id).await;
    let failed_letter = failed_letter(db, tenant, employee_id, approvals.to_decide).await;
    let custody = custody_ids(db, tenant, employee_id).await;
    let file = file_ids(db, tenant, employee_id, target.membership_id).await;
    // Last: the rows above (employees, loans) would make its calculated runs out of date (T-0217).
    let payroll = payroll_ids(db, tenant, legal_entity_id, employee_id).await;
    (
        tenant,
        Fixture {
            legal_entity_id,
            target,
            employee_id,
            org_unit_id,
            position_id,
            document_id,
            contract_id,
            pay_change,
            approvals,
            leave,
            time,
            today_alert,
            payroll,
            eos,
            letter,
            failed_letter,
            custody,
            file,
        },
    )
}

/// One row in each part of the fixture employee's file, a work location and a waiting change.
async fn file_ids(
    db: &TestDb,
    tenant: TenantContext,
    employee_id: Uuid,
    membership_id: Uuid,
) -> FileIds {
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let mut ids = FileIds::default();
    for (id, sql) in [
        (
            &mut ids.emergency_contact,
            "INSERT INTO employee_emergency_contacts (tenant_id, employee_id, call_order, relationship) \
             VALUES ($1, $2, 1, 'SIBLING') RETURNING id",
        ),
        (
            &mut ids.dependant,
            "INSERT INTO employee_dependants (tenant_id, employee_id, relationship, purposes) \
             VALUES ($1, $2, 'SON', '{MEDICAL_INSURANCE}') RETURNING id",
        ),
        (
            &mut ids.qualification,
            "INSERT INTO employee_qualifications (tenant_id, employee_id, level, subject) \
             VALUES ($1, $2, 'BACHELOR', 'Synthetic') RETURNING id",
        ),
    ] {
        *id = sqlx::query_scalar(sql)
            .bind(tenant.tenant_id.as_uuid())
            .bind(employee_id)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    }
    ids.work_location = sqlx::query_scalar(
        "INSERT INTO work_locations (tenant_id, name_ar, name_en) VALUES ($1, 'موقع', 'Location') RETURNING id",
    )
    .bind(tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    ids.custom_field = sqlx::query_scalar(
        "INSERT INTO employee_field_definitions (tenant_id, field_type, category, label_ar, label_en, position)          VALUES ($1, 'TEXT', 'JOB', 'حقل', 'Field', 1) RETURNING id",
    )
    .bind(tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    ids.change = sqlx::query_scalar(
        "INSERT INTO employment_changes (tenant_id, employee_id, effective_date, reason, fields, work_location_id, \
           requested_by_membership_id) \
         VALUES ($1, $2, current_date + 100, 'Synthetic', '{WORK_LOCATION}', $3, $4) RETURNING id",
    )
    .bind(tenant.tenant_id.as_uuid())
    .bind(employee_id)
    .bind(ids.work_location)
    .bind(membership_id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    ids.group = sqlx::query_scalar(
        "INSERT INTO employee_groups (tenant_id, name_ar, name_en, kind) \
         VALUES ($1, 'مجموعة', 'Matrix group', 'STATIC') RETURNING id",
    )
    .bind(tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    ids.business_unit = sqlx::query_scalar(
        "INSERT INTO business_units (tenant_id, name_ar, name_en) VALUES ($1, 'وحدة عمل', 'Business unit') RETURNING id",
    )
    .bind(tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    ids.grade = sqlx::query_scalar(
        "INSERT INTO grades (tenant_id, name_ar, name_en, sort_order) VALUES ($1, 'درجة', 'Grade', 1) RETURNING id",
    )
    .bind(tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    ids.area = sqlx::query_scalar(
        "INSERT INTO areas (tenant_id, name_ar, name_en, country) VALUES ($1, 'منطقة', 'Area', 'SAU') RETURNING id",
    )
    .bind(tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    ids.legal_hold = sqlx::query_scalar(
        "INSERT INTO privacy_legal_holds (tenant_id, employee_id, source, reason, placed_by_membership_id) \
         VALUES ($1, $2, 'MANUAL', 'Matrix case', $3) RETURNING id",
    )
    .bind(tenant.tenant_id.as_uuid())
    .bind(employee_id)
    .bind(membership_id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    ids
}

/// A shift with an assignment of the fixture employee, and a correction for him (on behalf),
/// written through the attendance services by a separate owner.
async fn time_ids(
    db: &TestDb,
    tenant: TenantContext,
    legal_entity_id: Uuid,
    employee_id: Uuid,
) -> TimeIds {
    static ACCESS: access::RoleAccess = access::RoleAccess;
    let owner = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::Owner).await;
    let as_owner = access::Caller {
        principal: owner,
        access: &ACCESS,
    };
    let module = attendance::Attendance::new(
        db.app_user().clone(),
        std::sync::Arc::new(kernel::SystemClock),
        std::sync::Arc::new(attendance::NoAbsences),
    );
    let meta = audit::RequestMeta::default();
    let shift = attendance::shifts::create(
        &module,
        &as_owner,
        &meta,
        &attendance::shifts::ShiftInput {
            code: "MATRIX".into(),
            name_ar: "وردية".into(),
            name_en: "Matrix shift".into(),
            start_time: "08:00".into(),
            end_time: "17:00".into(),
            grace_minutes: 15,
            work_days: vec![7, 1, 2, 3, 4],
            is_default: false,
            active: true,
        },
    )
    .await
    .unwrap();
    let assignment = attendance::shifts::create_assignment(
        &module,
        &as_owner,
        &meta,
        &attendance::shifts::ShiftAssignmentInput {
            shift_id: shift.id,
            employee_id: Some(employee_id),
            org_unit_id: None,
            effective_from: kernel::CivilDate::from_ymd(2026, 1, 1).unwrap(),
            effective_to: None,
        },
    )
    .await
    .unwrap();
    let at = |h: u32| {
        kernel::Timestamp::from_datetime(
            chrono::TimeZone::with_ymd_and_hms(&chrono::Utc, 2026, 11, 3, h, 0, 0).unwrap(),
        )
    };
    let correction = attendance::corrections::submit(
        &module,
        &as_owner,
        &meta,
        &attendance::corrections::CorrectionInput {
            employee_id: Some(employee_id),
            work_date: kernel::CivilDate::from_ymd(2026, 11, 3).unwrap(),
            check_in_at: Some(at(5)),
            check_out_at: Some(at(14)),
            reason: "Matrix correction".into(),
        },
    )
    .await
    .unwrap();
    let hour = |h: u32| {
        kernel::Timestamp::from_datetime(
            chrono::TimeZone::with_ymd_and_hms(&chrono::Utc, 2026, 11, 10, h, 0, 0).unwrap(),
        )
    };
    let short_absence = attendance::short_absence::submit(
        &module,
        &as_owner,
        &meta,
        &attendance::short_absence::ShortAbsenceInput {
            employee_id: Some(employee_id),
            work_date: kernel::CivilDate::from_ymd(2026, 11, 10).unwrap(),
            starts_at: Some(hour(10)),
            ends_at: Some(hour(11)),
            whole_day: false,
            reason: "Matrix absence".into(),
            reason_kind: None,
        },
    )
    .await
    .unwrap();
    // Approved as the worker would leave it, so that it can be taken back (every role has its own company).
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    sqlx::query(
        "UPDATE time_short_absences SET status = 'APPROVED', decided_at = now() WHERE id = $1",
    )
    .bind(short_absence.id)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    // T-0255: 02:30 of Tuesday 17 November: after the window of the 16th closed (01:00), before the 17th opens (04:00).
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let outside_punch: Uuid = sqlx::query_scalar(
        "INSERT INTO time_punches (tenant_id, employee_id, punched_at, direction, source) \
         VALUES ($1, $2, TIMESTAMPTZ '2026-11-16 23:30Z', 'OUT', 'MANUAL') RETURNING id",
    )
    .bind(tenant.tenant_id.as_uuid())
    .bind(employee_id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let overtime_request = attendance::overtime_request::submit(
        &module,
        &as_owner,
        &meta,
        &attendance::overtime_request::OvertimeRequestInput {
            employee_id: Some(employee_id),
            work_date: kernel::CivilDate::from_ymd(2026, 11, 10).unwrap(),
            minutes: 60,
            reason: "Matrix overtime".into(),
        },
    )
    .await
    .unwrap();
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    sqlx::query(
        "UPDATE time_overtime_requests SET status = 'APPROVED', decided_at = now() WHERE id = $1",
    )
    .bind(overtime_request.id)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let date = |y, m, d| kernel::CivilDate::from_ymd(y, m, d).unwrap();
    let spare = attendance::shifts::create(
        &module,
        &as_owner,
        &meta,
        &attendance::shifts::ShiftInput {
            code: "MATRIX_SPARE".into(),
            name_ar: "وردية".into(),
            name_en: "Spare shift".into(),
            start_time: "09:00".into(),
            end_time: "18:00".into(),
            grace_minutes: 10,
            work_days: vec![7, 1, 2, 3, 4],
            is_default: false,
            active: true,
        },
    )
    .await
    .unwrap();
    let draft = attendance::roster::create_changes(
        &module,
        &as_owner,
        &meta,
        &attendance::roster::RosterChangeInput {
            employee_ids: Some(vec![employee_id]),
            org_unit_id: None,
            kind: attendance::book::AssignmentKind::Temporary,
            shift_id: Some(shift.id),
            custom_periods: None,
            rest_day: None,
            from: date(2030, 2, 1),
            to: Some(date(2030, 2, 2)),
            weekdays: None,
            note: None,
            replace_overlaps: None,
            change_reason: None,
            work_location_id: None,
        },
    )
    .await
    .unwrap();
    let future = attendance::shifts::create_assignment(
        &module,
        &as_owner,
        &meta,
        &attendance::shifts::ShiftAssignmentInput {
            shift_id: shift.id,
            employee_id: Some(employee_id),
            org_unit_id: None,
            effective_from: date(2030, 5, 1),
            effective_to: None,
        },
    )
    .await
    .unwrap();
    let rule = attendance::rules::create(
        &module,
        &as_owner,
        &meta,
        &attendance::rules::EmployeeRuleInput {
            employee_id,
            punch_exempt: true,
            deduction_exempt: false,
            ramadan_reduced: false,
            effective_from: date(2030, 6, 1),
            effective_to: None,
            reason_code: attendance::rules::RuleReason::Senior,
            reason_text: None,
        },
    )
    .await
    .unwrap();
    let absence = attendance::sheet::items(
        &module,
        &as_owner,
        legal_entity_id,
        "2026-11",
        &attendance::sheet::ItemFilter {
            item_type: Some(attendance::sheet::SheetItemType::Absence),
            employee_id: Some(employee_id),
            ..attendance::sheet::ItemFilter::default()
        },
        &kernel::PageRequest::new(None, None).unwrap(),
    )
    .await
    .unwrap()
    .items
    .into_iter()
    .find(|item| item.work_date == date(2026, 11, 4))
    .unwrap();
    let decided = attendance::sheet::decide(
        &module,
        &as_owner,
        &meta,
        legal_entity_id,
        "2026-11",
        &attendance::sheet::SheetDecisionsInput {
            decisions: vec![attendance::sheet::SheetDecisionInput {
                employee_id,
                work_date: absence.work_date,
                decision: attendance::sheet::SheetDecisionCode::Confirmed,
                accepted_minutes: None,
                reason: None,
                facts_key: absence.facts_key,
            }],
        },
    )
    .await
    .unwrap();
    // T-0237: the first policy of a kind comes below the default one the service writes first.
    let policy_input = |kind, name: &str| attendance::policies::manage::TimePolicyInput {
        kind,
        name: name.into(),
        applies_to_all: true,
        org_unit_ids: Vec::new(),
        employee_ids: Vec::new(),
        group_ids: Vec::new(),
        overtime: None,
        excuse: (kind == attendance::policies::TimePolicyKind::Excuse)
            .then(attendance::policies::ExcuseRules::builtin),
        punch_correction: (kind == attendance::policies::TimePolicyKind::PunchCorrection)
            .then(attendance::policies::PunchCorrectionRules::default),
        punch_location: None,
        is_default: None,
        expected_version: None,
    };
    let policy = attendance::policies::manage::create(
        &module,
        &as_owner,
        &meta,
        &policy_input(
            attendance::policies::TimePolicyKind::PunchCorrection,
            "Matrix corrections",
        ),
    )
    .await
    .unwrap();
    let spare_policy = attendance::policies::manage::create(
        &module,
        &as_owner,
        &meta,
        &policy_input(attendance::policies::TimePolicyKind::Excuse, "Matrix spare"),
    )
    .await
    .unwrap();
    let default_policy = attendance::policies::manage::list(
        &module,
        &as_owner,
        attendance::policies::TimePolicyKind::PunchCorrection,
    )
    .await
    .unwrap()
    .items[0]
        .id;
    // T-0242: a fenced location, two groups naming it, and the default location policy (written on first list).
    // FORCE RLS: the row is written inside the tenant, as the owner.
    let mut site_tx = db::testing::owner_tenant_tx(db.migrator(), &tenant)
        .await
        .unwrap();
    let punch_site: Uuid = sqlx::query_scalar(
        "INSERT INTO work_locations (tenant_id, name_ar, name_en, latitude, longitude, fence_radius_m) \
         VALUES ($1, 'موقع البصمة', 'Punch site', 24.7136, 46.6753, 150) RETURNING id",
    )
    .bind(tenant.tenant_id.as_uuid())
    .fetch_one(&mut *site_tx)
    .await
    .unwrap();
    site_tx.commit().await.unwrap();
    let group_input = |name: &str| attendance::punch_location::groups::PunchLocationGroupInput {
        name_ar: format!("مجموعة {name}"),
        name_en: name.into(),
        separate_in_out: false,
        location_ids: vec![punch_site],
        check_in_location_ids: Vec::new(),
        check_out_location_ids: Vec::new(),
        expected_version: None,
    };
    let punch_group = attendance::punch_location::groups::create(
        &module,
        &as_owner,
        &meta,
        &group_input("Fixture group"),
    )
    .await
    .unwrap();
    let spare_punch_group = attendance::punch_location::groups::create(
        &module,
        &as_owner,
        &meta,
        &group_input("Spare group"),
    )
    .await
    .unwrap();
    let location_policy = attendance::policies::manage::list(
        &module,
        &as_owner,
        attendance::policies::TimePolicyKind::PunchLocation,
    )
    .await
    .unwrap()
    .items[0]
        .id;
    TimeIds {
        punch_site,
        punch_group: punch_group.id,
        spare_punch_group: spare_punch_group.id,
        location_policy,
        shift: shift.id,
        assignment: assignment.id,
        correction: correction.id,
        short_absence: short_absence.id,
        overtime_request: overtime_request.id,
        outside_punch,
        spare_pattern: spare.id,
        draft: draft.items[0].id,
        future: future.id,
        rule: rule.id,
        sheet_decision: decided.results[0].decision_id.unwrap(),
        policy: policy.id,
        default_policy,
        spare_policy: spare_policy.id,
    }
}

/// The company's leave data (seeded on first use) plus one extra holiday and one leave request for
/// the fixture employee, written through the leave services by a separate owner.
async fn leave_ids(db: &TestDb, tenant: TenantContext, employee_id: Uuid) -> LeaveIds {
    static ACCESS: access::RoleAccess = access::RoleAccess;
    let owner = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::Owner).await;
    let as_owner = access::Caller {
        principal: owner,
        access: &ACCESS,
    };
    let module = leave::Leave::new(
        db.app_user().clone(),
        std::sync::Arc::new(kernel::SystemClock),
    )
    .with_settlements(std::sync::Arc::new(eos::leavers::KnownLeavers));
    let meta = audit::RequestMeta::default();
    let holiday = leave::holidays::create(
        &module,
        &as_owner,
        &meta,
        &leave::holidays::HolidayInput::one_day(
            kernel::CivilDate::from_ymd(2026, 12, 30).unwrap(),
            "MATRIX_DAY",
            "يوم",
            "Matrix day",
        ),
    )
    .await
    .unwrap();
    let day = |month, day| kernel::CivilDate::from_ymd(2027, month, day).unwrap();
    let mut sent = Vec::new();
    for (code, start_date, end_date) in [
        ("exam", day(2, 1), day(2, 1)),
        ("unpaid", day(6, 7), day(6, 8)),
    ] {
        let input = leave::requests::LeaveRequestInput {
            day_part: None,
            outside_window_reason: None,
            employee_id: Some(employee_id),
            leave_type_code: code.into(),
            start_date,
            end_date,
            note: None,
            paper_file_ids: Vec::new(),
            event_date: None,
        };
        let request = leave::requests::submit(&module, &as_owner, &meta, &input)
            .await
            .unwrap();
        sent.push(request.id);
    }
    let (request, approved) = (sent[0], sent[1]);
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    // Sent like any other: a leave without an approval request (imported) takes no changes (T-0153).
    sqlx::query(
        "UPDATE leave_requests SET status = 'APPROVED', decided_at = now() WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tenant.tenant_id.as_uuid())
    .bind(approved)
    .execute(&mut *tx)
    .await
    .unwrap();
    // T-0116 d669-1: a written year end of the employee's annual balance, for the correction case.
    sqlx::query(
        "INSERT INTO leave_year_end_lines (tenant_id, employee_id, leave_type_code, year_end, held_x100, kept_x100, \
         lapsed_x100, rule) VALUES ($1, $2, 'annual', DATE '2026-01-01', 500, 0, 500, 'RESET')",
    )
    .bind(tenant.tenant_id.as_uuid())
    .bind(employee_id)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let entitlement = leave::entitlements::create(
        &module,
        &as_owner,
        &meta,
        &leave::entitlements::LeaveEntitlementInput {
            name_ar: "استحقاق".into(),
            name_en: "Matrix entitlement".into(),
            days_per_year: 26,
            upgrade: None,
            is_default: true,
            active: true,
        },
    )
    .await
    .unwrap();
    LeaveIds {
        holiday: holiday.id,
        request,
        approved,
        entitlement: entitlement.id,
    }
}

/// A request type `matrix` with a fallback chain (one step: the `owner` role), three requests by
/// `target` (one waiting, one to cancel, one RETURNED) and a delegation by `target`. Written through
/// the approvals services by a separate owner, so no case's caller has acted on them yet.
async fn approval_ids(db: &TestDb, tenant: TenantContext, target: Principal) -> ApprovalIds {
    use approvals::chain::{OnTimeout, StepActor, StepSpec};
    use approvals::requests::{Decision, DecisionInput, SubmitInput};
    let engine = approvals::Approvals::new(
        db.app_user().clone(),
        std::sync::Arc::new(approvals::MembershipDirectory),
        std::sync::Arc::new(kernel::SystemClock),
    );
    static ACCESS: access::RoleAccess = access::RoleAccess;
    let admin = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::Owner).await;
    let as_admin = access::Caller {
        principal: admin,
        access: &ACCESS,
    };
    let as_target = access::Caller {
        principal: target,
        access: &ACCESS,
    };
    let meta = audit::RequestMeta::default();
    let request_type = approvals::config::create_type(
        &engine,
        &as_admin,
        &meta,
        &approvals::config::RequestTypeInput {
            code: Some("matrix".into()),
            name_ar: "نوع".into(),
            name_en: "Matrix".into(),
            module: None,
            enabled: Some(true),
            submit_mode: Some(approvals::config::SubmitMode::Both),
            ..approvals::config::RequestTypeInput::default()
        },
    )
    .await
    .unwrap();
    let chain = approvals::config::create_chain(
        &engine,
        &as_admin,
        &meta,
        request_type.id,
        &approvals::config::ChainInput {
            after_actions: None,
            name: "Fallback".into(),
            priority: 0,
            condition: None,
            steps: vec![StepSpec {
                actor: StepActor::Role,
                membership_id: None,
                role_code: Some("owner".into()),
                manager_level: None,
                sla_days: 0,
                on_timeout: OnTimeout::Escalate,
                if_no_actor: None,
                reassign_to_membership_id: None,
            }],
            active: true,
        },
    )
    .await
    .unwrap();
    let submit = SubmitInput {
        request_type_code: "matrix".into(),
        subject_ref: None,
        entity_ref: None,
        facts: None,
    };
    let mut requests = Vec::new();
    for _ in 0..3 {
        let request = approvals::requests::submit(&engine, &as_target, &meta, &submit)
            .await
            .unwrap();
        requests.push(request.id);
    }
    let returned = DecisionInput {
        decision: Decision::Return,
        activation: 1,
        comment: None,
    };
    approvals::requests::decide(&engine, &as_admin, &meta, requests[2], &returned)
        .await
        .unwrap();
    let delegation = approvals::delegations::create(
        &engine,
        &as_target,
        &meta,
        &approvals::delegations::DelegationInput {
            from_membership_id: None,
            to_membership_id: admin.membership_id,
            request_type_id: None,
            starts_on: kernel::CivilDate::from_ymd(2026, 12, 1).unwrap(),
            ends_on: kernel::CivilDate::from_ymd(2026, 12, 31).unwrap(),
        },
    )
    .await
    .unwrap();
    let mut designer_types = Vec::new();
    for name in ["Matrix designer", "Matrix draft"] {
        let created = approvals::config::create_type(
            &engine,
            &as_admin,
            &meta,
            &approvals::config::RequestTypeInput {
                name_ar: format!("{name} ع"),
                name_en: name.into(),
                template: Some(approvals::config::RequestTemplate::GeneralHr),
                ..approvals::config::RequestTypeInput::default()
            },
        )
        .await
        .unwrap();
        designer_types.push(created.id);
    }
    ApprovalIds {
        request_type: request_type.id,
        chain: chain.id,
        to_decide: requests[0],
        to_cancel: requests[1],
        returned: requests[2],
        delegation: delegation.id,
        designer: designer_types[0],
        draft_type: designer_types[1],
    }
}

#[test]
fn the_matrix_lists_every_documented_operation() {
    let fixture = Fixture {
        legal_entity_id: Uuid::nil(),
        employee_id: Uuid::nil(),
        org_unit_id: Uuid::nil(),
        position_id: Uuid::nil(),
        document_id: Uuid::nil(),
        contract_id: Uuid::nil(),
        pay_change: Uuid::nil(),
        approvals: ApprovalIds {
            request_type: Uuid::nil(),
            chain: Uuid::nil(),
            to_decide: Uuid::nil(),
            to_cancel: Uuid::nil(),
            returned: Uuid::nil(),
            delegation: Uuid::nil(),
            designer: Uuid::nil(),
            draft_type: Uuid::nil(),
        },
        today_alert: Uuid::nil(),
        leave: LeaveIds {
            holiday: Uuid::nil(),
            request: Uuid::nil(),
            approved: Uuid::nil(),
            entitlement: Uuid::nil(),
        },
        time: TimeIds {
            shift: Uuid::nil(),
            assignment: Uuid::nil(),
            correction: Uuid::nil(),
            short_absence: Uuid::nil(),
            overtime_request: Uuid::nil(),
            outside_punch: Uuid::nil(),
            spare_pattern: Uuid::nil(),
            draft: Uuid::nil(),
            future: Uuid::nil(),
            rule: Uuid::nil(),
            sheet_decision: Uuid::nil(),
            policy: Uuid::nil(),
            default_policy: Uuid::nil(),
            spare_policy: Uuid::nil(),
            punch_site: Uuid::nil(),
            punch_group: Uuid::nil(),
            spare_punch_group: Uuid::nil(),
            location_policy: Uuid::nil(),
        },
        payroll: PayrollIds {
            draft: Uuid::nil(),
            entry: Uuid::nil(),
            note: Uuid::nil(),
            calculated: Uuid::nil(),
            calculated_at: kernel::Timestamp::from_datetime(chrono::DateTime::UNIX_EPOCH),
            approved: Uuid::nil(),
            component: Uuid::nil(),
            entry_name: 0,
            joined_names: [0; 2],
            corrected: Uuid::nil(),
            correction: Uuid::nil(),
            locked: Uuid::nil(),
            fresh_entity: Uuid::nil(),
            correction_check: "",
            unpaid: Uuid::nil(),
            unpaid_payslip: Uuid::nil(),
            paid: Uuid::nil(),
            paid_payslip: Uuid::nil(),
            paid_by_hand: Uuid::nil(),
            transfer: Uuid::nil(),
            court_decision: Uuid::nil(),
            salary_hold: Uuid::nil(),
            salary_holder: Uuid::nil(),
            reopenable: Uuid::nil(),
            trip_city: Uuid::nil(),
            trip: Uuid::nil(),
            ticket: Uuid::nil(),
            trial_entity: Uuid::nil(),
            pay_group: Uuid::nil(),
        },
        eos: EosIds {
            loan: Uuid::nil(),
            unpaid_request: Uuid::nil(),
            awaiting_payout: Uuid::nil(),
            loan_to_cancel: Uuid::nil(),
            loan_months: (Uuid::nil(), Uuid::nil()),
            loan_type: Uuid::nil(),
            draft: Uuid::nil(),
            to_submit: Uuid::nil(),
            to_cancel: Uuid::nil(),
            to_pay: Uuid::nil(),
            award: kernel::Money::from_halalas(0),
            award_edit: Uuid::nil(),
            entry: Uuid::nil(),
            remark: Uuid::nil(),
            to_reverse: (Uuid::nil(), Uuid::nil()),
            free_employee: Uuid::nil(),
            exit_free_employee: Uuid::nil(),
            exit_case: Uuid::nil(),
            exit_employee: Uuid::nil(),
            exit_to_cancel: Uuid::nil(),
            exit_to_close: Uuid::nil(),
        },
        letter: Uuid::nil(),
        failed_letter: Uuid::nil(),
        custody: CustodyIds {
            asset: Uuid::nil(),
            free_asset: Uuid::nil(),
            assignment: Uuid::nil(),
            violation: Uuid::nil(),
            custody_type: Uuid::nil(),
            custody_request: Uuid::nil(),
            disputed: Uuid::nil(),
            disputed_too: Uuid::nil(),
            to_transfer: Uuid::nil(),
            broken: Uuid::nil(),
            undecided: Uuid::nil(),
            charged: Uuid::nil(),
            charged_too: Uuid::nil(),
            undertaking: Uuid::nil(),
        },
        file: FileIds::default(),
        target: Principal {
            tenant: TenantContext {
                tenant_id: kernel::TenantId::generate(),
            },
            user_id: kernel::UserId::generate(),
            membership_id: Uuid::nil(),
        },
    };
    let elsewhere: Vec<(&str, &str)> = PUBLIC
        .iter()
        .chain(SELF_LINKED.iter())
        .chain(SELF_OWNED.iter())
        .chain(OPERATION_OWNED.iter())
        .chain(OBJECTION_OWNED.iter())
        .chain(EXEMPTION_ONCE.iter())
        .chain(REPORT_ELSEWHERE.iter())
        .chain(TASK_OWNED.iter())
        .chain(EXIT_PLAN_OWNED.iter())
        .chain(COMPANY_TASK_OWNED.iter())
        .chain(SHEET_ONCE.iter())
        .chain(REMIND_ONCE.iter())
        .chain(CHAIN_REMOVED_ONCE.iter())
        .chain(SETTLEMENT_SHEET_ONCE.iter())
        .chain(SHEET_REMINDER_ELSEWHERE.iter())
        .chain(EMAIL_TEST_NEEDS_SERVER.iter())
        .chain(EMAIL_NEEDS_ROW.iter())
        .chain(FILE_OWNED.iter())
        .chain(ENTRY_FILE_OWNED.iter())
        .chain(MONTH_ORDER_ELSEWHERE.iter())
        .chain(TRANSFERS_ELSEWHERE.iter())
        .chain(LATE_JOINERS_ELSEWHERE.iter())
        .chain(LATE_UNPAID_LEAVE_ELSEWHERE.iter())
        .chain(OWED_MONTHS_ELSEWHERE.iter())
        .chain(SETTLEMENT_DIFFERENCES_ELSEWHERE.iter())
        .chain(SETTLEMENT_SALARY_ELSEWHERE.iter())
        .chain(SALARY_CHANGE_ELSEWHERE.iter())
        .chain(PAY_ITEMS_ELSEWHERE.iter())
        .chain(TICKET_POLICY_ELSEWHERE.iter())
        .chain(TRIP_POLICIES_ELSEWHERE.iter())
        .chain(HOUR_POLICIES_ELSEWHERE.iter())
        .chain(LOAN_TYPES_ELSEWHERE.iter())
        .chain(ROSTER_FILE_OWNED.iter())
        .chain(FILE_UPDATE_OWNED.iter())
        .chain(DRAFT_OWNED.iter())
        .chain(VIEW_OWNED.iter())
        .chain(PUNCH_POSITION_KEPT.iter())
        .chain(DEVICES_ELSEWHERE.iter())
        .chain(RESIGNATION_ELSEWHERE.iter())
        .chain(INVITES_ELSEWHERE.iter())
        .chain(PREHIRE_ELSEWHERE.iter())
        .copied()
        .collect();
    assert_covers_every_operation(&cases(&fixture), &elsewhere);
}

#[test]
fn the_registry_is_valid() {
    assert_eq!(PERMISSION_REGISTRY.problems(), Vec::<String>::new());
}

/// T-0146 D2: an attendance-rule key follows `time.shift.manage` too, so HR_ADMIN (who holds it but
/// not `platform.settings.update`) may change it; the matrix has one row per operation, so the
/// second PATCH row lives here.
#[tokio::test]
async fn attendance_rule_keys_follow_the_shift_permission() {
    let db = TestDb::create().await;
    let case = Case {
        method: "PATCH",
        template: "/v1/tenancy/settings",
        uri: "/v1/tenancy/settings".to_owned(),
        body: Some(json!({"changes": [{"key": "payroll.late_allowance_minutes", "value": 15}]})),
        allowed: ADMINS,
    };
    for role in DefaultRole::ALL {
        let (tenant, _) = make_fixture(&db).await;
        let principal = member_with_role(db.migrator(), db.app_user(), tenant, role).await;
        let allowed = case.allowed.contains(&role.code());
        check(db.app_user(), role.code(), principal, &case, allowed).await;
    }
    db.drop_database().await;
}

/// T-0183: org units (with their heads) and positions belong to the whole company: the role that may
/// change them company-wide is refused when it is held for a team, a unit, a legal entity or oneself.
/// The same role company-wide is allowed: that is its row in the table above.
#[tokio::test]
async fn org_units_and_positions_need_a_company_wide_grant() {
    let db = TestDb::create().await;
    let (tenant, fixture) = make_fixture(&db).await;
    let cases: Vec<Case> = people_cases(&fixture)
        .into_iter()
        .filter(|case| {
            case.template.starts_with("/v1/people/org-units")
                || case.template.starts_with("/v1/people/positions")
        })
        .collect();
    assert!(
        cases
            .iter()
            .any(|case| case.template.ends_with("/{org_unit_id}/head"))
    );
    for scope in [
        DataScope::Team,
        DataScope::OwnSelf,
        DataScope::OrgUnit(fixture.org_unit_id),
        DataScope::LegalEntity(fixture.legal_entity_id),
    ] {
        let principal = member(
            db.migrator(),
            db.app_user(),
            tenant,
            &[("hr_officer", scope)],
        )
        .await;
        for case in &cases {
            let who = format!("hr_officer for {scope:?}");
            check(db.app_user(), &who, principal, case, false).await;
        }
    }
    db.drop_database().await;
}

/// T-0146: the settings hub and the per-group setting rights only look up existing codes (spec 08
/// D2: no new codes).
#[test]
fn settings_hub_codes_exist() {
    let mut codes: Vec<String> = settingshub::SECTIONS
        .iter()
        .flat_map(|d| std::iter::once(d.read).chain(d.change))
        .map(|p| p.to_string())
        .collect();
    for def in tenancy::settings::SETTINGS {
        codes.push(tenancy::settings::change_permission(def.group).to_string());
    }
    for code in codes {
        assert!(PERMISSION_REGISTRY.get(&code).is_some(), "{code}");
    }
}

#[tokio::test]
async fn every_default_role_against_every_endpoint() {
    let db = TestDb::create().await;
    for role in DefaultRole::ALL {
        // A fresh tenant per role: one role's writes never change another role's outcome.
        let (tenant, fixture) = make_fixture(&db).await;
        let principal = member_with_role(db.migrator(), db.app_user(), tenant, role).await;
        for case in cases(&fixture) {
            let allowed = case.allowed.contains(&role.code());
            let hidden = CUSTODY_HIDDEN.contains(&(case.method, case.template))
                || LOAN_HIDDEN.contains(&(case.method, case.template))
                || PUNCH_POLICY_HIDDEN.contains(&(case.method, case.template));
            if !allowed && hidden {
                check_hidden(db.app_user(), role.code(), principal, &case).await;
            } else {
                check(db.app_user(), role.code(), principal, &case, allowed).await;
            }
        }
    }
    db.drop_database().await;
}

/// T-0278: `payroll.run.manage` reminds whoever can confirm the sheet, every other role is refused, and to another
/// company the run does not exist.
#[tokio::test]
async fn only_the_payroll_manager_reminds_about_the_attendance_sheet() {
    let db = TestDb::create().await;
    let [(method, template)] = SHEET_REMINDER_ELSEWHERE;
    for role in DefaultRole::ALL {
        let (tenant, fixture) = make_fixture(&db).await;
        let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
        sqlx::query(
            "UPDATE tenant_settings SET value = '\"CONFIRMED_SHEET\"' \
             WHERE tenant_id = $1 AND key = 'payroll.attendance_source'",
        )
        .bind(tenant.tenant_id.as_uuid())
        .execute(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
        let case = Case {
            method,
            template,
            uri: format!(
                "/v1/payroll/runs/{}/attendance/remind",
                fixture.payroll.calculated
            ),
            body: None,
            allowed: ADMINS,
        };
        let (elsewhere, _) = make_fixture(&db).await;
        let stranger =
            member_with_role(db.migrator(), db.app_user(), elsewhere, DefaultRole::Owner).await;
        check_hidden(db.app_user(), "another company", stranger, &case).await;
        // The fixture's own owner can confirm the sheet too: there is somebody to remind.
        let principal = member_with_role(db.migrator(), db.app_user(), tenant, role).await;
        let allowed = case.allowed.contains(&role.code());
        check(db.app_user(), role.code(), principal, &case, allowed).await;
    }
    db.drop_database().await;
}

/// q552-2: deleting an entry names the version that was read, as changing it does; the fixture's
/// entry was never changed (version 1).
#[tokio::test]
async fn an_entry_is_deleted_only_in_the_version_that_was_read() {
    let db = TestDb::create().await;
    let (tenant, fixture) = make_fixture(&db).await;
    let hr = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
    let (draft, entry) = (fixture.payroll.draft, fixture.payroll.entry);
    let delete = async |query: &str| {
        let uri = format!("/v1/payroll/runs/{draft}/entries/{entry}{query}");
        let response = common::send(
            common::matrix::app_as(db.app_user().clone(), hr),
            common::matrix::request("DELETE", &uri, None),
        )
        .await;
        let status = response.status();
        let body = if status == axum::http::StatusCode::NO_CONTENT {
            Value::Null
        } else {
            common::json_body(response).await
        };
        (status, body)
    };

    let (status, _) = delete("").await;
    assert_eq!(
        status,
        axum::http::StatusCode::BAD_REQUEST,
        "the version is required"
    );
    let (status, body) = delete("?expected_version=2").await;
    assert_eq!(status, axum::http::StatusCode::CONFLICT);
    assert_eq!(body["error"]["details"][0]["field"], "expected_version");
    assert_eq!(body["error"]["details"][0]["code"], "STALE_VERSION");
    let (status, _) = delete("?expected_version=1").await;
    assert_eq!(status, axum::http::StatusCode::NO_CONTENT);
    let (status, _) = delete("?expected_version=1").await;
    assert_eq!(status, axum::http::StatusCode::NOT_FOUND);
    db.drop_database().await;
}

#[tokio::test]
async fn callers_without_a_usable_membership_are_refused_everywhere() {
    let db = TestDb::create().await;
    let (tenant, fixture) = make_fixture(&db).await;
    // A member without any role.
    let no_role = member(db.migrator(), db.app_user(), tenant, &[]).await;
    // An owner whose membership is suspended (T-0040 AC-S5: re-read on every request).
    let suspended =
        member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::Owner).await;
    set_membership_status(db.app_user(), &suspended, "suspended").await;
    // No membership in this tenant at all, e.g. a platform administrator (spec §2: never reads
    // tenant data by default) or an owner of ANOTHER tenant.
    let outsider = Principal {
        membership_id: Uuid::now_v7(),
        ..no_role
    };
    let (_, other_fixture) = make_fixture(&db).await;
    let other_tenant_owner = member_with_role(
        db.migrator(),
        db.app_user(),
        other_fixture.target.tenant,
        DefaultRole::Owner,
    )
    .await;
    let foreign_owner_here = Principal {
        tenant,
        ..other_tenant_owner
    };
    for (who, principal) in [
        ("member without role", no_role),
        ("suspended owner", suspended),
        ("platform admin / outsider", outsider),
        ("owner of another tenant", foreign_owner_here),
    ] {
        for case in cases(&fixture) {
            check(db.app_user(), who, principal, &case, false).await;
        }
    }
    db.drop_database().await;
}

/// T-0188: the operator's read-only check `ops/builtin_request_facts.sql`.
const FACT_CHECK: &str = include_str!("../ops/builtin_request_facts.sql");

/// (type code, finding, fact names) per listed request of the company, run as the file's header says.
async fn fact_check(
    db: &TestDb,
    tenant: TenantContext,
) -> std::collections::BTreeMap<Uuid, (String, String, Vec<String>)> {
    use sqlx::Row;
    let mut tx = db::testing::owner_tenant_tx(db.migrator(), &tenant)
        .await
        .unwrap();
    sqlx::query("SET TRANSACTION READ ONLY")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query(FACT_CHECK)
        .fetch_all(&mut *tx)
        .await
        .unwrap()
        .iter()
        .map(|row| {
            (
                row.get("request_id"),
                (
                    row.get("type_code"),
                    row.get("finding"),
                    row.get("fact_keys"),
                ),
            )
        })
        .collect()
}

/// The check lists nothing for requests their modules wrote, and every built-in type when a fact of
/// the request or its record is not what the module sent.
#[tokio::test]
async fn the_builtin_request_fact_check_lists_only_what_differs() {
    use std::collections::BTreeMap;
    let db = TestDb::create().await;
    let (tenant, fixture) = make_fixture(&db).await;
    let t = *tenant.tenant_id.as_uuid();
    let owner = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::Owner).await;
    static ACCESS: access::RoleAccess = access::RoleAccess;
    let as_owner = access::Caller {
        principal: owner,
        access: &ACCESS,
    };
    let engine = approvals::Approvals::new(
        db.app_user().clone(),
        std::sync::Arc::new(approvals::MembershipDirectory),
        std::sync::Arc::new(kernel::SystemClock),
    );
    let send = |code: &'static str, record: Uuid, facts: serde_json::Value| {
        let (db, engine, as_owner) = (&db, &engine, &as_owner);
        async move {
            let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
            for builtin in [
                leave::changes::approval_type(),
                loans::approval_type(),
                loans::change_approval_type(),
                eos::approval_type(),
                letters::approval_type(),
                custody::approval_type(),
                attendance::devices::binding_type(),
                attendance::sheet::review_type(),
                discipline::reports::approval_type(),
            ] {
                approvals::config::ensure_builtin_type(&mut tx, &builtin)
                    .await
                    .unwrap();
            }
            let request = approvals::requests::submit_in(
                engine,
                &mut tx,
                as_owner,
                &audit::RequestMeta::default(),
                &approvals::requests::SubmitInput {
                    request_type_code: code.into(),
                    subject_ref: None,
                    entity_ref: Some(record),
                    facts: Some(facts),
                },
            )
            .await
            .unwrap();
            tx.commit().await.unwrap();
            request.id
        }
    };
    // The fixture's modules wrote payroll, leave, attendance and discipline; the others here,
    // with the values that are not compared (request day, extra field).
    let (loan, change, letter) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
    let custody_record = Uuid::now_v7();
    let loan_request = send(
        "loan",
        loan,
        json!({"kind": "LOAN", "principal": 90_000, "installment_count": 3, "first_month": "2027-01",
            "installment_share_bp": 600, "installment_share_band": "WITHIN_LIMIT", "warnings": "MAX_AMOUNT"}),
    )
    .await;
    let change_request = send(
        "loan_change",
        change,
        json!({"kind": "SETTLE", "loan_id": fixture.eos.loan, "settle_amount": 40_000, "effect": "FULL"}),
    )
    .await;
    let letter_request = send(
        "letter",
        letter,
        json!({"letter_type": "EXPERIENCE", "language": "EN", "f1": "extra"}),
    )
    .await;
    let custody_request = send(
        "custody_request",
        custody_record,
        json!({"kind": "ISSUE", "category": "LAPTOP"}),
    )
    .await;
    // T-0299: what a manager reported, without a severity.
    let report_record = Uuid::now_v7();
    let report_request = send(
        "violation_report",
        report_record,
        json!({"violation_code": "absence_day"}),
    )
    .await;
    // T-0153: a request to cancel the fixture's approved leave.
    let leave_change_record = Uuid::now_v7();
    let approved_leave = fixture.leave.approved;
    let leave_change_request = send(
        "leave_change",
        leave_change_record,
        json!({"leave_request_id": approved_leave, "kind": "CANCEL", "leave_type_code": "unpaid", "days": 2,
            "start_date": "2027-06-07", "end_date_before": "2027-06-08", "pay_may_differ": true}),
    )
    .await;
    // T-0242 S3: a phone binding request and its PENDING phone row (synthetic key hash).
    let device_record = Uuid::now_v7();
    let device_request = send(
        "time.device_binding",
        device_record,
        json!({"platform": "ANDROID", "label": "Synthetic phone"}),
    )
    .await;
    // T-0244 S6: a monthly sheet sent for review, and the version that keeps the request.
    let sheet_record = Uuid::now_v7();
    let sheet_request = send(
        "attendance_review",
        sheet_record,
        json!({"month": "2031-03", "legal_entity_name_ar": "منشأة الفحص", "legal_entity_name_en": "Check entity",
            "employee_count": 1}),
    )
    .await;
    // T-0257 S1: a resignation request. Its type starts switched off and without a chain: the company (here the
    // owner) switches it on and gives it one, then the request goes like any other.
    let resignation_record = Uuid::now_v7();
    {
        let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
        eos::resignations::ensure_type(&mut tx).await.unwrap();
        let switch = approvals::config::switch_of(&mut tx, "resignation")
            .await
            .unwrap()
            .unwrap();
        tx.commit().await.unwrap();
        assert!(!switch.takes_requests());
        // Nobody may switch the kind on through the api yet (s938-1): the fixture writes it.
        let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
        sqlx::query(
            "UPDATE approval_request_types SET enabled = true WHERE tenant_id = $1 AND id = $2",
        )
        .bind(t)
        .bind(switch.id)
        .execute(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
        approvals::config::create_chain(
            &engine,
            &as_owner,
            &audit::RequestMeta::default(),
            switch.id,
            &approvals::config::ChainInput {
                after_actions: None,
                name: "Synthetic chain".to_owned(),
                priority: 0,
                condition: None,
                steps: eos::approval_type().default_steps,
                active: true,
            },
        )
        .await
        .unwrap();
    }
    let resignation_request = send(
        "resignation",
        resignation_record,
        json!({"last_working_day": "2027-01-31", "notice_required_days": 30,
            "notice_given_days": 20, "notice_shortfall_days": 10}),
    )
    .await;
    let mut tx = db::testing::owner_tenant_tx(db.migrator(), &tenant)
        .await
        .unwrap();
    let settlement: serde_json::Value = sqlx::query_scalar(
        "SELECT jsonb_build_object('termination_type', termination_type, 'service_days', service_days, \
           'net_amount', net_amount, 'settlement_additions_outside', (SELECT sum(e.amount)::bigint FROM eos_settlement_entries e \
             WHERE e.tenant_id = s.tenant_id AND e.settlement_id = s.id AND e.payment_way = 'OUTSIDE_RUN')) \
         FROM eos_settlements s WHERE s.tenant_id = $1 AND s.id = $2",
    )
    .bind(t)
    .bind(fixture.eos.draft)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let eos_request = send("eos_settlement", fixture.eos.draft, settlement).await;
    let mut tx = db::testing::owner_tenant_tx(db.migrator(), &tenant)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO loans (id, tenant_id, employee_id, kind, principal, installment_count, first_month, approval_request_id) \
         VALUES ($1, $2, $3, 'LOAN', 90000, 3, DATE '2027-01-01', $4)",
    )
    .bind(loan)
    .bind(t)
    .bind(fixture.employee_id)
    .bind(loan_request)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO loan_change_requests (id, tenant_id, loan_id, employee_id, kind, requested_by_membership_id, \
           approval_request_id, payload) VALUES ($1, $2, $3, $4, 'SETTLE', $5, $6, $7)",
    )
    .bind(change)
    .bind(t)
    .bind(fixture.eos.loan)
    .bind(fixture.employee_id)
    .bind(owner.membership_id)
    .bind(change_request)
    .bind(json!({"facts": {"settle_amount": 40_000, "effect": "FULL"}}))
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO leave_changes (id, tenant_id, leave_request_id, employee_id, kind, end_date_before, \
           days_change_x100, reason, approval_request_id, requested_by_membership_id) \
         SELECT $1, tenant_id, id, employee_id, 'CANCEL', end_date, -200, 'Synthetic reason', $4, $5 \
         FROM leave_requests WHERE tenant_id = $2 AND id = $3",
    )
    .bind(leave_change_record)
    .bind(t)
    .bind(approved_leave)
    .bind(leave_change_request)
    .bind(owner.membership_id)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO hr_letters (id, tenant_id, employee_id, letter_type, language, approval_request_id) \
         VALUES ($1, $2, $3, 'EXPERIENCE', 'EN', $4)",
    )
    .bind(letter)
    .bind(t)
    .bind(fixture.employee_id)
    .bind(letter_request)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "WITH t AS (INSERT INTO custody_types (tenant_id, category, name_ar, name_en) \
                    VALUES ($2, 'LAPTOP', 'نوع الفحص', 'Check type') RETURNING id) \
         INSERT INTO custody_requests (id, tenant_id, employee_id, kind, type_id, wanted_on, requested_by_membership_id, \
           approval_request_id) SELECT $1, $2, $3, 'ISSUE', t.id, DATE '2027-01-01', $4, $5 FROM t",
    )
    .bind(custody_record)
    .bind(t)
    .bind(fixture.employee_id)
    .bind(owner.membership_id)
    .bind(custody_request)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO time_devices (id, tenant_id, employee_id, key_hash, platform, label, status, origin, \
           approval_request_id) VALUES ($1, $2, $3, decode(repeat('ab', 32), 'hex'), 'ANDROID', 'Synthetic phone', \
           'PENDING', 'REQUEST', $4)",
    )
    .bind(device_record)
    .bind(t)
    .bind(fixture.employee_id)
    .bind(device_request)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO discipline_reports (id, tenant_id, employee_id, violation_code, occurred_on, reported_on, \
           description, reported_by_membership_id, approval_request_id) \
         VALUES ($1, $2, $3, 'absence_day', DATE '2027-01-01', DATE '2027-01-02', 'Synthetic report', $4, $5)",
    )
    .bind(report_record)
    .bind(t)
    .bind(fixture.employee_id)
    .bind(owner.membership_id)
    .bind(report_request)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO resignation_requests (id, tenant_id, employee_id, requested_on, last_working_day, reason_code, \
           notice_required_days, notice_given_days, notice_shortfall_days, approval_request_id) \
         VALUES ($1, $2, $3, DATE '2027-01-11', DATE '2027-01-31', 'PERSONAL', 30, 20, 10, $4)",
    )
    .bind(resignation_record)
    .bind(t)
    .bind(fixture.employee_id)
    .bind(resignation_request)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE eos_settlements SET status = 'PENDING_APPROVAL', approval_request_id = $3, submitted_at = now() \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(t)
    .bind(fixture.eos.draft)
    .bind(eos_request)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO time_sheets (id, tenant_id, legal_entity_id, month) VALUES ($1, $2, $3, DATE '2031-03-01')",
    )
    .bind(sheet_record)
    .bind(t)
    .bind(fixture.legal_entity_id)
    .execute(&mut *tx)
    .await
    .unwrap();
    let sheet_version: Uuid = sqlx::query_scalar(
        "INSERT INTO time_sheet_versions (tenant_id, sheet_id, version_no, closed_through, policy, \
           confirmed_by_membership_id, review_request_id) \
         VALUES ($1, $2, 1, DATE '2031-03-31', '{}', $3, $4) RETURNING id",
    )
    .bind(t)
    .bind(sheet_record)
    .bind(owner.membership_id)
    .bind(sheet_request)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE time_sheets SET current_version_id = $3, review_pending = true WHERE tenant_id = $1 AND id = $2",
    )
    .bind(t)
    .bind(sheet_record)
    .bind(sheet_version)
    .execute(&mut *tx)
    .await
    .unwrap();
    let requests: BTreeMap<String, Uuid> = sqlx::query_as::<_, (String, Uuid)>(
        "SELECT t.code, r.id FROM approval_requests r JOIN approval_request_types t ON t.id = r.request_type_id \
         WHERE r.tenant_id = $1 AND t.module IS NOT NULL",
    )
    .bind(t)
    .fetch_all(&mut *tx)
    .await
    .unwrap()
    .into_iter()
    .collect();
    tx.commit().await.unwrap();
    // One request of every built-in type (a new type must be added here and to the query).
    let mut every_type: Vec<&str> = approvals::kinds::codes().copied().collect();
    every_type.sort_unstable();
    assert_eq!(requests.keys().collect::<Vec<_>>(), every_type);
    assert_eq!(fact_check(&db, tenant).await, BTreeMap::new());
    // Each fact a module sends has a name a task rule may ask about (T-0199 W3).
    let mut tx = db::testing::owner_tenant_tx(db.migrator(), &tenant)
        .await
        .unwrap();
    for (code, id) in &requests {
        let facts: BTreeMap<String, serde_json::Value> = serde_json::from_value(
            sqlx::query_scalar(
                "SELECT facts FROM approval_requests WHERE tenant_id = $1 AND id = $2",
            )
            .bind(t)
            .bind(id)
            .fetch_one(&mut *tx)
            .await
            .unwrap(),
        )
        .unwrap();
        let known = approvals::request_names::builtin_facts(code).unwrap();
        for name in facts.keys() {
            let of_form = approvals::form::is_field_key(name);
            assert!(of_form || known.contains(&name.as_str()), "{code}: {name}");
        }
    }
    tx.commit().await.unwrap();

    // One fact of each request changed; a fact the module never sends on one of them.
    let changes = [
        ("attendance_correction", json!({"work_date": "2020-01-01"})),
        ("custody_request", json!({"category": "PHONE"})),
        ("discipline_penalty", json!({"deduction_amount": 1})),
        // What was written is never a fact: one that appears is reported.
        (
            "violation_report",
            json!({"violation_code": "other", "description": "x"}),
        ),
        ("eos_settlement", json!({"service_days": -1})),
        ("leave", json!({"amount": 1, "days": 300})),
        // The reason of a change is never a fact: one that appears is reported.
        ("leave_change", json!({"days": 300, "reason": "x"})),
        ("letter", json!({"letter_type": "NOC"})),
        ("loan", json!({"first_month": "2027-02", "principal": 1})),
        (
            "loan_change",
            json!({"kind": "POSTPONE", "settle_amount": 1}),
        ),
        ("payroll_run", json!({"net_total": -1})),
        ("short_absence", json!({"to_time": "16:00"})),
        ("overtime_request", json!({"minutes": 600})),
        // The purpose of a trip is never a fact: one that appears is reported.
        ("business_trip", json!({"days": 300, "purpose": "x"})),
        ("flight_ticket", json!({"ticket_count": 9})),
        ("time.device_binding", json!({"platform": "IOS"})),
        ("attendance_review", json!({"month": "2020-01"})),
        // The reason of a resignation is never a fact: one that appears is reported.
        ("resignation", json!({"reason_code": "OTHER"})),
    ];
    let mut expected = BTreeMap::new();
    let mut tx = db::testing::owner_tenant_tx(db.migrator(), &tenant)
        .await
        .unwrap();
    for (code, change) in &changes {
        sqlx::query(
            "UPDATE approval_requests SET facts = facts || $3::jsonb WHERE tenant_id = $1 AND id = $2",
        )
        .bind(t)
        .bind(requests[*code])
        .bind(change)
        .execute(&mut *tx)
        .await
        .unwrap();
        let keys = change.as_object().unwrap().keys().cloned().collect();
        expected.insert(
            requests[*code],
            ((*code).to_owned(), "DIFFERENT_FACTS".to_owned(), keys),
        );
    }
    tx.commit().await.unwrap();
    assert_eq!(fact_check(&db, tenant).await, expected);

    // No record at all, and a record that belongs to another request (sent before T-0194: the missing
    // first month is not a difference).
    let alone = send("letter", Uuid::now_v7(), json!({"language": "AR"})).await;
    let second = send(
        "loan",
        loan,
        json!({"kind": "LOAN", "principal": 90_000, "installment_count": 4}),
    )
    .await;
    expected.insert(alone, ("letter".into(), "NO_RECORD".into(), Vec::new()));
    expected.insert(
        second,
        (
            "loan".into(),
            "OTHER_REQUEST".into(),
            vec!["installment_count".into()],
        ),
    );
    assert_eq!(fact_check(&db, tenant).await, expected);
    // Another company's data is never in the answer.
    let (other_tenant, _) = make_fixture(&db).await;
    assert_eq!(fact_check(&db, other_tenant).await, BTreeMap::new());
    db.drop_database().await;
}
