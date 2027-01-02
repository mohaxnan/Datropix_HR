//! Pay groups (T-0250 S1, migration 0110): `/v1/payroll/pay-groups`, a group's members from a month on, and a new run
//! of a group; its approvers and payroll managers (S3, `payroll::pay_group_people`). Thin HTTP layer over `payroll::pay_groups`; the run list filter by group is on `GET /v1/payroll/runs`.

use axum::extract::State;
use axum::http::StatusCode;
use kernel::PageRequest;
use payroll::pay_group_members::{
    self, PayGroupMemberFilter, PayGroupPeopleFilter, PayGroupPersonPage,
};
use payroll::pay_group_people::{
    self, MyPayGroupList, PayGroupApprovalInput, PayGroupAttendanceReviewerInput,
    PayGroupCandidatePage, PayGroupManagersInput, PayGroupPeople,
};
use payroll::pay_group_settings::{self, PayGroupSettings, PayGroupSettingsInput};
use payroll::pay_groups::{
    self, PayGroup, PayGroupInput, PayGroupList, PayGroupMember, PayGroupMemberInput,
    PayGroupPatch, PayGroupRunInput,
};
use payroll::run_people::RunPeopleText;
use payroll::runs::PayrollRun;
use payroll::windows::{self, PayGroupWindowInput, PayGroupWindowPreview};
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
        (status = 200, description = "The employee is paid by this group from `from_month` on, until his next move. Only for a month that no run of his old or new group covers yet: 409 `from_month` MONTH_OPENED (detail `opened_month:<YYYY-MM>` = that run's status), so a month never changes its group once a run of it exists. Also 409 MONTH_OPENED for a month before the latest live run of this group, whatever his next move is (the detail names that latest run): a group never adds a run before its latest one. 409 `from_month` SHEET_CONFIRMED when one of the two groups has its own attendance sheet (`cutoff_day`) and a sheet of it or of the legal entity is confirmed for that month or a later one: open it again first. 404 unknown group; 400 `from_month` INVALID_FORMAT, `employee_id` NOT_IN_LEGAL_ENTITY; 409 `pay_group_id` GROUP_OFF or ALREADY_IN_GROUP; 409 `expected_pay_group_id` MOVED_MEANWHILE when it was sent and another group pays him in that month by now. Needs payroll.run.manage. Audited.", body = PayGroupMember),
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

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct PayGroupMembersQuery {
    /// `YYYY-MM`: whom the group pays in this month. Omit for the month the group runs next.
    #[param(pattern = r"^\d{4}-\d{2}$")]
    pub month: Option<String>,
    /// MEMBERS (default): whom the group pays; OTHERS: the other employees of its legal entity.
    #[param(inline)]
    pub who: Option<PayGroupPeopleFilter>,
    /// Part of the name or the employee number, at most 100 characters.
    pub q: Option<String>,
    /// Only whom one of these groups pays in that month: ids of groups of the same legal entity, comma-separated, at most 100.
    pub from_pay_group_id: Option<String>,
    /// Only these people (T-0280 S6), by their record of today: ids of departments, comma-separated, at most 100; NONE = nobody set one. A department under it is not counted in. This filter and the six below all have to hold, each for one of its values.
    pub org_unit_id: Option<String>,
    /// Ids of work locations, comma-separated, or NONE.
    pub work_location_id: Option<String>,
    /// ISO 3166-1 alpha-3, comma-separated; NON_SAUDI = every recorded one but SAU, NONE = not recorded.
    pub nationality: Option<String>,
    /// FULL_TIME or PART_TIME of the contract, comma-separated.
    pub employment_type: Option<String>,
    /// BANK_TRANSFER, NO_BANK_ACCOUNT or CASH, comma-separated, as in the run table.
    pub payment_method: Option<String>,
    /// Ids of business units, comma-separated, or NONE (T-0280 S6b).
    pub business_unit_id: Option<String>,
    /// REGISTERED or NOT_REGISTERED, comma-separated: whether the wage registered at GOSI is recorded in the employee's file (T-0280 S6b).
    pub insurance: Option<String>,
    /// Items per page (1-200, default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page; omit for the first page.
    pub cursor: Option<String>,
}

