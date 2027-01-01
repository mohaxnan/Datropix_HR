//! Notes of the payroll team on one person in one run (T-0280 S5). Thin HTTP layer over `payroll::run_notes`.

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;
use payroll::run_note_files;
use payroll::run_notes::{
    self, NotePlace, PayrollRunNote, PayrollRunNoteInput, PayrollRunNoteList, PayrollRunNotePatch,
};
use serde::Deserialize;
use utoipa::IntoParams;
use uuid::Uuid;

use crate::auth::{Authenticated, Meta};
use crate::error::{ApiError, ErrorResponse};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::routes::AppState;
use crate::routes::letters::PdfDocument;
use crate::routes::me::{PdfQuery, pdf_response};
use crate::routes::payroll::{PayrollRunEmployeePath, PayrollRunPath, caller, module};
use crate::routes::reports::{XlsxWorkbook, xlsx_attachment};

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct PayrollRunNotePath {
    pub run_id: Uuid,
    pub employee_id: Uuid,
    pub note_id: Uuid,
}

impl PayrollRunNotePath {
    fn place(&self) -> NotePlace {
        NotePlace {
            run_id: self.run_id,
            employee_id: self.employee_id,
        }
    }
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct DeletePayrollRunNoteQuery {
    /// The `version` that was read.
    pub expected_version: i32,
}

#[utoipa::path(
    get,
    path = "/v1/payroll/runs/{run_id}/employees/{employee_id}/notes",
    tag = "payroll",
    operation_id = "listPayrollRunNotes",
    params(PayrollRunEmployeePath),
    responses(
        (status = 200, description = "His notes in this run.", body = PayrollRunNoteList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_payroll_run_notes(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<PayrollRunEmployeePath>,
) -> Result<ApiJson<PayrollRunNoteList>, ApiError> {
    let caller = caller(&state, principal);
    let place = NotePlace {
        run_id: path.run_id,
        employee_id: path.employee_id,
    };
    Ok(ApiJson(
        run_notes::list(&module(&state), &caller, place).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/payroll/runs/{run_id}/employees/{employee_id}/notes",
    tag = "payroll",
    operation_id = "createPayrollRunNote",
    params(PayrollRunEmployeePath),
    request_body = PayrollRunNoteInput,
    responses(
        (status = 201, description = "The new note.", body = PayrollRunNote),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_payroll_run_note(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayrollRunEmployeePath>,
    ApiJson(input): ApiJson<PayrollRunNoteInput>,
) -> Result<(StatusCode, ApiJson<PayrollRunNote>), ApiError> {
    let caller = caller(&state, principal);
    let place = NotePlace {
        run_id: path.run_id,
        employee_id: path.employee_id,
    };
    let note = run_notes::create(&module(&state), &caller, &meta, place, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(note)))
}

#[utoipa::path(
    patch,
    path = "/v1/payroll/runs/{run_id}/employees/{employee_id}/notes/{note_id}",
    tag = "payroll",
    operation_id = "updatePayrollRunNote",
    params(PayrollRunNotePath),
    request_body = PayrollRunNotePatch,
    responses(
        (status = 200, description = "The note after the change.", body = PayrollRunNote),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn update_payroll_run_note(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayrollRunNotePath>,
    ApiJson(input): ApiJson<PayrollRunNotePatch>,
) -> Result<ApiJson<PayrollRunNote>, ApiError> {
    let caller = caller(&state, principal);
    let module = module(&state);
    let (place, id) = (path.place(), path.note_id);
    Ok(ApiJson(
        run_notes::update(&module, &caller, &meta, place, id, &input).await?,
    ))
}

#[utoipa::path(
    delete,
    path = "/v1/payroll/runs/{run_id}/employees/{employee_id}/notes/{note_id}",
    tag = "payroll",
    operation_id = "deletePayrollRunNote",
    params(PayrollRunNotePath, DeletePayrollRunNoteQuery),
    responses(
        (status = 204, description = "Deleted."),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn delete_payroll_run_note(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayrollRunNotePath>,
    ApiQuery(query): ApiQuery<DeletePayrollRunNoteQuery>,
) -> Result<StatusCode, ApiError> {
    let caller = caller(&state, principal);
    let module = module(&state);
    let version = query.expected_version;
    run_notes::delete(&module, &caller, &meta, path.place(), path.note_id, version).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get,
    path = "/v1/payroll/runs/{run_id}/notes/xlsx",
    tag = "payroll",
    operation_id = "downloadPayrollRunNotes",
    params(PayrollRunPath, PdfQuery),
    responses(
        (status = 200, description = "The notes of the run as an Excel workbook (attachment, not cached).", content_type = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", body = XlsxWorkbook),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn download_payroll_run_notes(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayrollRunPath>,
    ApiQuery(query): ApiQuery<PdfQuery>,
) -> Result<Response, ApiError> {
    let caller = caller(&state, principal);
    let language = query.language.unwrap_or_default();
    let file = run_note_files::xlsx(&module(&state), &caller, &meta, path.run_id, language).await?;
    xlsx_attachment(&file.file_name, file.bytes)
}

#[utoipa::path(
    get,
    path = "/v1/payroll/runs/{run_id}/notes/pdf",
    tag = "payroll",
    operation_id = "downloadPayrollRunNotesPdf",
    params(PayrollRunPath, PdfQuery),
    responses(
        (status = 200, description = "The notes of the run as a PDF (attachment, not cached).", content_type = "application/pdf", body = PdfDocument),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn download_payroll_run_notes_pdf(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<PayrollRunPath>,
    ApiQuery(query): ApiQuery<PdfQuery>,
) -> Result<Response, ApiError> {
    let caller = caller(&state, principal);
    let language = query.language.unwrap_or_default();
    let file = run_note_files::pdf(&module(&state), &caller, &meta, path.run_id, language).await?;
    pdf_response(file)
}
