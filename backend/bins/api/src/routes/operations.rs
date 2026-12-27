//! Queued operations (T-0244 S4): `GET /v1/operations/{operation_id}`, and the request side shared by
//! every endpoint that can queue its action: `Prefer: respond-async` with an `Idempotency-Key` →
//! `202` with the operation, `Retry-After`, `Location`. Thin HTTP layer: who may start and read an
//! operation, and what the job does, live in the module of the action (`payroll::run_operations`).

use access::Caller;
use axum::extract::State;
use axum::http::header::{LOCATION, RETRY_AFTER};
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use kernel::{AppError, ErrorCode, FieldError, PageRequest, Timestamp};
use payroll::payslip_files::PayslipFilePage;
use payroll::run_operations::{
    IDEMPOTENCY_KEY_FIELD, IDEMPOTENCY_KEY_REUSED, Operation, OperationStatus,
};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::auth::Authenticated;
use crate::error::{ApiError, ErrorResponse};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::routes::AppState;
use crate::routes::me_punch::IDEMPOTENCY_KEY_HEADER;

/// How long a client waits before it reads the operation again (seconds).
const RETRY_AFTER_SECONDS: &str = "2";
const PREFER: HeaderName = HeaderName::from_static("prefer");
const PREFERENCE_APPLIED: HeaderName = HeaderName::from_static("preference-applied");
const RESPOND_ASYNC: &str = "respond-async";

/// Where an operation stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AsyncOperationStatus {
    /// Waiting for the worker (also between two attempts).
    Queued,
    Running,
    Succeeded,
    Failed,
}

/// A long action queued with an `Idempotency-Key` (T-0244 S4). Read it again with
/// getAsyncOperation until `status` is SUCCEEDED or FAILED.
#[derive(Debug, Serialize, ToSchema)]
pub struct AsyncOperation {
    pub operation_id: Uuid,
    /// The action: `payroll.run.calculate`, `payroll.run.review`, `payroll.run.lock`, `payroll.run.reopen` or
    /// `payroll.run.payslip_files` (its files: listAsyncOperationFiles).
    pub kind: String,
    pub status: AsyncOperationStatus,
    /// The record acted on (the payroll run).
    pub subject_id: Uuid,
    /// SUCCEEDED: what the record became (a payroll run: its status, e.g. CALCULATED); read the record again.
    #[schema(required = true)]
    pub outcome: Option<String>,
    /// FAILED: the `code` the synchronous call would have answered in the standard error format (e.g. CONFLICT,
    /// FORBIDDEN, NOT_FOUND), or JOB_FAILED when the worker could not finish it (try again with a new key).
    #[schema(required = true)]
    pub error_code: Option<String>,
    /// FAILED: the field details of that error (`field` + `code`, e.g. `status` NOT_CALCULATED), at most 50.
    pub error_details: Vec<FieldError>,
    pub created_at: Timestamp,
    #[schema(required = true)]
    pub started_at: Option<Timestamp>,
    #[schema(required = true)]
    pub finished_at: Option<Timestamp>,
}

