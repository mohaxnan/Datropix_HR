//! `/v1/loans/*`: loans and salary advances (T-0122) and their whole life after approval (T-0154:
//! preview, summary, payment record, postpone, skip a month, change one month's amount, reschedule, early payment, cancel, change requests,
//! timeline, statement PDF). Thin HTTP layer: every rule (permission first, scope on the employee,
//! never one's own loan, the approvals request in the same transaction, audit) lives in the
//! `loans` crate. The approval decision itself goes through `/v1/approvals/requests/{id}`;
//! installments are deducted by payroll runs. Every endpoint needs an authenticated caller.

use std::sync::Arc;

use access::Caller;
use axum::extract::State;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use kernel::{PageRequest, SystemClock};
use loans::Loans;
use loans::additions::{self, LoanAdditionInput};
use loans::changes::{
    CloseLoanChangeInput, LoanChangeInput, LoanChangeRequest, LoanChangeRequestList,
    WithdrawLoanChangeInput,
};
use loans::consent::LoanMissingConsentList;
use loans::consent_answer::{self, LoanConsentInput, LoanConsentQuestion};
use loans::forgive::{self, ForgiveInput, LoanForgiving};
use loans::lifecycle::{
    CancelLoanInput, CorrectDisbursementInput, DisburseInput, PostponeInput, RescheduleInput,
    ReschedulePlanInput, ReschedulePreview, SettleInput,
};
use loans::loans::{
    EarlySettlement, Loan, LoanFilter, LoanInput, LoanKind, LoanPage, LoanStage, LoanStatus,
    LoanSummary, parse_month,
};
use loans::month_changes::{
    self, ChangeLoanMonthAmountInput, SkipLoanMonthInput, UndoLoanSkipInput,
};
use loans::policy::LoanPreview;
use loans::run_payout::{self, LoanPayoutWayInput};
use loans::settlements::{self, LoanSettlements};
use loans::statement::StatementLanguage;
use loans::timeline::LoanTimeline;
use serde::Deserialize;
use utoipa::IntoParams;
use uuid::Uuid;

use crate::auth::{Authenticated, Meta};
use crate::error::{ApiError, ErrorResponse};
use crate::extract::{ApiJson, ApiPath, ApiQuery, OptionalApiJson};
use crate::routes::AppState;
use crate::routes::letters::PdfDocument;

fn caller(state: &AppState, principal: access::Principal) -> Caller<'_> {
    Caller {
        principal,
        access: state.access.as_ref(),
    }
}

