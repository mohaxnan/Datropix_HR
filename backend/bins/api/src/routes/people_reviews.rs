//! `/v1/people/contract-reviews*` and a contract's end terms (T-0211 S1): the decisions due on
//! probation ends and contract ends, the manager's opinion and the decision. Thin HTTP layer: the
//! rules live in `people::contract_reviews`; the days that move a probation end come from the leave
//! module (`leave::probation`, the people port).
//!
//! An END / NOT_RENEW opens the exit case of T-0152 (`eos.exit.manage` needed as well): the
//! decision is checked first (nothing written), then the case is opened, then the decision is
//! recorded with the case. The two modules write in two transactions; when the second one fails
//! the DRAFT case stays and HR cancels it (or decides again: the decision is still open).

use axum::extract::State;
use axum::http::StatusCode;
use eos::exit_cases::ExitCaseInput;
use eos::exit_rules::{ExitInitiatedBy, ExitLegalReason};
use kernel::CivilDate;
use people::contract_reviews::{
    ContractDecision, ContractDecisionInput, ContractEndTerms, ContractReviewList,
    ContractReviewRow, EndKind, ReviewOpinionInput,
};
use serde::Deserialize;
use utoipa::IntoParams;

use crate::auth::{Authenticated, Meta};
use crate::error::{ApiError, ErrorResponse};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::routes::AppState;
use crate::routes::people::{ContractPath, caller, ctx};

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ReviewWindowQuery {
    /// 1–365. Default: 30 days ahead for a probation end, 90 for a contract end.
    #[param(minimum = 1, maximum = 365)]
    pub within_days: Option<i32>,
}

#[utoipa::path(
    get,
    path = "/v1/people/contract-reviews",
    tag = "people",
    operation_id = "listContractReviews",
    params(ReviewWindowQuery),
    responses(
        (status = 200, description = "The probation ends and contract ends to decide: late ones on top, then the soonest.", body = ContractReviewList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_contract_reviews(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<ReviewWindowQuery>,
) -> Result<ApiJson<ContractReviewList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::contract_reviews::list(
            &ctx(&state, &caller),
            &leave::probation::LeaveProbationDays,
            query.within_days,
        )
        .await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/people/contract-reviews/opinion",
    tag = "people",
    operation_id = "recordContractReviewOpinion",
    request_body = ReviewOpinionInput,
    responses(
        (status = 200, description = "The row with the opinion (409 NOT_DUE when nothing is open there).", body = ContractReviewRow),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn record_contract_review_opinion(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<ReviewOpinionInput>,
) -> Result<ApiJson<ContractReviewRow>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::contract_reviews::record_opinion(
            &ctx(&state, &caller),
            &leave::probation::LeaveProbationDays,
            &meta,
            &input,
        )
        .await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/people/contract-reviews/decision",
    tag = "people",
    operation_id = "decideContractReview",
    request_body = ContractDecisionInput,
    responses(
        (status = 201, description = "The decision; RENEW with the next contract, END / NOT_RENEW with the exit case opened (409 ALREADY_DECIDED, NOT_DUE).", body = ContractDecision),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn decide_contract_review(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<ContractDecisionInput>,
) -> Result<(StatusCode, ApiJson<ContractDecision>), ApiError> {
    let caller = caller(&state, principal);
    let people = ctx(&state, &caller);
    let calendar = leave::probation::LeaveProbationDays;
    let plan = people::contract_reviews::plan_end(&people, &calendar, &input).await?;
    let exit_case_id = match plan {
        Some(plan) => {
            let (legal_reason, initiated_by) = match plan.kind {
                EndKind::Probation => (ExitLegalReason::Probation, ExitInitiatedBy::Employer),
                EndKind::FixedTermEnd => (
                    ExitLegalReason::FixedTermEnd,
                    ExitLegalReason::FixedTermEnd
                        .initiators()
                        .first()
                        .copied()
                        .unwrap_or(ExitInitiatedBy::None),
                ),
            };
            let case = ExitCaseInput {
                employee_id: input.employee_id,
                initiated_by,
                legal_reason,
                notice_date: CivilDate::from_naive(plan.notice_date),
                last_working_day: CivilDate::from_naive(plan.last_working_day),
                internal_reason: None,
                rehire_eligible: None,
                resignation_submitted_on: None,
                deferred_until: None,
                deferral_reason: None,
                objection_heard_on: None,
                consent_on: None,
                art87_case: None,
                art87_date: None,
                notice_days: None,
                takeover_employee_id: None,
                access_ends: None,
            };
            let opened =
                eos::exit_cases::create(&crate::routes::eos::module(&state), &caller, &meta, &case)
                    .await?;
            Some(opened.id)
        }
        None => None,
    };
    let decision =
        people::contract_reviews::decide(&people, &calendar, &meta, &input, exit_case_id).await?;
    Ok((StatusCode::CREATED, ApiJson(decision)))
}

#[utoipa::path(
    get,
    path = "/v1/people/employees/{employee_id}/contracts/{contract_id}/end-terms",
    tag = "people",
    operation_id = "getContractEndTerms",
    params(ContractPath),
    responses(
        (status = 200, description = "The probation periods the contract names and its renewal clause.", body = ContractEndTerms),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_contract_end_terms(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<ContractPath>,
) -> Result<ApiJson<ContractEndTerms>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::contract_reviews::end_terms(
            &ctx(&state, &caller),
            path.employee_id,
            path.contract_id,
        )
        .await?,
    ))
}

#[utoipa::path(
    put,
    path = "/v1/people/employees/{employee_id}/contracts/{contract_id}/end-terms",
    tag = "people",
    operation_id = "setContractEndTerms",
    params(ContractPath),
    request_body = ContractEndTerms,
    responses(
        (status = 200, description = "The end terms stored (409 DECIDED: a probation decision is recorded on the contract).", body = ContractEndTerms),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn set_contract_end_terms(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<ContractPath>,
    ApiJson(input): ApiJson<ContractEndTerms>,
) -> Result<ApiJson<ContractEndTerms>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        people::contract_reviews::set_end_terms(
            &ctx(&state, &caller),
            &meta,
            path.employee_id,
            path.contract_id,
            &input,
        )
        .await?,
    ))
}