#[utoipa::path(
    get,
    path = "/v1/payroll/pay-groups/{pay_group_id}/members",
    tag = "payroll",
    operation_id = "listPayGroupMembers",
    params(PayGroupPath, PayGroupMembersQuery),
    responses(
        (status = 200, description = "Whom the group pays in a month, by the rule of the runs, with the department, the group that pays him, his next move and from when he can be moved; or with `who=OTHERS` the other employees of its legal entity, who can be added. Without `month` it is the month the group runs next: that of its open run, else the one after its latest run, else this month. 404 unknown group; 400 `month` INVALID_FORMAT, OUT_OF_RANGE (after the month the group runs next, for a reader with neither payroll.run.manage nor people.employee.read, who also gets no `movable_from` and no `not_movable`: they tell who leaves and when), `q` TOO_LONG, a filter INVALID_VALUE (also a department, a work location or a business unit the company does not have) or TOO_MANY, `cursor` INVALID_VALUE (the list changed: begin again). MEMBERS needs payroll.run.read or a role in this group; OTHERS needs payroll.run.manage.", body = PayGroupPersonPage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_pay_group_members(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<PayGroupPath>,
    ApiQuery(query): ApiQuery<PayGroupMembersQuery>,
) -> Result<ApiJson<PayGroupPersonPage>, ApiError> {
    let caller = caller(&state, principal);
    let page = PageRequest::new(query.limit, query.cursor)?;
    let filter = PayGroupMemberFilter {
        month: query.month,
        who: query.who.unwrap_or_default(),
        q: query.q,
        from_groups: query.from_pay_group_id,
        people: RunPeopleText {
            department_id: query.org_unit_id,
            location_id: query.work_location_id,
            job_title_id: None,
            nationality: query.nationality,
            payment: query.payment_method,
            employment_kind: query.employment_type,
            business_unit_id: query.business_unit_id,
            insurance: query.insurance,
        },
    };
    let id = path.pay_group_id;
    Ok(ApiJson(
        pay_group_members::list(&module(&state), &caller, id, &filter, &page).await?,
    ))
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct PayGroupCandidatesQuery {
    /// Part of the name or the employee number, at most 100 characters.
    pub q: Option<String>,
    /// Items per page (1-200, default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page; omit for the first page.
    pub cursor: Option<String>,
}

#[utoipa::path(
    get,
    path = "/v1/payroll/pay-groups/{pay_group_id}/candidates",
    tag = "payroll",
    operation_id = "listPayGroupCandidates",
    params(PayGroupPath, PayGroupCandidatesQuery),
    responses(
        (status = 200, description = "Who can be chosen as an approver or a payroll manager of this group: the active users of the company, by name and employee number, nothing else about them. 404 unknown group; 400 `q` TOO_LONG, `cursor` INVALID_VALUE. Needs approvals.type.manage or platform.role.assign, and to see the group; not platform.user.read.", body = PayGroupCandidatePage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_pay_group_candidates(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<PayGroupPath>,
    ApiQuery(query): ApiQuery<PayGroupCandidatesQuery>,
) -> Result<ApiJson<PayGroupCandidatePage>, ApiError> {
    let caller = caller(&state, principal);
    let page = PageRequest::new(query.limit, query.cursor)?;
    let (id, q) = (path.pay_group_id, query.q.as_deref());
    Ok(ApiJson(
        pay_group_people::candidates(&module(&state), &caller, id, q, &page).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/payroll/pay-groups/{pay_group_id}/settings",
    tag = "payroll",
    operation_id = "getPayGroupSettings",
    params(PayGroupPath),
    responses(
        (status = 200, description = "What the group chose: pay day, where its runs take attendance from, and how its people get their payslips; with the company's attendance source, whether the company's e-mail sends this notice, and whether the caller may change them. The day rules are in `/v1/payroll/calculation-settings`. 404 unknown group. Needs payroll.run.read or a role in this group.", body = PayGroupSettings),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_pay_group_settings(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<PayGroupPath>,
) -> Result<ApiJson<PayGroupSettings>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        pay_group_settings::get(&module(&state), &caller, path.pay_group_id).await?,
    ))
}

#[utoipa::path(
    put,
    path = "/v1/payroll/pay-groups/{pay_group_id}/settings",
    tag = "payroll",
    operation_id = "setPayGroupSettings",
    params(PayGroupPath),
    request_body = PayGroupSettingsInput,
    responses(
        (status = 200, description = "The settings after the change; it replaces all of them. The pay day shows on the open runs at once and changes no amount. The attendance source reaches the runs opened from now on: an open run keeps what it was opened with. Sharing off hides every payslip of the group from its employees, old ones too; the days count for the runs locked from now on. **The cut-off day** counts from the next month without a run: `next_window` has its days, and the first one is shorter or longer than a month. The salary stays that of the calendar month; absence, lateness, unpaid leave and reduced sick days follow the days of the run, and together they never take more than the salary of the month (warning ATTENDANCE_OVER_SALARY, the rest in `facts.attendance.window.not_taken`; no later run takes it). With such days the group has an attendance sheet of its own (`pay_group_id` of the routes of the sheet), which can be confirmed from the day after its last day; everybody else stays on the sheet of the legal entity. Not complete yet: no run counts the attendance of a leaver from the day after the cut-off of his last month to his last day; the payslip has the warning ATTENDANCE_DAYS_NOT_COUNTED and names the days in `facts.attendance.window.not_counted`. The same warning names the days of a month that had no run or was skipped: they are not counted by themselves. 404 unknown group; 400 `pay_day`, `cutoff_day` (1-31), `payslip_sharing.share_after_days` (0-31) OUT_OF_RANGE; 409 `expected_version` STALE_VERSION; `cutoff_day` GROUP_RUN_OPEN (a run of the group is neither locked nor skipped), SHEET_CONFIRMED (the attendance sheet of the group, or the one of its legal entity, is confirmed for the first month without a run or a later one: open it again first). Needs payroll.component.manage, or the role PAYROLL_ADMIN in this group. Audited with the old and the new values.", body = PayGroupSettings),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn set_pay_group_settings(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayGroupPath>,
    ApiJson(input): ApiJson<PayGroupSettingsInput>,
) -> Result<ApiJson<PayGroupSettings>, ApiError> {
    let caller = caller(&state, principal);
    let id = path.pay_group_id;
    Ok(ApiJson(
        pay_group_settings::set(&module(&state), &caller, &meta, id, &input).await?,
    ))
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct CutoffPreviewQuery {
    /// The cut-off day to look at, 1-31; omit for the calendar month.
    #[param(minimum = 1, maximum = 31)]
    pub day: Option<i32>,
}

#[utoipa::path(
    get,
    path = "/v1/payroll/pay-groups/{pay_group_id}/settings/cutoff-preview",
    tag = "payroll",
    operation_id = "previewPayGroupCutoff",
    params(PayGroupPath, CutoffPreviewQuery),
    responses(
        (status = 200, description = "The days the next three months without a run would count with this cut-off day (T-0288). Nothing is saved. 404 unknown group; 400 `day` OUT_OF_RANGE. Needs payroll.run.read or a role in this group.", body = PayGroupWindowPreview),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn preview_pay_group_cutoff(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<PayGroupPath>,
    ApiQuery(query): ApiQuery<CutoffPreviewQuery>,
) -> Result<ApiJson<PayGroupWindowPreview>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        windows::preview(&module(&state), &caller, path.pay_group_id, query.day).await?,
    ))
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct PayGroupWindowPath {
    pub pay_group_id: Uuid,
    /// `YYYY-MM`: the month whose salary is paid.
    pub month: String,
}

#[utoipa::path(
    put,
    path = "/v1/payroll/pay-groups/{pay_group_id}/windows/{month}",
    tag = "payroll",
    operation_id = "setPayGroupWindow",
    params(PayGroupWindowPath),
    request_body = PayGroupWindowInput,
    responses(
        (status = 200, description = "The settings of the group with their new `version` (T-0288). The last day whose attendance this one month counts is another one; the cut-off day of the group stays, and the month after begins on the day after. The first day follows from the month before and cannot be chosen. An open run of the month has to be calculated again. The attendance sheet of the group has the same days. Not complete yet: no run counts the attendance of a leaver from the day after the cut-off of his last month to his last day; the payslip has the warning ATTENDANCE_DAYS_NOT_COUNTED and names the days in `facts.attendance.window.not_counted`. The same warning names the days of a month that had no run or was skipped: they are not counted by themselves. 404 unknown group; 400 `month` INVALID_FORMAT, OUT_OF_RANGE (more than a year ahead), `to` OUT_OF_RANGE (not a day of that month); 409 `expected_version` STALE_VERSION, `month` GROUP_RUN_SENT (the run was sent or ever locked), LATER_MONTH_OPENED, NEXT_MONTH_COUNTED (the next month of somebody, in another pay group, was counted from another day than the one after this: a detail `employee:<id>` for each), `to` SHEET_CONFIRMED (the attendance sheet of the group, or the one of its legal entity, is confirmed for this month or a later one: open it again first). Needs payroll.component.manage, or the role PAYROLL_ADMIN in this group. Audited with the old and the new day.", body = PayGroupSettings),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn set_pay_group_window(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayGroupWindowPath>,
    ApiJson(input): ApiJson<PayGroupWindowInput>,
) -> Result<ApiJson<PayGroupSettings>, ApiError> {
    let caller = caller(&state, principal);
    let (id, month) = (path.pay_group_id, path.month.as_str());
    Ok(ApiJson(
        windows::set_window(&module(&state), &caller, &meta, id, month, &input).await?,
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
        (status = 201, description = "A new DRAFT run (or trial run with `is_trial`) of the group for the month, paying the people the group holds in that month. The rules of `POST /v1/payroll/runs` and `/v1/payroll/trial-runs` hold for the runs of this group only: 409 `month` DUPLICATE, EARLIER_THAN_LATEST, PREVIOUS_UNCLOSED; a live run also 409 `month` MEMBER_MONTH_UNRUN while somebody is placed in the group from an earlier month it has no run for (detail `unrun_month:<YYYY-MM>` = the oldest: run or skip it first); a live run also 409 `month` NEXT_MONTH_COUNTED when the next month of somebody of the group was counted already, by a sent or locked run of another group, from another day than the one after the last day of this month (a detail `employee:<id>` for each: set the last day by hand first); 409 `legal_entity_id` LIVE_RUN_LOCKED for a trial run. 404 unknown group; 409 `pay_group_id` GROUP_OFF. Needs payroll.run.manage. Audited.", body = PayrollRun),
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

#[utoipa::path(
    get,
    path = "/v1/payroll/pay-groups/{pay_group_id}/people",
    tag = "payroll",
    operation_id = "getPayGroupPeople",
    params(PayGroupPath),
    responses(
        (status = 200, description = "Who approves the runs of the group and who works on them: the switch, the approvers in their order and the managers with their role, each with `active` (false = he left or lost his access), every role with its rights for \"about the roles\", what this reader may change (`may_change_approval`, `roles[].may_assign`), and `version` for saving. Needs payroll.run.read, or a role in this group. 404 unknown group (403 for a caller without the company right).", body = PayGroupPeople),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_pay_group_people(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<PayGroupPath>,
) -> Result<ApiJson<PayGroupPeople>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        pay_group_people::get(&module(&state), &caller, path.pay_group_id).await?,
    ))
}

#[utoipa::path(
    put,
    path = "/v1/payroll/pay-groups/{pay_group_id}/approval",
    tag = "payroll",
    operation_id = "setPayGroupApproval",
    params(PayGroupPath),
    request_body = PayGroupApprovalInput,
    responses(
        (status = 200, description = "The group after the change. On: every run of the group sent from now on is decided by these people one after the other; each step waits for its person (no time limit), the sender never decides, and the step of whoever left, lost his access or sent the run goes to HR admin, else the owner, with a line in the history. Off: the company's payroll approval path applies (never no approval); the list is kept. A run already sent keeps the approvers it was sent with; a returned one takes the present ones when it is sent again. 409 `expected_version` STALE_VERSION; 400 `approver_membership_ids` REQUIRED (on with nobody) or TOO_MANY (20), `approver_membership_ids[n]` DUPLICATE or NOT_FOUND (not an active member; whoever left must be taken out before the switch is turned on or the list changes) or CANNOT_DECIDE (he may not open approval requests: approvals.type.read). 404 unknown group. Needs approvals.type.manage and to see the group. Audited.", body = PayGroupPeople),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn set_pay_group_approval(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayGroupPath>,
    ApiJson(input): ApiJson<PayGroupApprovalInput>,
) -> Result<ApiJson<PayGroupPeople>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        pay_group_people::set_approval(&module(&state), &caller, &meta, path.pay_group_id, &input)
            .await?,
    ))
}

#[utoipa::path(
    put,
    path = "/v1/payroll/pay-groups/{pay_group_id}/managers",
    tag = "payroll",
    operation_id = "setPayGroupManagers",
    params(PayGroupPath),
    request_body = PayGroupManagersInput,
    responses(
        (status = 200, description = "The group after the change. A role gives its rights on the runs of this group only, from the next request on. Needs platform.role.assign, and to hold for the whole company every right of each role that is given or taken (403); what stays as it was is not judged. 409 `expected_version` STALE_VERSION; 400 `managers` TOO_MANY (100), `managers[n]` DUPLICATE (one role for a person in a group) or NOT_FOUND (a new one who is not an active member). 404 unknown group. Audited.", body = PayGroupPeople),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn set_pay_group_managers(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayGroupPath>,
    ApiJson(input): ApiJson<PayGroupManagersInput>,
) -> Result<ApiJson<PayGroupPeople>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        pay_group_people::set_managers(&module(&state), &caller, &meta, path.pay_group_id, &input)
            .await?,
    ))
}

#[utoipa::path(
    put,
    path = "/v1/payroll/pay-groups/{pay_group_id}/attendance-reviewer",
    tag = "payroll",
    operation_id = "setPayGroupAttendanceReviewer",
    params(PayGroupPath),
    request_body = PayGroupAttendanceReviewerInput,
    responses(
        (status = 200, description = "The group after the change. The named member reads, decides and confirms the attendance sheets of this group only, beside whoever has the permissions, from the next request on and only for a month in which the group has a sheet of its own (`cutoff_day`); null = nobody is named. listTimeSheets shows him the sheets he reviews. His own days stay with somebody else. Needs platform.role.assign, payroll.run.read for the group (the answer shows its people), and to hold for the whole company time.attendance.read, time.sheet.review, time.sheet.manage and time.sheet.confirm (403). 409 `expected_version` STALE_VERSION; 400 `membership_id` NOT_FOUND (not an active member). 404 unknown group. Audited.", body = PayGroupPeople),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn set_pay_group_attendance_reviewer(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayGroupPath>,
    ApiJson(input): ApiJson<PayGroupAttendanceReviewerInput>,
) -> Result<ApiJson<PayGroupPeople>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        pay_group_people::set_attendance_reviewer(
            &module(&state),
            &caller,
            &meta,
            path.pay_group_id,
            &input,
        )
        .await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/payroll/my-pay-groups",
    tag = "payroll",
    operation_id = "listMyPayGroups",
    responses(
        (status = 200, description = "The pay groups in which the caller himself is a payroll manager, with his role and its rights; empty for everybody else, also for whoever holds the payroll rights of the company. With VIEW he reads the group's runs: listPayGroups, listPayrollRuns and getPayrollMonthOverview then show his groups only. 403 for whoever is a manager of no group and may not read his own payslips either (payroll.payslip.read_own): read it as an empty list.", body = MyPayGroupList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_my_pay_groups(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<ApiJson<MyPayGroupList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        pay_group_people::mine(&module(&state), &caller).await?,
    ))
}