/// The module with payroll's locked months (T-0154: a schedule change never lands in one).
pub(crate) fn module(state: &AppState) -> Loans {
    Loans::new(state.database.clone(), Arc::new(SystemClock))
        .with_payroll_months(Arc::new(payroll::time_locks::LockedMonths))
        .with_leavers(Arc::new(eos::leavers::KnownLeavers))
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct LoanPath {
    pub loan_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct LoanSkipPath {
    pub loan_id: Uuid,
    pub skip_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct LoanChangePath {
    pub loan_id: Uuid,
    pub request_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct LoanQuery {
    /// One employee's loans (needs read on him); omit for the whole company (scope ALL).
    pub employee_id: Option<Uuid>,
    #[param(inline)]
    pub status: Option<LoanStatus>,
    #[param(inline)]
    pub stage: Option<LoanStage>,
    #[param(inline)]
    pub kind: Option<LoanKind>,
    /// Loans of this type (`/v1/loan-types`).
    pub loan_type_id: Option<Uuid>,
    /// Loans of employees of this legal entity.
    pub legal_entity_id: Option<Uuid>,
    /// Loans of employees of this organisation unit.
    pub org_unit_id: Option<Uuid>,
    /// `YYYY-MM`: loans whose first installment falls in this month.
    pub first_month: Option<String>,
    /// Page size, 1–200 (default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page; omit for the first page.
    pub cursor: Option<String>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct LoanSummaryQuery {
    /// One employee's loans (needs read on him); omit for the whole company (scope ALL).
    pub employee_id: Option<Uuid>,
    #[param(inline)]
    pub stage: Option<LoanStage>,
    #[param(inline)]
    pub kind: Option<LoanKind>,
    /// Loans of this type (`/v1/loan-types`).
    pub loan_type_id: Option<Uuid>,
    /// Loans of employees of this legal entity.
    pub legal_entity_id: Option<Uuid>,
    /// Loans of employees of this organisation unit.
    pub org_unit_id: Option<Uuid>,
    /// `YYYY-MM`: loans whose first installment falls in this month.
    pub first_month: Option<String>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct StatementQuery {
    /// The PDF language (default `AR`).
    #[param(inline)]
    pub language: Option<StatementLanguage>,
}

fn first_month(value: Option<&str>) -> Result<Option<chrono::NaiveDate>, ApiError> {
    value
        .map(|m| {
            parse_month(m).ok_or_else(|| {
                ApiError(kernel::AppError::validation(vec![kernel::FieldError {
                    field: "first_month".to_owned(),
                    code: "INVALID_FORMAT".to_owned(),
                }]))
            })
        })
        .transpose()
}

#[utoipa::path(
    get,
    path = "/v1/loans",
    tag = "loans",
    operation_id = "listLoans",
    params(LoanQuery),
    responses(
        (status = 200, description = "Loans and advances with their schedule and balance, newest first.", body = LoanPage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_loans(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<LoanQuery>,
) -> Result<ApiJson<LoanPage>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let filter = LoanFilter {
        employee_id: query.employee_id,
        status: query.status,
        stage: query.stage,
        kind: query.kind,
        loan_type_id: query.loan_type_id,
        legal_entity_id: query.legal_entity_id,
        org_unit_id: query.org_unit_id,
        first_month: first_month(query.first_month.as_deref())?,
    };
    let caller = caller(&state, principal);
    Ok(ApiJson(
        loans::loans::list(&module(&state), &caller, filter, &page).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/loans/summary",
    tag = "loans",
    operation_id = "getLoanSummary",
    params(LoanSummaryQuery),
    responses(
        (status = 200, description = "Totals over EVERY loan matching the filters (not one page), same permission as the list.", body = LoanSummary),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_loan_summary(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<LoanSummaryQuery>,
) -> Result<ApiJson<LoanSummary>, ApiError> {
    let filter = LoanFilter {
        employee_id: query.employee_id,
        status: None,
        stage: query.stage,
        kind: query.kind,
        loan_type_id: query.loan_type_id,
        legal_entity_id: query.legal_entity_id,
        org_unit_id: query.org_unit_id,
        first_month: first_month(query.first_month.as_deref())?,
    };
    let caller = caller(&state, principal);
    Ok(ApiJson(
        loans::loans::summary(&module(&state), &caller, filter).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/loans/missing-consent",
    tag = "loans",
    operation_id = "listLoansMissingConsent",
    responses(
        (status = 200, description = "Every approved loan that, with the employee's other running loans, takes more of his wage in a month than the limit (the company's, at most 10 %) and has neither his own consent nor a signed paper. Reads only: a running loan goes on, a paper on it or a lower schedule takes it off the list. Needs `loans.loan.read` for the whole company.", body = LoanMissingConsentList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_loans_missing_consent(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<LoanMissingConsentList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        loans::consent::missing(&module(&state), &caller).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/loans",
    tag = "loans",
    operation_id = "requestLoan",
    request_body = LoanInput,
    responses(
        (status = 201, description = "The PENDING loan with its planned schedule; the approvals request is created in the same transaction.", body = Loan),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn request_loan(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<LoanInput>,
) -> Result<(StatusCode, ApiJson<Loan>), ApiError> {
    let caller = caller(&state, principal);
    let created = loans::loans::request(&module(&state), &caller, &meta, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(created)))
}

#[utoipa::path(
    post,
    path = "/v1/loans/preview",
    tag = "loans",
    operation_id = "previewLoan",
    request_body = LoanInput,
    responses(
        (status = 200, description = "Eligibility lines (company loan policy, T-0154) and the schedule the request would get, with the employee's other open loans. Nothing is written. Same permissions as a request.", body = LoanPreview),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn preview_loan(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiJson(input): ApiJson<LoanInput>,
) -> Result<ApiJson<LoanPreview>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        loans::loans::preview(&module(&state), &caller, &input).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/loans/{loan_id}",
    tag = "loans",
    operation_id = "getLoan",
    params(LoanPath),
    responses(
        (status = 200, description = "The loan with its schedule, repaid and outstanding amounts.", body = Loan),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_loan(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<LoanPath>,
) -> Result<ApiJson<Loan>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        loans::loans::get(&module(&state), &caller, path.loan_id).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/loans/{loan_id}/settle",
    tag = "loans",
    operation_id = "settleLoanEarly",
    params(LoanPath),
    request_body = Option<SettleInput>,
    responses(
        (status = 200, description = "Early settlement (needs `loans.loan.manage`, never one's own loan, only a paid-out loan): without a body the installments no payroll run holds are settled as before; with a body the payment (date, method, reference) is recorded and a partial amount settles the last installments first or lowers the remaining ones. While an approved SETTLE request of the loan waits for its payment, only a payment with its `change_request_id` is taken (409 `change_request_id` APPROVED_REQUEST_OPEN). The new plan of a partial amount goes round months whose payroll run was sent, approved, locked or skipped; 409 `month` MONTH_CLOSED when the amount would also take what a run that is sent and not locked yet left for later (record it once that run is locked or comes back), 409 `month` PAYROLL_BUSY (try again). The loan is COMPLETED (EARLY_SETTLEMENT) when nothing is left. Audited.", body = EarlySettlement),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn settle_loan_early(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<LoanPath>,
    OptionalApiJson(input): OptionalApiJson<SettleInput>,
) -> Result<ApiJson<EarlySettlement>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        loans::lifecycle::settle(
            &module(&state),
            &caller,
            &meta,
            path.loan_id,
            input.as_ref(),
        )
        .await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/loans/{loan_id}/disburse",
    tag = "loans",
    operation_id = "disburseLoan",
    params(LoanPath),
    request_body = DisburseInput,
    responses(
        (status = 200, description = "Records that the approved loan was paid to the employee OUTSIDE the system (no money moves). Needs `loans.loan.disburse` on the employee; never on one's own loan. Once only (409 ALREADY_DISBURSED). 409 `status` PAID_IN_RUN when the loan is paid with the payroll run (`payout_way` IN_RUN). 409 `consent` CONSENT_REQUIRED while the loan needs the employee's consent and has none (`consent_check`). Installments whose month passed shift by whole months; payroll deducts only paid-out loans. Audited, event `loan.disbursed`, notice LOAN_DISBURSED.", body = Loan),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn disburse_loan(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<LoanPath>,
    ApiJson(input): ApiJson<DisburseInput>,
) -> Result<ApiJson<Loan>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        loans::lifecycle::disburse(&module(&state), &caller, &meta, path.loan_id, &input).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/loans/{loan_id}/disbursement/corrections",
    tag = "loans",
    operation_id = "correctLoanDisbursement",
    params(LoanPath),
    request_body = CorrectDisbursementInput,
    responses(
        (status = 200, description = "Corrects the date, method or reference of a recorded payout, with a reason. Needs `loans.loan.disburse` on the employee; never on one's own loan. The first entry stays in `disbursement.first_entry`; neither the amount nor the schedule changes. 409 NOT_DISBURSED / STALE / PAID_IN_RUN (paid with the salary: undo that payment instead); 400 as for the payout, or NOTHING_CHANGED. Audited; the employee is not notified.", body = Loan),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn correct_loan_disbursement(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<LoanPath>,
    ApiJson(input): ApiJson<CorrectDisbursementInput>,
) -> Result<ApiJson<Loan>, ApiError> {
    let caller = caller(&state, principal);
    let module = module(&state);
    let corrected =
        loans::lifecycle::correct_disbursement(&module, &caller, &meta, path.loan_id, &input)
            .await?;
    Ok(ApiJson(corrected))
}

#[utoipa::path(
    post,
    path = "/v1/loans/{loan_id}/payout-way",
    tag = "loans",
    operation_id = "changeLoanPayoutWay",
    params(LoanPath),
    request_body = LoanPayoutWayInput,
    responses(
        (status = 200, description = "The loan with the way it is paid out (T-0279): IN_RUN = with the employee's next payroll run, as an addition on that payslip; OUTSIDE = by hand, recorded with disburseLoan. Until it is paid. Needs `loans.loan.disburse` or `loans.loan.manage` on the employee; never one's own loan. The way it has already with the same `payout_due_on` changes nothing. A run that is only calculated lets the loan go and asks for a new calculation. 400 `payout_way` NOT_ALLOWED (the type does not allow it; OUTSIDE is always allowed for an employee who is known to leave); 409 `status` NOT_AWAITING_PAYOUT / IN_PAYROLL (a run that was sent, approved or locked pays it) / BANK_FILE_EXPORTED (that run was reopened after its bank file was exported, so the bank may have paid it), `month` PAYROLL_BUSY (try again). Confirming an exit case of the employee or sending his settlement sets the way to OUTSIDE; while he leaves, no run pays a loan out. Audited.", body = Loan),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn change_loan_payout_way(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<LoanPath>,
    ApiJson(input): ApiJson<LoanPayoutWayInput>,
) -> Result<ApiJson<Loan>, ApiError> {
    let (caller, module) = (caller(&state, principal), module(&state));
    Ok(ApiJson(
        run_payout::set_way(&module, &caller, &meta, path.loan_id, input).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/loans/{loan_id}/postpone",
    tag = "loans",
    operation_id = "postponeLoanInstallments",
    params(LoanPath),
    request_body = PostponeInput,
    responses(
        (status = 200, description = "Moves free SCHEDULED installments to the months after the last one (balance unchanged). Needs `loans.loan.manage`; never one's own loan. Months whose payroll run was sent, approved, locked or skipped are passed over. 409 IN_PAYROLL / POSTPONE_LIMIT / AFTER_EXIT / STALE, `month` MONTH_CLOSED (a run that is sent and not locked yet left the installment for later) / PAYROLL_BUSY. Audited.", body = Loan),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn postpone_loan_installments(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<LoanPath>,
    ApiJson(input): ApiJson<PostponeInput>,
) -> Result<ApiJson<Loan>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        loans::lifecycle::postpone(&module(&state), &caller, &meta, path.loan_id, &input).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/loans/{loan_id}/skipped-months",
    tag = "loans",
    operation_id = "skipLoanMonth",
    params(LoanPath),
    request_body = SkipLoanMonthInput,
    responses(
        (status = 200, description = "The loan after one open month was skipped (T-0279): the month reads 0 in `skipped_months` and an installment of exactly its amount comes after the last month; every other month stays. No yearly limit. Needs `loans.loan.manage`. Never one's own loan. A run that is only calculated lets the installment go and asks for a new calculation; what a run that was sent, approved or locked holds is refused. 409 `installment_seq` NOT_OPEN / IN_PAYROLL / AFTER_EXIT, `month` MONTH_CLOSED (a sent, approved, locked or skipped run of the month, or of the added one) / PAYROLL_BUSY (try again), `consent` CONSENT_REQUIRED, `schedule_version` STALE. Audited.", body = Loan),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn skip_loan_month(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<LoanPath>,
    ApiJson(input): ApiJson<SkipLoanMonthInput>,
) -> Result<ApiJson<Loan>, ApiError> {
    let (caller, module) = (caller(&state, principal), module(&state));
    Ok(ApiJson(
        month_changes::skip_month(&module, &caller, &meta, path.loan_id, &input).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/loans/{loan_id}/skipped-months/{skip_id}/undo",
    tag = "loans",
    operation_id = "undoSkippedLoanMonth",
    params(LoanSkipPath),
    request_body = UndoLoanSkipInput,
    responses(
        (status = 200, description = "The loan after a skip was taken back: the month gets its installment again, the month added for it goes and the added months after it move one month earlier. Also for a postponement (a counted one gives its yearly count back) and for a payroll month the company skipped and opened again. Needs `loans.loan.manage`. Never one's own loan. A run that is only calculated lets the installment go and asks for a new calculation; what a run that was sent, approved or locked holds is refused. 404 unknown skip; 409 `skip_id` ALREADY_UNDONE / UNDO_LATER_FIRST (a later added month was skipped too) / UNDO_TOO_LATE (the added month was deducted, settled or rescheduled), `month` MONTH_CLOSED / MONTH_PASSED (the month will not run any more) / MONTH_HAS_INSTALLMENT / PAYROLL_BUSY, `installment_seq` IN_PAYROLL, `consent` CONSENT_REQUIRED, `schedule_version` STALE. Audited.", body = Loan),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn undo_skipped_loan_month(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<LoanSkipPath>,
    ApiJson(input): ApiJson<UndoLoanSkipInput>,
) -> Result<ApiJson<Loan>, ApiError> {
    let (caller, module) = (caller(&state, principal), module(&state));
    Ok(ApiJson(
        month_changes::undo_skip(&module, &caller, &meta, path.loan_id, path.skip_id, &input)
            .await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/loans/{loan_id}/change-amount",
    tag = "loans",
    operation_id = "changeLoanMonthAmount",
    params(LoanPath),
    request_body = ChangeLoanMonthAmountInput,
    responses(
        (status = 200, description = "The loan after the amount of one open month changed: only that month and the last open installment change, which takes the difference, so the sum stays the principal. Needs `loans.loan.manage`. Never one's own loan. A run that is only calculated lets the installment go and asks for a new calculation; what a run that was sent, approved or locked holds is refused. 400 `amount` ZERO_IS_SKIP / NOTHING_CHANGED / ABOVE_BALANCE / OUT_OF_RANGE; 409 `installment_seq` MONTH_SKIPPED (undo the skip first) / LAST_INSTALLMENT (nothing after it can take the difference) / NOT_OPEN / IN_PAYROLL, `amount` LAST_INSTALLMENT_TOO_SMALL, `month` MONTH_CLOSED / PAYROLL_BUSY, `consent` CONSENT_REQUIRED, `schedule_version` STALE. Audited.", body = Loan),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn change_loan_month_amount(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<LoanPath>,
    ApiJson(input): ApiJson<ChangeLoanMonthAmountInput>,
) -> Result<ApiJson<Loan>, ApiError> {
    let (caller, module) = (caller(&state, principal), module(&state));
    Ok(ApiJson(
        month_changes::change_amount(&module, &caller, &meta, path.loan_id, &input).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/loans/{loan_id}/reschedule",
    tag = "loans",
    operation_id = "rescheduleLoan",
    params(LoanPath),
    request_body = RescheduleInput,
    responses(
        (status = 200, description = "Cancels the free installments (RESCHEDULED) and appends a new schedule version for the same free balance; principal and repaid unchanged. The plan goes round months whose payroll run was sent, approved, locked or skipped; 400 `from_month` LOCKED_MONTH when it would start in one, 409 `month` PAYROLL_BUSY (try again). Needs `loans.loan.manage`; never one's own loan. Audited.", body = Loan),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn reschedule_loan(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<LoanPath>,
    ApiJson(input): ApiJson<RescheduleInput>,
) -> Result<ApiJson<Loan>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        loans::lifecycle::reschedule(&module(&state), &caller, &meta, path.loan_id, &input).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/loans/{loan_id}/reschedule/preview",
    tag = "loans",
    operation_id = "previewLoanReschedule",
    params(LoanPath),
    request_body = ReschedulePlanInput,
    responses(
        (status = 200, description = "The free installments before and the new plan after (round closed payroll months, as it would be saved), with the policy checks. Nothing is written. Needs `loans.loan.read` on the employee.", body = ReschedulePreview),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn preview_loan_reschedule(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<LoanPath>,
    ApiJson(input): ApiJson<ReschedulePlanInput>,
) -> Result<ApiJson<ReschedulePreview>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        loans::lifecycle::preview_reschedule(&module(&state), &caller, path.loan_id, &input)
            .await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/loans/{loan_id}/cancel",
    tag = "loans",
    operation_id = "cancelLoan",
    params(LoanPath),
    request_body = CancelLoanInput,
    responses(
        (status = 200, description = "Cancels an approved loan that was NOT paid out yet (stage AWAITING_PAYOUT); its installments become CANCELLED. Needs `loans.loan.manage`; never one's own loan. Audited.", body = Loan),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn cancel_loan(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<LoanPath>,
    ApiJson(input): ApiJson<CancelLoanInput>,
) -> Result<ApiJson<Loan>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        loans::lifecycle::cancel(&module(&state), &caller, &meta, path.loan_id, &input).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/loans/{loan_id}/consent",
    tag = "loans",
    operation_id = "getLoanConsent",
    params(LoanPath),
    responses(
        (status = 200, description = "The figures the employee is asked to agree to, whether his consent is missing, and his answers so far. `can_answer` is true only for the employee himself. Needs `loans.loan.read` on the employee, or to decide (or to have decided) the loan's approval request at a step of any kind. 404 for an unknown loan and one out of the reader's reach. What it shows depends only on the reader's own rights, never on his step: the monthly wage, `together` and the amounts of his other loans only for the employee himself and a reader with `payroll.run.read` on him; for anyone else they are null / left out, and the share, the limit and `other_loans` stay (T-0233).", body = LoanConsentQuestion),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_loan_consent(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<LoanPath>,
) -> Result<ApiJson<LoanConsentQuestion>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        consent_answer::question(&module(&state), &caller, path.loan_id).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/loans/{loan_id}/consent",
    tag = "loans",
    operation_id = "answerLoanConsent",
    params(LoanPath),
    request_body = LoanConsentInput,
    responses(
        (status = 200, description = "The employee answers on his OWN loan (`loans.loan.request`), once, with the figures he saw. 403 for anyone else who may read the loan, whatever his role; 404 out of reach. 409 `together` STALE when the figures changed meanwhile, `answer` ALREADY_ANSWERED when his other answer stands, `answer` NOT_ASKED when no consent is missing, `answer` TOO_MANY after 100 answers; the same answer again changes nothing. Figures that get worse ask him again. Audited; whoever requested the loan for him gets LOAN_CONSENT_ANSWERED.", body = LoanConsentQuestion),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn answer_loan_consent(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<LoanPath>,
    ApiJson(input): ApiJson<LoanConsentInput>,
) -> Result<ApiJson<LoanConsentQuestion>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        consent_answer::answer(&module(&state), &caller, &meta, path.loan_id, &input).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/loans/{loan_id}/consent/ask",
    tag = "loans",
    operation_id = "askLoanConsent",
    params(LoanPath),
    responses(
        (status = 200, description = "HR asks the employee for his answer: notice LOAN_CONSENT_ASKED, at most one a day for a loan. Needs `loans.loan.request_on_behalf` on the employee; never on one's own loan. 409 `answer` NOT_ASKED when no consent is missing, `employee_id` NO_ACCOUNT when he has no user (he signs a paper). Changes nothing on the loan. Audited.", body = LoanConsentQuestion),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn ask_loan_consent(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<LoanPath>,
) -> Result<ApiJson<LoanConsentQuestion>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        consent_answer::ask(&module(&state), &caller, &meta, path.loan_id).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/loans/{loan_id}/change-requests",
    tag = "loans",
    operation_id = "listLoanChangeRequests",
    params(LoanPath),
    responses(
        (status = 200, description = "Every change request of the loan, newest first. Needs `loans.loan.read` on the employee.", body = LoanChangeRequestList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_loan_change_requests(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<LoanPath>,
) -> Result<ApiJson<LoanChangeRequestList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        loans::changes::list(&module(&state), &caller, path.loan_id).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/loans/{loan_id}/change-requests",
    tag = "loans",
    operation_id = "requestLoanChange",
    params(LoanPath),
    request_body = LoanChangeInput,
    responses(
        (status = 201, description = "The employee asks to postpone, reschedule or settle his OWN repaying loan (`loans.loan.request`); approvals type `loan_change`. An approved POSTPONE / RESCHEDULE is applied by the system; an approved SETTLE waits for HR to record the payment.", body = LoanChangeRequest),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn request_loan_change(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<LoanPath>,
    ApiJson(input): ApiJson<LoanChangeInput>,
) -> Result<(StatusCode, ApiJson<LoanChangeRequest>), ApiError> {
    let caller = caller(&state, principal);
    let created =
        loans::changes::create(&module(&state), &caller, &meta, path.loan_id, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(created)))
}

#[utoipa::path(
    post,
    path = "/v1/loans/{loan_id}/change-requests/{request_id}/close",
    tag = "loans",
    operation_id = "closeLoanChangeRequest",
    params(LoanChangePath),
    request_body = CloseLoanChangeInput,
    responses(
        (status = 200, description = "HR closes an approved early-payment request nobody paid (NOT_APPLIED, `outcome_code` NOT_PAID). Needs `loans.loan.manage` on the employee; never on one's own loan. 409 NOT_OPEN unless it is an approved SETTLE request. Audited, notice LOAN_CHANGE_DECIDED.", body = LoanChangeRequest),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn close_loan_change_request(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<LoanChangePath>,
    ApiJson(input): ApiJson<CloseLoanChangeInput>,
) -> Result<ApiJson<LoanChangeRequest>, ApiError> {
    let caller = caller(&state, principal);
    let module = module(&state);
    let (loan, request) = (path.loan_id, path.request_id);
    Ok(ApiJson(
        loans::changes::close(&module, &caller, &meta, loan, request, &input).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/loans/{loan_id}/change-requests/{request_id}/withdraw",
    tag = "loans",
    operation_id = "withdrawLoanChangeRequest",
    params(LoanChangePath),
    request_body = WithdrawLoanChangeInput,
    responses(
        (status = 200, description = "The employee withdraws his OWN approved early-payment request before it is paid (NOT_APPLIED, `outcome_code` WITHDRAWN). Needs `loans.loan.request`. 409 NOT_OPEN unless it is an approved SETTLE request; a pending one is withdrawn through its approval. Audited; nobody is notified.", body = LoanChangeRequest),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn withdraw_loan_change_request(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<LoanChangePath>,
    ApiJson(input): ApiJson<WithdrawLoanChangeInput>,
) -> Result<ApiJson<LoanChangeRequest>, ApiError> {
    let caller = caller(&state, principal);
    let module = module(&state);
    let (loan, request) = (path.loan_id, path.request_id);
    Ok(ApiJson(
        loans::changes::withdraw(&module, &caller, &meta, loan, request, &input).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/loans/{loan_id}/forgive",
    tag = "loans",
    operation_id = "forgiveLoan",
    params(LoanPath),
    request_body = ForgiveInput,
    responses(
        (status = 200, description = "What is left of the loan is forgiven (T-0279): no longer owed and never paid, so it stands in `forgiven` and not in `repaid`. Always everything that is open. A run that is only calculated lets its installment go and asks for a new calculation; what a run holds that was sent, approved or locked, or whose bank file was exported, is still deducted (`left_in_payroll`) and closes the loan then. The loan is COMPLETED (FORGIVEN, stage FORGIVEN) when nothing is left. Needs `loans.loan.forgive` on the employee, which no ready role holds but the company owner; never one's own loan. 400 `reason` LENGTH (10-300 characters), `loan_id` OWN_LOAN; 409 `status` NOT_DISBURSED (not paid out yet: cancel it) / NOT_ACTIVE (closed) / NOTHING_TO_FORGIVE (runs hold every open installment), `schedule_version` STALE, `change_request_id` APPROVED_REQUEST_OPEN (record or close the approved early payment first), `month` PAYROLL_BUSY (try again), `idempotency_key` KEY_REUSED. Audited without the reason; notice LOAN_FORGIVEN.", body = LoanForgiving),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn forgive_loan(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<LoanPath>,
    ApiJson(input): ApiJson<ForgiveInput>,
) -> Result<ApiJson<LoanForgiving>, ApiError> {
    let (caller, module) = (caller(&state, principal), module(&state));
    Ok(ApiJson(
        forgive::forgive(&module, &caller, &meta, path.loan_id, &input).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/loans/{loan_id}/additions",
    tag = "loans",
    operation_id = "addToLoan",
    params(LoanPath),
    request_body = LoanAdditionInput,
    responses(
        (status = 200, description = "The loan with what was added to its guarantors or its description (T-0279 S3). What was sent with the request stays as it is; an addition is never changed or taken away, and it says who added it and when. Needs `loans.loan.manage` on the employee; never one's own loan. 400 `guarantor_names` / `note` TOO_LONG, `guarantor_names` REQUIRED when both are left out; 409 `loan_id` LOAN_CLOSED (repaid, refused or cancelled), ALREADY_ADDED (the same text is there), TOO_MANY (50). Audited without the text.", body = Loan),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn add_to_loan(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<LoanPath>,
    ApiJson(input): ApiJson<LoanAdditionInput>,
) -> Result<ApiJson<Loan>, ApiError> {
    let (caller, module) = (caller(&state, principal), module(&state));
    Ok(ApiJson(
        additions::add(&module, &caller, &meta, path.loan_id, &input).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/loans/{loan_id}/settlements",
    tag = "loans",
    operation_id = "listLoanSettlements",
    params(LoanPath),
    responses(
        (status = 200, description = "The early payments recorded for the loan, with their notes, their files and who recorded them (T-0279 S3). Needs `loans.loan.read` on the employee.", body = LoanSettlements),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_loan_settlements(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<LoanPath>,
) -> Result<ApiJson<LoanSettlements>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        settlements::list(&module(&state), &caller, path.loan_id).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/loans/{loan_id}/timeline",
    tag = "loans",
    operation_id = "getLoanTimeline",
    params(LoanPath),
    responses(
        (status = 200, description = "What happened to the loan, oldest first. Needs `loans.loan.read` on the employee.", body = LoanTimeline),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_loan_timeline(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<LoanPath>,
) -> Result<ApiJson<LoanTimeline>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        loans::timeline::timeline(&module(&state), &caller, path.loan_id).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/loans/{loan_id}/statement/pdf",
    tag = "loans",
    operation_id = "downloadLoanStatementPdf",
    params(LoanPath, StatementQuery),
    responses(
        (status = 200, description = "The loan statement (titled as a repayment certificate once the loan is repaid) as a PDF, rendered on demand, never stored. Needs `loans.loan.read` on the employee; only after approval. Audited.", content_type = "application/pdf", body = PdfDocument),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn download_loan_statement_pdf(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<LoanPath>,
    ApiQuery(query): ApiQuery<StatementQuery>,
) -> Result<Response, ApiError> {
    let caller = caller(&state, principal);
    let pdf = loans::statement::pdf(
        &module(&state),
        &caller,
        &meta,
        path.loan_id,
        query.language.unwrap_or_default(),
    )
    .await?;
    let disposition = HeaderValue::from_str(&format!("attachment; filename=\"{}\"", pdf.file_name))
        .map_err(|_| ApiError(kernel::AppError::internal()))?;
    Ok((
        [
            (
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/pdf"),
            ),
            (header::CONTENT_DISPOSITION, disposition),
            (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
        ],
        pdf.bytes,
    )
        .into_response())
}
