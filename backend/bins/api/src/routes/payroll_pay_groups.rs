//! Pay groups (T-0250 S1, migration 0110): `/v1/payroll/pay-groups`, a group's members from a month on, and a new run
//! of a group. Thin HTTP layer over `payroll::pay_groups`; the run list filter by group is on `GET /v1/payroll/runs`.

use axum::extract::State;
use axum::http::StatusCode;
use payroll::pay_groups::{
    self, PayGroup, PayGroupInput, PayGroupList, PayGroupMember, PayGroupMemberInput,
    PayGroupPatch, PayGroupRunInput,
};
use payroll::runs::PayrollRun;
use serde::Deserialize;
use utoipa::IntoParams;
use uuid::Uuid;

use crate::auth::{Authenticated, Meta};
use crate::error::{ApiError, ErrorResponse};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::routes::AppState;
use crate::routes::payroll::module;

fn caller(state: &AppState, principal: access::Principal) -> access::Caller<'_> {
    access::Caller {
        principal,
        access: state.access.as_ref(),
    }
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct PayGroupPath {
    pub pay_group_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct PayGroupQuery {
    /// Only the groups of this legal entity.
    pub legal_entity_id: Option<Uuid>,
}

#[utoipa::path(
    get,
    path = "/v1/payroll/pay-groups",
    tag = "payroll",
    operation_id = "listPayGroups",
    params(PayGroupQuery),
    responses(
        (status = 200, description = "The pay groups of every legal entity (or of one): each legal entity has exactly one default group (made on first use), which pays everybody not placed in another group. Needs payroll.run.read.", body = PayGroupList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_pay_groups(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<PayGroupQuery>,
) -> Result<ApiJson<PayGroupList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        pay_groups::list(&module(&state), &caller, query.legal_entity_id).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/payroll/pay-groups",
    tag = "payroll",
    operation_id = "createPayGroup",
    request_body = PayGroupInput,
    responses(
        (status = 201, description = "The new pay group (on, not the default). 400 `legal_entity_id` NOT_FOUND, `name_ar` / `name_en` LENGTH (1-100); 409 `name_ar` DUPLICATE. Needs payroll.run.manage. Audited.", body = PayGroup),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_pay_group(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<PayGroupInput>,
) -> Result<(StatusCode, ApiJson<PayGroup>), ApiError> {
    let caller = caller(&state, principal);
    let created = pay_groups::create(&module(&state), &caller, &meta, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(created)))
}

#[utoipa::path(
    patch,
    path = "/v1/payroll/pay-groups/{pay_group_id}",
    tag = "payroll",
    operation_id = "updatePayGroup",
    params(PayGroupPath),
    request_body = PayGroupPatch,
    responses(
        (status = 200, description = "The group after the change. 404 unknown group; 400 LENGTH; 409 `name_ar` DUPLICATE; turning it off: 409 `active` DEFAULT_GROUP, HAS_MEMBERS (somebody is placed in it from this month on), GROUP_HAS_UNRUN_MONTHS (a member has a past month in it with no run) or OPEN_RUN. Needs payroll.run.manage. Audited.", body = PayGroup),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn update_pay_group(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayGroupPath>,
    ApiJson(input): ApiJson<PayGroupPatch>,
) -> Result<ApiJson<PayGroup>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        pay_groups::update(&module(&state), &caller, &meta, path.pay_group_id, &input).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/payroll/pay-groups/{pay_group_id}/members",
    tag = "payroll",
    operation_id = "placePayGroupMember",
    params(PayGroupPath),
    request_body = PayGroupMemberInput,
    responses(
        (status = 200, description = "The employee is paid by this group from `from_month` on, until his next move. Only for a month that no run of his old or new group covers yet: 409 `from_month` MONTH_OPENED (detail `opened_month:<YYYY-MM>` = that run's status), so a month never changes its group once a run of it exists. Also 409 MONTH_OPENED for a month before the latest live run of this group, whatever his next move is (the detail names that latest run): a group never adds a run before its latest one. 404 unknown group; 400 `from_month` INVALID_FORMAT, `employee_id` NOT_IN_LEGAL_ENTITY; 409 `pay_group_id` GROUP_OFF or ALREADY_IN_GROUP. Needs payroll.run.manage. Audited.", body = PayGroupMember),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn place_pay_group_member(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayGroupPath>,
    ApiJson(input): ApiJson<PayGroupMemberInput>,
) -> Result<ApiJson<PayGroupMember>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        pay_groups::place(&module(&state), &caller, &meta, path.pay_group_id, &input).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/payroll/pay-groups/{pay_group_id}/runs",
    tag = "payroll",
    operation_id = "createPayGroupRun",
    params(PayGroupPath),
    request_body = PayGroupRunInput,
    responses(
        (status = 201, description = "A new DRAFT run (or trial run with `is_trial`) of the group for the month, paying the people the group holds in that month. The rules of `POST /v1/payroll/runs` and `/v1/payroll/trial-runs` hold for the runs of this group only: 409 `month` DUPLICATE, EARLIER_THAN_LATEST, PREVIOUS_UNCLOSED; a live run also 409 `month` MEMBER_MONTH_UNRUN while somebody is placed in the group from an earlier month it has no run for (detail `unrun_month:<YYYY-MM>` = the oldest: run or skip it first); 409 `legal_entity_id` LIVE_RUN_LOCKED for a trial run. 404 unknown group; 409 `pay_group_id` GROUP_OFF. Needs payroll.run.manage. Audited.", body = PayrollRun),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_pay_group_run(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayGroupPath>,
    ApiJson(input): ApiJson<PayGroupRunInput>,
) -> Result<(StatusCode, ApiJson<PayrollRun>), ApiError> {
    let caller = caller(&state, principal);
    let created =
        pay_groups::create_run(&module(&state), &caller, &meta, path.pay_group_id, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(created)))
}
