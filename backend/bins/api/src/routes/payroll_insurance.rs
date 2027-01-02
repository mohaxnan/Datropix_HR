//! The employees and their social insurance (T-0291 S-B): `/v1/payroll/insurance/people`. Thin HTTP layer over
//! `payroll::insurance_people`.

use axum::extract::State;
use axum::response::Response;
use kernel::PageRequest;
use payroll::gosi::{GosiBasis, GosiRegime};
use payroll::insurance_people::{
    self, CaseFilter, InsuranceFilter, InsuranceIssue, InsurancePersonPage, NationalityGroup,
    RegisteredFilter,
};
use serde::Deserialize;
use utoipa::IntoParams;
use uuid::Uuid;

use crate::auth::{Authenticated, Meta};
use crate::error::{ApiError, ErrorResponse};
use crate::extract::{ApiJson, ApiQuery};
use crate::routes::AppState;
use crate::routes::payroll::module;
use crate::routes::reports::{XlsxWorkbook, xlsx_attachment};

fn caller(state: &AppState, principal: access::Principal) -> access::Caller<'_> {
    access::Caller {
        principal,
        access: state.access.as_ref(),
    }
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct InsurancePeopleQuery {
    /// 404 when the company has no such legal entity.
    pub legal_entity_id: Option<Uuid>,
    /// Part of the name or the employee number, at most 100 characters.
    pub q: Option<String>,
    #[param(inline)]
    pub nationality_group: Option<NationalityGroup>,
    #[param(inline)]
    pub regime: Option<GosiRegime>,
    /// As recorded for the month of the row.
    #[param(inline)]
    pub registered: Option<RegisteredFilter>,
    #[param(inline)]
    pub basis: Option<GosiBasis>,
    /// As recorded for the month of the row.
    #[param(inline)]
    pub case: Option<CaseFilter>,
    /// Only employees with this remark.
    #[param(inline)]
    pub issue: Option<InsuranceIssue>,
    /// Items per page (1-200, default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page; omit for the first page.
    pub cursor: Option<String>,
}

/// The filters of the list, for its file.
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct InsurancePeopleFileQuery {
    /// 404 when the company has no such legal entity.
    pub legal_entity_id: Option<Uuid>,
    /// Part of the name or the employee number, at most 100 characters.
    pub q: Option<String>,
    #[param(inline)]
    pub nationality_group: Option<NationalityGroup>,
    #[param(inline)]
    pub regime: Option<GosiRegime>,
    /// As recorded for the month of the row.
    #[param(inline)]
    pub registered: Option<RegisteredFilter>,
    #[param(inline)]
    pub basis: Option<GosiBasis>,
    /// As recorded for the month of the row.
    #[param(inline)]
    pub case: Option<CaseFilter>,
    /// Only employees with this remark.
    #[param(inline)]
    pub issue: Option<InsuranceIssue>,
}

/// The filter of either query.
macro_rules! insurance_filter {
    ($query:expr) => {
        InsuranceFilter {
            legal_entity_id: $query.legal_entity_id,
            q: $query.q,
            nationality_group: $query.nationality_group,
            regime: $query.regime,
            registered: $query.registered,
            basis: $query.basis,
            case: $query.case,
            issue: $query.issue,
        }
    };
}

#[utoipa::path(
    get,
    path = "/v1/payroll/insurance/people",
    tag = "payroll",
    operation_id = "listInsurancePeople",
    params(InsurancePeopleQuery),
    responses(
        (status = 200, description = "The employees and what social insurance takes of each in the month his pay group runs next, by the rule of that run. Needs payroll.run.read, or a role in a pay group for the employees it pays. Who is in no next run stands with the first month his group still owes him, only for readers with payroll.run.manage or people.employee.read for the whole company; to others he is not shown. 404 unknown `legal_entity_id`; 400 `q` TOO_LONG, `cursor` INVALID_VALUE (the list changed: begin again). Audited when identity numbers are shown.", body = InsurancePersonPage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_insurance_people(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiQuery(query): ApiQuery<InsurancePeopleQuery>,
) -> Result<ApiJson<InsurancePersonPage>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let filter = insurance_filter!(query);
    let caller = caller(&state, principal);
    Ok(ApiJson(
        insurance_people::list(&module(&state), &caller, &meta, &filter, &page).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/payroll/insurance/people/export",
    tag = "payroll",
    operation_id = "exportInsurancePeople",
    params(InsurancePeopleFileQuery),
    responses(
        (status = 200, description = "The same employees in the same order as an Excel workbook (attachment, not cached). Needs payroll.run.export beside the right to read the list, or a role in a pay group that exports. 404 unknown `legal_entity_id`; 400 `q` TOO_LONG, `legal_entity_id` TOO_MANY_ROWS above 20000 employees. Audited.", content_type = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", body = XlsxWorkbook),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn export_insurance_people(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiQuery(query): ApiQuery<InsurancePeopleFileQuery>,
) -> Result<Response, ApiError> {
    let filter = insurance_filter!(query);
    let caller = caller(&state, principal);
    let file = reports::insurance_people::export(&module(&state), &caller, &meta, &filter).await?;
    xlsx_attachment(&file.file_name, file.bytes)
}