impl From<Operation> for AsyncOperation {
    fn from(operation: Operation) -> Self {
        AsyncOperation {
            operation_id: operation.id,
            kind: operation.kind,
            status: match operation.status {
                OperationStatus::Queued => AsyncOperationStatus::Queued,
                OperationStatus::Running => AsyncOperationStatus::Running,
                OperationStatus::Succeeded => AsyncOperationStatus::Succeeded,
                OperationStatus::Failed => AsyncOperationStatus::Failed,
            },
            subject_id: operation.subject_id,
            outcome: operation.outcome,
            error_code: operation.error_code,
            error_details: operation.error_details,
            created_at: Timestamp::from_datetime(operation.created_at),
            started_at: operation.started_at.map(Timestamp::from_datetime),
            finished_at: operation.finished_at.map(Timestamp::from_datetime),
        }
    }
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct OperationPath {
    pub operation_id: Uuid,
}

fn invalid(field: &str, code: &str) -> AppError {
    AppError::validation(vec![FieldError {
        field: field.to_owned(),
        code: code.to_owned(),
    }])
}

/// The idempotency key when the client asks for the queued form, None for the synchronous form.
/// `Prefer: respond-async` needs a uuid `Idempotency-Key` (400 `idempotency_key` REQUIRED /
/// INVALID_VALUE); a key without that preference is refused (400 `prefer` REQUIRED), so nobody takes a
/// synchronous call for one that cannot run twice.
pub fn queued_key(headers: &HeaderMap) -> Result<Option<Uuid>, ApiError> {
    let wants_async = headers.get_all(PREFER).iter().any(|value| {
        value.to_str().is_ok_and(|text| {
            text.split(',')
                .any(|token| token.trim().eq_ignore_ascii_case(RESPOND_ASYNC))
        })
    });
    let key = headers.get(IDEMPOTENCY_KEY_HEADER);
    match (wants_async, key) {
        (false, None) => Ok(None),
        (false, Some(_)) => Err(invalid("prefer", "REQUIRED").into()),
        (true, None) => Err(invalid(IDEMPOTENCY_KEY_FIELD, "REQUIRED").into()),
        (true, Some(value)) => value
            .to_str()
            .ok()
            .and_then(|text| Uuid::try_parse(text.trim()).ok())
            .map(Some)
            .ok_or_else(|| invalid(IDEMPOTENCY_KEY_FIELD, "INVALID_VALUE").into()),
    }
}

/// The answer to a queued request: 202 with the operation (also when the key started it earlier),
/// or 422 `idempotency_key` IDEMPOTENCY_KEY_REUSED in the standard error format.
pub fn accepted(started: Result<Operation, AppError>) -> Result<Response, ApiError> {
    let operation = match started {
        Ok(operation) => operation,
        Err(error) if is_key_reused(&error) => {
            let mut response = ApiError(error).into_response();
            *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
            return Ok(response);
        }
        Err(error) => return Err(error.into()),
    };
    let location = HeaderValue::from_str(&format!("/v1/operations/{}", operation.id))
        .map_err(|_| AppError::internal())?;
    let mut response = (
        StatusCode::ACCEPTED,
        ApiJson(AsyncOperation::from(operation)),
    )
        .into_response();
    let headers = response.headers_mut();
    headers.insert(RETRY_AFTER, HeaderValue::from_static(RETRY_AFTER_SECONDS));
    headers.insert(PREFERENCE_APPLIED, HeaderValue::from_static(RESPOND_ASYNC));
    headers.insert(LOCATION, location);
    Ok(response)
}

fn is_key_reused(error: &AppError) -> bool {
    error.code == ErrorCode::ValidationFailed
        && error
            .details
            .iter()
            .any(|detail| detail.code == IDEMPOTENCY_KEY_REUSED)
}

#[utoipa::path(
    get,
    path = "/v1/operations/{operation_id}",
    tag = "operations",
    operation_id = "getAsyncOperation",
    params(OperationPath),
    responses(
        (status = 200, description = "The operation. While it is QUEUED or RUNNING the answer carries `Retry-After` (seconds): read it again then. SUCCEEDED: `outcome` says what the record became; FAILED: `error_code` + `error_details` are what the synchronous call would have answered, and the record is as that refusal left it. The member who asked reads his own; anyone else needs the read right of the action's module (payroll: payroll.run.read). 404 otherwise, also for an unknown id or another company's.", body = AsyncOperation),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_async_operation(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<OperationPath>,
) -> Result<Response, ApiError> {
    let caller = Caller {
        principal,
        access: state.access.as_ref(),
    };
    let module = crate::routes::payroll::module(&state);
    let operation = payroll::run_operations::read(&module, &caller, path.operation_id).await?;
    let finished = operation.status.is_finished();
    let mut response = ApiJson(AsyncOperation::from(operation)).into_response();
    if !finished {
        response
            .headers_mut()
            .insert(RETRY_AFTER, HeaderValue::from_static(RETRY_AFTER_SECONDS));
    }
    Ok(response)
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct OperationFilesQuery {
    /// Page size, 1–200 (default 50).
    #[param(minimum = 1, maximum = 200)]
    pub limit: Option<u32>,
    /// `page.next_cursor` of the previous page; omit for the first page.
    pub cursor: Option<String>,
}

#[utoipa::path(
    get,
    path = "/v1/operations/{operation_id}/files",
    tag = "operations",
    operation_id = "listAsyncOperationFiles",
    params(OperationPath, OperationFilesQuery),
    responses(
        (status = 200, description = "The files an operation made, by employee code (T-0244 S4: the payslip PDFs of a run, `payroll.run.payslip_files`), also while it is still RUNNING (the files made so far). Open one with createFileLink: a link for the caller only, valid a few minutes, checked again when it is opened. A file whose run was calculated again since (`current` false) no longer opens (409 `status` RECALCULATED); every file is removed at `expires_at` (7 days after the operation was asked for). Needs `payroll.run.read` company-wide, as one payslip's PDF; 404 otherwise, also for an unknown id, another kind of operation or another company's. 400 `cursor` INVALID_VALUE.", body = PayslipFilePage),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_async_operation_files(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<OperationPath>,
    ApiQuery(query): ApiQuery<OperationFilesQuery>,
) -> Result<ApiJson<PayslipFilePage>, ApiError> {
    let page = PageRequest::new(query.limit, query.cursor)?;
    let caller = Caller {
        principal,
        access: state.access.as_ref(),
    };
    let module = crate::routes::payroll::module(&state);
    Ok(ApiJson(
        payroll::payslip_files::list(&module, &caller, path.operation_id, &page).await?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(pairs: &[(&'static str, &str)]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for (name, value) in pairs {
            headers.append(*name, HeaderValue::from_str(value).unwrap());
        }
        headers
    }

    fn field_code(error: ApiError) -> (String, String) {
        let detail = error.0.details.into_iter().next().unwrap();
        (detail.field, detail.code)
    }

    #[test]
    fn the_queued_form_needs_both_headers() {
        let id = Uuid::now_v7();
        let text = id.to_string();
        let key = text.as_str();
        assert_eq!(queued_key(&HeaderMap::new()).unwrap(), None);
        assert_eq!(
            queued_key(&headers(&[
                ("prefer", "respond-async"),
                ("idempotency-key", key)
            ]))
            .unwrap(),
            Some(id)
        );
        assert_eq!(
            queued_key(&headers(&[
                ("prefer", "wait=10, Respond-Async"),
                ("idempotency-key", key)
            ]))
            .unwrap(),
            Some(id)
        );
        let missing = queued_key(&headers(&[("prefer", "respond-async")])).unwrap_err();
        assert_eq!(
            field_code(missing),
            ("idempotency_key".into(), "REQUIRED".into())
        );
        let bad = queued_key(&headers(&[
            ("prefer", "respond-async"),
            ("idempotency-key", "x"),
        ]))
        .unwrap_err();
        assert_eq!(
            field_code(bad),
            ("idempotency_key".into(), "INVALID_VALUE".into())
        );
        let no_prefer = queued_key(&headers(&[("idempotency-key", key)])).unwrap_err();
        assert_eq!(field_code(no_prefer), ("prefer".into(), "REQUIRED".into()));
        let other = queued_key(&headers(&[
            ("prefer", "return=minimal"),
            ("idempotency-key", key),
        ]))
        .unwrap_err();
        assert_eq!(field_code(other), ("prefer".into(), "REQUIRED".into()));
    }

    #[test]
    fn a_reused_key_is_a_422_in_the_standard_format() {
        let reused = AppError {
            code: ErrorCode::ValidationFailed,
            message: "reused".into(),
            details: vec![FieldError {
                field: IDEMPOTENCY_KEY_FIELD.into(),
                code: IDEMPOTENCY_KEY_REUSED.into(),
            }],
        };
        let response = accepted(Err(reused)).unwrap();
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let other = accepted(Err(AppError::not_found())).unwrap_err();
        assert_eq!(other.0.code, ErrorCode::NotFound);
    }
}
