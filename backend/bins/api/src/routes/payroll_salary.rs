//! The salary of a person on a day, and its change from a date (T-0278 S0): `GET /v1/payroll/employees/{employee_id}/salary`
//! `POST /v1/payroll/employees/{employee_id}/salary-changes` and its `…/preview` (T-0280 S7); `GET /v1/payroll/runs/{run_id}/raises-without-past-pay`.
//! Thin HTTP layer over `payroll::salary`, `payroll::salary_preview` and `payroll::salary_kinds`.

use axum::extract::State;
use axum::http::StatusCode;
use kernel::CivilDate;
use payroll::salary::{self, EmployeeSalary, EmployeeSalaryChange, EmployeeSalaryChangeInput};
use payroll::salary_kinds::{self, RaiseWithoutPastPayList};
use payroll::salary_preview::{self, EmployeeSalaryChangePreview};
use serde::Deserialize;
use utoipa::IntoParams;

use crate::auth::{Authenticated, Meta};
use crate::error::{ApiError, ErrorResponse};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::routes::AppState;
use crate::routes::payroll::{PayrollEmployeePath, PayrollRunPath, module};

fn caller(state: &AppState, principal: access::Principal) -> access::Caller<'_> {
    access::Caller {
        principal,
        access: state.access.as_ref(),
    }
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct EmployeeSalaryQuery {
    /// The day; default today (Saudi time).
    pub on: Option<CivilDate>,
}

#[utoipa::path(
    get,
    path = "/v1/payroll/employees/{employee_id}/salary",
    tag = "payroll",
    operation_id = "getEmployeeSalary",
    params(PayrollEmployeePath, EmployeeSalaryQuery),
    responses(
        (status = 200, description = "What is paid to the person on that day: the three amounts of his contract and his recurring allowances, to fill the form of a salary change. `version` is for a change that starts on the same day. Needs people.employee.write and payroll.run.read (the whole company). 404 unknown person; 409 `effective_from` NO_CONTRACT, BEFORE_CONTRACT_START, CONTRACT_ENDED or AFTER_LAST_WORKING_DAY.", body = EmployeeSalary),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_employee_salary(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<PayrollEmployeePath>,
    ApiQuery(query): ApiQuery<EmployeeSalaryQuery>,
) -> Result<ApiJson<EmployeeSalary>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        salary::salary_on(&module(&state), &caller, path.employee_id, query.on).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/payroll/employees/{employee_id}/salary-changes",
    tag = "payroll",
    operation_id = "changeEmployeeSalary",
    params(PayrollEmployeePath),
    request_body = EmployeeSalaryChangeInput,
    responses(
        (status = 201, description = "The recorded change, the pay on its first day and the open runs to calculate again. Past months keep their amounts; the month of `effective_from` is paid whole by the new pay. Needs people.employee.write and payroll.run.read, and payroll.component.manage when a recurring allowance changes (the whole company). 400 `reason` LENGTH (3-300), the amounts NEGATIVE or OUT_OF_RANGE, `salary` NO_CHANGE, `allowances` MISSING (details `allowance:<id>`) or TOO_MANY, `allowances[i].id` NOT_PAID_THEN or DUPLICATE, `allowances[i].name_ar` REQUIRED, NOT_ALLOWED, INVALID_VALUE, RESERVED_NAME or ALREADY_PAID; 404 unknown person; 409 `employee_id` OWN_RECORD; 409 `effective_from` MONTH_CLOSED (detail `closed_month:<YYYY-MM>` with the status REVIEWED, APPROVED, LOCKED or SKIPPED), NO_CONTRACT, BEFORE_CONTRACT_START, CONTRACT_ENDED or AFTER_LAST_WORKING_DAY; 409 `expected_version` STALE_VERSION; 409 `keep_later_changes` LATER_PAY_EXISTS (details `later_pay:<date>` SALARY_CHANGE, CONTRACT or ALLOWANCE, each followed by the halalas a month it pays from then on, `later_pay:<date>:<part>` with part BASIC_SALARY, HOUSING_ALLOWANCE, OTHER_ALLOWANCES or ALLOWANCE:<code>); what was not entered for a later date of the same contract follows this one (`moved_later`); 409 `month` PAYROLL_BUSY (try again). Audited.", body = EmployeeSalaryChange),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn change_employee_salary(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayrollEmployeePath>,
    ApiJson(input): ApiJson<EmployeeSalaryChangeInput>,
) -> Result<(StatusCode, ApiJson<EmployeeSalaryChange>), ApiError> {
    let caller = caller(&state, principal);
    let changed = salary::change(&module(&state), &caller, &meta, path.employee_id, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(changed)))
}

#[utoipa::path(
    post,
    path = "/v1/payroll/employees/{employee_id}/salary-changes/preview",
    tag = "payroll",
    operation_id = "previewEmployeeSalaryChange",
    params(PayrollEmployeePath),
    request_body = EmployeeSalaryChangeInput,
    responses(
        (status = 200, description = "What a salary change would owe for months that are closed. Nothing is stored. Each month that a LOCKED run of his legal entity paid him in, from `effective_from` on, is worked out at the pay before and at the new pay, from the days and minutes its payslip counted; amounts that somebody typed, loans, penalties and the differences of other months do not move, and social insurance is not in the sum. Before is the pay that is recorded today, not what was paid; a month where the two differ has `paid_differs`. Overtime that was paid by hand is in `outside_run` of its month and in no sum, and HR pays it by hand. A change that starts in a LOCKED or SKIPPED month is saved with the `check` of this answer. Needs what the change needs, and refuses what it refuses, except that `reason` is not read; also 409 `effective_from` MONTH_CLOSED only for a month that is REVIEWED or APPROVED, TOO_MANY_CLOSED_MONTHS (more than 12), LAST_MONTH_CLOSED (he left, and his last month is closed), FORMULA_STOPPED or NOT_IN_RUN (with `closed_month:<YYYY-MM>`), and 409 `salary` LOWERED_IN_CLOSED_MONTH (with `closed_month:<YYYY-MM>` for each month that would be paid less).", body = EmployeeSalaryChangePreview),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn preview_employee_salary_change(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<PayrollEmployeePath>,
    ApiJson(input): ApiJson<EmployeeSalaryChangeInput>,
) -> Result<ApiJson<EmployeeSalaryChangePreview>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        salary_preview::preview(&module(&state), &caller, path.employee_id, &input).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/payroll/runs/{run_id}/raises-without-past-pay",
    tag = "payroll",
    operation_id = "listRaisesWithoutPastPay",
    params(PayrollRunPath),
    responses(
        (status = 200, description = "The raises that this run pays first and whose closed months before are not paid, with the reason.", body = RaiseWithoutPastPayList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_raises_without_past_pay(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<PayrollRunPath>,
) -> Result<ApiJson<RaiseWithoutPastPayList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        salary_kinds::list(&module(&state), &caller, path.run_id).await?,
    ))
}
