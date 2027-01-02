//! `/v1/payroll/months/*` (T-0202): what stops or spoils a salary before the run, and the step the month
//! is at; every pay group of a month (T-0278); the months of an employee, who came to a run and what was done with it (T-0280); and where a run takes attendance from (T-0149). Thin HTTP layer over `payroll::month` and
//! `payroll::run_attendance`.

use axum::extract::State;
use payroll::employee_months::PayrollEmployeeMonths;
use payroll::month::{PayrollMonthCheck, PayrollMonthState};
use payroll::month_overview::PayrollMonthOverview;
use payroll::run_activity::PayrollRunActivity;
use payroll::run_added_people::PayrollRunAddedPeople;
use payroll::run_attendance::{RunAttendance, RunAttendanceReminder};
use serde::Deserialize;
use utoipa::IntoParams;
use uuid::Uuid;

use crate::auth::{Authenticated, Meta};
use crate::error::{ApiError, ErrorResponse};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::routes::AppState;
use crate::routes::payroll::{PayrollRunPath, module};

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct PayrollMonthQuery {
    pub legal_entity_id: Uuid,
    /// `YYYY-MM`.
    #[param(pattern = r"^\d{4}-\d{2}$")]
    pub month: String,
}

#[utoipa::path(
    get,
    path = "/v1/payroll/months/check",
    tag = "payroll",
    operation_id = "getPayrollMonthCheck",
    params(PayrollMonthQuery),
    responses(
        (status = 200, description = "Everyone whose salary would not be paid, or not rightly, with all reasons and where each is repaired. Needs payroll.run.read. Uses the calculation itself and keeps nothing, with or without a run; takes as long as a calculation. 404 unknown legal entity.", body = PayrollMonthCheck),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_payroll_month_check(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<PayrollMonthQuery>,
) -> Result<ApiJson<PayrollMonthCheck>, ApiError> {
    let caller = access::Caller {
        principal,
        access: state.access.as_ref(),
    };
    let module = module(&state);
    Ok(ApiJson(
        payroll::month::check(&module, &caller, query.legal_entity_id, &query.month).await?,
    ))
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct PayrollMonthOverviewQuery {
    /// `YYYY-MM`.
    #[param(pattern = r"^\d{4}-\d{2}$")]
    pub month: String,
    /// Only the pay groups of this legal entity.
    pub legal_entity_id: Option<Uuid>,
}

#[utoipa::path(
    get,
    path = "/v1/payroll/months/overview",
    tag = "payroll",
    operation_id = "getPayrollMonthOverview",
    params(PayrollMonthOverviewQuery),
    responses(
        (status = 200, description = "Every active pay group in one month, on one page (T-0278): its people, its run, how many people the last calculation left out, the step to do now and the earlier open month a new run would be refused with. With the six steps and whom each waits for, every month the group never ran, and how many salaries of the last calculation are in order (T-0280). Of every legal entity, or of one; an unknown legal entity has no groups. Calculates nothing. 400 `month` INVALID_FORMAT. Needs payroll.run.read.", body = PayrollMonthOverview),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_payroll_month_overview(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<PayrollMonthOverviewQuery>,
) -> Result<ApiJson<PayrollMonthOverview>, ApiError> {
    let caller = access::Caller {
        principal,
        access: state.access.as_ref(),
    };
    let module = module(&state);
    Ok(ApiJson(
        payroll::month_overview::overview(&module, &caller, query.legal_entity_id, &query.month)
            .await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/payroll/months/state",
    tag = "payroll",
    operation_id = "getPayrollMonthState",
    params(PayrollMonthQuery),
    responses(
        (status = 200, description = "The steps of the month, whom each waits for, and the next one. Needs payroll.run.read. Calculates nothing. 404 unknown legal entity.", body = PayrollMonthState),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_payroll_month_state(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<PayrollMonthQuery>,
) -> Result<ApiJson<PayrollMonthState>, ApiError> {
    let caller = access::Caller {
        principal,
        access: state.access.as_ref(),
    };
    let module = module(&state);
    Ok(ApiJson(
        payroll::month::state(&module, &caller, query.legal_entity_id, &query.month).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/payroll/runs/{run_id}/attendance",
    tag = "payroll",
    operation_id = "getPayrollRunAttendance",
    params(PayrollRunPath),
    responses(
        (status = 200, description = "Where the run takes attendance from, the state of its attendance sheet, and what the sheet pays by itself. Needs payroll.run.read. Reads the last calculation. 404 unknown run.", body = RunAttendance),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_payroll_run_attendance(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<PayrollRunPath>,
) -> Result<ApiJson<RunAttendance>, ApiError> {
    let caller = access::Caller {
        principal,
        access: state.access.as_ref(),
    };
    let module = module(&state);
    Ok(ApiJson(
        payroll::run_attendance::of_run(&module, &caller, path.run_id).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/payroll/runs/{run_id}/attendance/remind",
    tag = "payroll",
    operation_id = "remindPayrollRunAttendance",
    params(PayrollRunPath),
    responses(
        (status = 200, description = "Whoever can confirm the open attendance sheet of the run (`waits_for` of getPayrollRunAttendance) was told, except the caller (T-0278): ATTENDANCE_SHEET_REMINDER, or APPROVAL_REMINDER for a sheet its approval chain reviews. One notice each for a sheet. Needs payroll.run.manage. At most once a day (Saudi time) for a sheet, whoever presses and from whichever run: 409 `reminder` REMINDED_RECENTLY. 409 `sheet` SHEET_CONFIRMED; `sheet` SHEET_NOT_USED (the company does not pay from the confirmed sheet); `month` NOT_OVER (its days are not over, so nobody can confirm it yet); `reminder` NOBODY_TO_REMIND (nobody, or only the caller); `status` RUN_NOT_OPEN. 404 unknown run. Audited.", body = RunAttendanceReminder),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn remind_payroll_run_attendance(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayrollRunPath>,
) -> Result<ApiJson<RunAttendanceReminder>, ApiError> {
    let caller = access::Caller {
        principal,
        access: state.access.as_ref(),
    };
    let module = module(&state);
    Ok(ApiJson(
        payroll::run_attendance::remind(&module, &caller, &meta, path.run_id).await?,
    ))
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct PayrollEmployeeMonthsQuery {
    pub employee_id: Uuid,
    /// The first month, `YYYY-MM`.
    #[param(pattern = r"^\d{4}-\d{2}$")]
    pub from: String,
    /// The last month, `YYYY-MM`; at most 24 months in all.
    #[param(pattern = r"^\d{4}-\d{2}$")]
    pub to: String,
}

#[utoipa::path(
    get,
    path = "/v1/payroll/months/of-employee",
    tag = "payroll",
    operation_id = "getPayrollMonthsOfEmployee",
    description = "Which pay group pays an employee in each month, and in which run he is (T-0280). A month with a payslip is that of its run; any other month follows where he is placed. Calculates nothing.\nNeeds `payroll.run.read`; a payroll manager of a group sees the months his groups pay. 400 `from`, `to` INVALID_FORMAT, `to` BEFORE_FROM, TOO_LONG (more than 24 months). 404 unknown employee, also of another company.",
    params(PayrollEmployeeMonthsQuery),
    responses(
        (status = 200, description = "The months somebody pays him in, oldest first.", body = PayrollEmployeeMonths),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_payroll_months_of_employee(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<PayrollEmployeeMonthsQuery>,
) -> Result<ApiJson<PayrollEmployeeMonths>, ApiError> {
    let caller = access::Caller {
        principal,
        access: state.access.as_ref(),
    };
    let module = module(&state);
    Ok(ApiJson(
        payroll::employee_months::of_employee(
            &module,
            &caller,
            query.employee_id,
            (&query.from, &query.to),
        )
        .await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/payroll/runs/{run_id}/added-people",
    tag = "payroll",
    operation_id = "listPayrollRunAddedPeople",
    description = "Whom the next calculation of an open run pays and the last one did not (T-0280); for a run that was never calculated, who was added or placed in its group since it was opened. Calculates nothing.\nNeeds `payroll.run.read`, or a role in the run's pay group. 404 unknown run, also of another company.",
    params(PayrollRunPath),
    responses(
        (status = 200, description = "Who came since, by employee code.", body = PayrollRunAddedPeople),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_payroll_run_added_people(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<PayrollRunPath>,
) -> Result<ApiJson<PayrollRunAddedPeople>, ApiError> {
    let caller = access::Caller {
        principal,
        access: state.access.as_ref(),
    };
    let module = module(&state);
    Ok(ApiJson(
        payroll::run_added_people::of_run(&module, &caller, path.run_id).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/payroll/runs/{run_id}/activity",
    tag = "payroll",
    operation_id = "listPayrollRunActivity",
    description = "What was done with the run, by whom and when (T-0280), newest first: opened, calculated, sent, decided, locked, reopened, skipped, and the files that left. Changes of amounts are in the history of each person's entries.\nNeeds `payroll.run.read`, or a role in the run's pay group. A reason or comment is null with `reason_withheld` true for a reader who may not read it. 404 unknown run, also of another company.",
    params(PayrollRunPath),
    responses(
        (status = 200, description = "The activity log, newest first.", body = PayrollRunActivity),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_payroll_run_activity(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<PayrollRunPath>,
) -> Result<ApiJson<PayrollRunActivity>, ApiError> {
    let caller = access::Caller {
        principal,
        access: state.access.as_ref(),
    };
    let module = module(&state);
    Ok(ApiJson(
        payroll::run_activity::of_run(&module, &caller, path.run_id).await?,
    ))
}
