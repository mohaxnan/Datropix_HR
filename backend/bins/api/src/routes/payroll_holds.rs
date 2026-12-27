//! Who a calculated run leaves out, and a salary held on a court order (T-0244 slice 7): `/v1/payroll/runs/{run_id}/exclusions`
//! and `/v1/payroll/employees/{employee_id}/salary-holds`. Thin HTTP layer over `payroll::exclusions` and
//! `payroll::holds`; nothing here sends money.

use axum::extract::State;
use axum::http::StatusCode;
use payroll::exclusions::{self, PayrollRunExclusions};
use payroll::holds::{
    self, SalaryHold, SalaryHoldInput, SalaryHoldList, SalaryHoldRelease, SalaryHoldReleaseInput,
    SalaryHoldReleaseMode, SalaryHoldReleasePreview,
};
use serde::Deserialize;
use utoipa::IntoParams;
use uuid::Uuid;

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
#[into_params(parameter_in = Path)]
pub struct SalaryHoldPath {
    pub employee_id: Uuid,
    pub hold_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct SalaryHoldPreviewQuery {
    /// STOP (the hold only stops) or GIVE_BACK (the court order was cancelled: what locked months kept comes back).
    #[param(inline)]
    pub mode: SalaryHoldReleaseMode,
}

#[utoipa::path(
    get,
    path = "/v1/payroll/runs/{run_id}/exclusions",
    tag = "payroll",
    operation_id = "listPayrollRunExclusions",
    params(PayrollRunPath),
    responses(
        (status = 200, description = "Who the calculated run does not pay, grouped by reason with counts, as the calculation stored it (T-0244): SALARY_HELD (a court hold kept the whole net), NO_CONTRACT, CONTRACT_ENDED, NET_ZERO, NET_NEGATIVE. Each of them still has his payslip; `total` is the summary's `counts.left_out`. Needs payroll.run.read. 404 unknown run; 409 `status` NOT_CALCULATED for a DRAFT run.", body = PayrollRunExclusions),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_payroll_run_exclusions(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<PayrollRunPath>,
) -> Result<ApiJson<PayrollRunExclusions>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        exclusions::of_run(&module(&state), &caller, path.run_id).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/payroll/employees/{employee_id}/salary-holds",
    tag = "payroll",
    operation_id = "listSalaryHolds",
    params(PayrollEmployeePath),
    responses(
        (status = 200, description = "The salary holds of an employee, the newest first; at most one is open. Needs payroll.run.read. 404 unknown employee.", body = SalaryHoldList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_salary_holds(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<PayrollEmployeePath>,
) -> Result<ApiJson<SalaryHoldList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        holds::list(&module(&state), &caller, path.employee_id).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/payroll/employees/{employee_id}/salary-holds",
    tag = "payroll",
    operation_id = "createSalaryHold",
    params(PayrollEmployeePath),
    request_body = SalaryHoldInput,
    responses(
        (status = 201, description = "The hold, on a court order only (`reason_code` COURT_ORDER with the reference of the court document: a wage is never held by the company's own choice), with what the document orders: `share_bp` of the wage due or `month_amount` a month, exactly one. From `from_month` on, every run that is calculated keeps back only that part, as a SALARY_HELD deduction line within the half of the wage due (Art. 93; more only with a court decision) and within the cap of `debt_kind` (NAFAQA half, OTHER a third of the wage), and pays the rest; SALARY_HOLD_LIMITED on the payslip when less than ordered fits. Open runs of those months are marked for a new calculation. Needs payroll.run.manage. 400 `from_month` INVALID_FORMAT, `document_reference` REQUIRED / TOO_LONG, `share_bp` OUT_OF_RANGE, `month_amount` ONE_OF_TWO / OUT_OF_RANGE, `reason` LENGTH; 404 unknown employee; 403 `employee_id` OWN_PAYSLIP; 409 `employee_id` ALREADY_HELD, `from_month` MONTH_SENT (that run or a later one was sent for approval or locked). Audited without the reason.", body = SalaryHold),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_salary_hold(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayrollEmployeePath>,
    ApiJson(input): ApiJson<SalaryHoldInput>,
) -> Result<(StatusCode, ApiJson<SalaryHold>), ApiError> {
    let caller = caller(&state, principal);
    let module = module(&state);
    let created = holds::hold(&module, &caller, &meta, path.employee_id, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(created)))
}

#[utoipa::path(
    post,
    path = "/v1/payroll/employees/{employee_id}/salary-holds/{hold_id}/release",
    tag = "payroll",
    operation_id = "releaseSalaryHold",
    params(SalaryHoldPath),
    request_body = SalaryHoldReleaseInput,
    responses(
        (status = 200, description = "Releases the hold for good: open runs of held months are marked for a new calculation (`recalculate`). What sent or locked months kept stays for the court or the creditor, and those months keep the hold when calculated again (`to_month` = the last sent month). Only with `give_back` (the court order was cancelled or annulled; `cancel_reference` of that document) does what each LOCKED month kept become a payslip correction of that month that the next run covering him pays, once (`given_back`, empty otherwise). Needs payroll.run.manage. 400 `reason` LENGTH, `cancel_reference` REQUIRED / NOT_ALLOWED / TOO_LONG; 404 unknown hold of this employee; 403 `employee_id` OWN_PAYSLIP; 409 `status` ALREADY_RELEASED, with `give_back` also HELD_RUN_SENT (a held month was sent for approval and is not locked yet) and TOO_MANY_CORRECTIONS. Audited without the reason.", body = SalaryHoldRelease),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn release_salary_hold(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<SalaryHoldPath>,
    ApiJson(input): ApiJson<SalaryHoldReleaseInput>,
) -> Result<ApiJson<SalaryHoldRelease>, ApiError> {
    let caller = caller(&state, principal);
    let module = module(&state);
    Ok(ApiJson(
        holds::release(
            &module,
            &caller,
            &meta,
            path.employee_id,
            path.hold_id,
            &input,
        )
        .await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/payroll/employees/{employee_id}/salary-holds/{hold_id}/release-preview",
    tag = "payroll",
    operation_id = "previewSalaryHoldRelease",
    params(SalaryHoldPath, SalaryHoldPreviewQuery),
    responses(
        (status = 200, description = "What releasing the hold now with `mode` would do, by the release's own rule; read only (nothing is locked, marked, written or audited). STOP: `to_month` = the last month in which a run that pays him (his pay group's run, or one with his payslip) was sent, approved or locked (those months keep the hold, `kept`), `stops_from` the month after it, `recalculate` the open runs after it. GIVE_BACK: `given_back` = the LOCKED months whose kept part becomes a correction, `given_back_total` what the next run covering him pays (`paid_in`, null when no open run follows yet), `recalculate` the open runs, `blocked_by` the month that makes the release refuse now, with its 409 `code`: a sent month that is not locked yet (HELD_RUN_SENT) first, else a locked month whose payslip cannot take another correction (TOO_MANY_CORRECTIONS). Needs payroll.run.manage. 400 `mode` invalid; 404 unknown hold of this employee; 403 `employee_id` OWN_PAYSLIP; 409 `status` ALREADY_RELEASED.", body = SalaryHoldReleasePreview),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn preview_salary_hold_release(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<SalaryHoldPath>,
    ApiQuery(query): ApiQuery<SalaryHoldPreviewQuery>,
) -> Result<ApiJson<SalaryHoldReleasePreview>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        holds::release_preview(
            &module(&state),
            &caller,
            path.employee_id,
            path.hold_id,
            query.mode,
        )
        .await?,
    ))
}
