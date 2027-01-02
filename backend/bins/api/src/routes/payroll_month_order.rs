//! Months close in order (T-0244 slice 5): `/v1/payroll/runs/{run_id}/skip` and `…/unskip`, and what a skip gives
//! back (`…/skip-items`, `…/skip-items/{item_id}/close`, migration 0105). Thin HTTP layer over
//! `payroll::month_order` and `payroll::skip_items`; the refusal of a new run while an earlier month is open lives
//! in `payroll::runs::create` (`POST /v1/payroll/runs`, 409 `month` PREVIOUS_UNCLOSED).

use axum::extract::State;
use payroll::month_order::{self, PayrollRunSkipInput};
use payroll::runs::PayrollRun;
use payroll::skip_items::{
    self, PayrollRunSkipResult, PayrollSkipItem, PayrollSkipItemCloseInput, PayrollSkipItems,
};
use serde::Deserialize;
use utoipa::IntoParams;
use uuid::Uuid;

use crate::auth::{Authenticated, Meta};
use crate::error::{ApiError, ErrorResponse};
use crate::extract::{ApiJson, ApiPath};
use crate::routes::AppState;
use crate::routes::payroll::{PayrollRunPath, module};

fn caller(state: &AppState, principal: access::Principal) -> access::Caller<'_> {
    access::Caller {
        principal,
        access: state.access.as_ref(),
    }
}

#[utoipa::path(
    post,
    path = "/v1/payroll/runs/{run_id}/skip",
    tag = "payroll",
    operation_id = "skipPayrollRun",
    params(PayrollRunPath),
    request_body = PayrollRunSkipInput,
    responses(
        (status = 200, description = "The run, SKIPPED with `skipped_at` and `skip_reason`: no salary run for this month, and what it gave back (`released`). The month is calculated first: when people have a wage due, the skip needs `wages_paid_outside: true` (this system never pays a skipped month later). What the calculation held (loan installments, penalties, unpaid suspension days, refunds, custody charges, attendance differences) is free again and its payslips are gone; `released` lists the items, which HR may close with `.../skip-items/{item_id}/close` before the next run, and says that the skipped month's wage is not added to the next run. Each loan of the legal entity's people with an installment due in this month moves that one to a month added at the end of the loan and keeps every other, so the next month deducts only its own installment (each moved loan gets a new schedule version and its employee is told); a loan with nothing due this month is untouched, so skipping the same month again never moves a schedule twice. The next month's run can then be created. Needs payroll.run.manage. 400 `reason` LENGTH (10-300 characters); 404 unknown run; 409 `status` RUN_NOT_OPEN (sent, approved, locked or skipped already) or WAS_SENT (it was sent for approval before); 409 `run` HAS_ENTRIES (delete its entries first); 409 `month` LATER_RUN_EXISTS (the legal entity has a run of a later month); 409 `wages_paid_outside` WAGES_DUE_CONFIRM (detail `wages_due_count:<n>`: confirm that the wages were paid outside this system). Audited with the reason, the confirmation and the counts, no amount.", body = PayrollRunSkipResult),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn skip_payroll_run(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayrollRunPath>,
    ApiJson(input): ApiJson<PayrollRunSkipInput>,
) -> Result<ApiJson<PayrollRunSkipResult>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        month_order::skip(&module(&state), &caller, &meta, path.run_id, &input).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/payroll/runs/{run_id}/unskip",
    tag = "payroll",
    operation_id = "unskipPayrollRun",
    params(PayrollRunPath),
    responses(
        (status = 200, description = "The run, DRAFT again (the skip is taken back). Loan installments moved by the skip stay in the month added at the end of the loan until the loan's own skip is taken back (`undoSkippedLoanMonth`). Needs payroll.run.manage. 404 unknown run; 409 `status` NOT_SKIPPED; 409 `month` LATER_RUN_EXISTS (the legal entity has a run of a later month). Audited.", body = PayrollRun),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn unskip_payroll_run(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayrollRunPath>,
) -> Result<ApiJson<PayrollRun>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        month_order::unskip(&module(&state), &caller, &meta, path.run_id).await?,
    ))
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct PayrollSkipItemPath {
    pub run_id: Uuid,
    pub item_id: Uuid,
}

#[utoipa::path(
    get,
    path = "/v1/payroll/runs/{run_id}/skip-items",
    tag = "payroll",
    operation_id = "getPayrollRunSkipItems",
    params(PayrollRunPath),
    responses(
        (status = 200, description = "What skipping this month gives back to waiting. An open run is calculated and rolled back (nothing changes): `wages_due_count` says how many people have a wage due, and the items have no `id` yet. A SKIPPED run lists what its skip stored, with how HR closed each. Needs payroll.run.manage. 404 unknown run; 409 `status` RUN_NOT_OPEN (sent, approved or locked).", body = PayrollSkipItems),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_payroll_run_skip_items(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<PayrollRunPath>,
) -> Result<ApiJson<PayrollSkipItems>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        skip_items::preview(&module(&state), &caller, path.run_id).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/payroll/runs/{run_id}/skip-items/{item_id}/close",
    tag = "payroll",
    operation_id = "closePayrollSkipItem",
    params(PayrollSkipItemPath),
    request_body = PayrollSkipItemCloseInput,
    responses(
        (status = 200, description = "The item, closed once: SETTLED_OUTSIDE (the skipped month's share was taken outside this system; it counts as deducted and is never taken again) or CANCELLED (the company gives up what is left: a penalty is waived, a custody charge WAIVED and the employee told). A calculated run that held it gives it up and asks for a new calculation. Only a PENALTY, SUSPENSION or CUSTODY_CHARGE of the skip in force. Needs payroll.run.manage. 400 `reason` LENGTH (10-300 characters); 404 unknown run or item; 409 `status` NOT_SKIPPED; 409 `outcome` CLOSED_ALREADY; 409 `kind` NO_ACTION (a moved loan installment, or an attendance difference: settle it outside on its sheet); 409 `item` NOT_WAITING (a run deducted of it since, or it was closed elsewhere), IN_RUN (a run that was sent holds it; detail `run_month:<YYYY-MM>`), OBJECTION_OPEN (SETTLED_OUTSIDE while his objection waits), PAYROLL_BUSY (try again); for a loan installment INSTALLMENT_DEDUCTED (a run deducted it), INSTALLMENT_SETTLED (recorded as paid already), INSTALLMENT_FORGIVEN (the company forgave it), INSTALLMENT_CHANGED (its amount changed: record the skipped amount as an early payment on the loan), LOAN_REPLANNED (a new plan replaced it: the same, if not recorded yet), LOAN_NOT_ACTIVE, SKIP_UNDONE. Audited, no amount.", body = PayrollSkipItem),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn close_payroll_skip_item(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayrollSkipItemPath>,
    ApiJson(input): ApiJson<PayrollSkipItemCloseInput>,
) -> Result<ApiJson<PayrollSkipItem>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        skip_items::close(
            &module(&state),
            &caller,
            &meta,
            path.run_id,
            path.item_id,
            &input,
        )
        .await?,
    ))
}
