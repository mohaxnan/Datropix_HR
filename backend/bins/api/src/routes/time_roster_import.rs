//! T-0262 slice 2: the roster from an Excel file (`attendance::roster_import`). HTTP only: the right is
//! checked before the body is read, the body is read with the files module's limit and timeout
//! (`files::receive`), every rule is in the module. Nothing is published and the file is not kept.

use attendance::roster_import::{self, RosterImportResult};
use axum::body::Body;
use axum::extract::State;
use axum::response::Response;

use crate::auth::{Authenticated, Meta};
use crate::error::{ApiError, ErrorResponse};
use crate::extract::ApiJson;
use crate::routes::AppState;
use crate::routes::files::{FileContent, receive};
use crate::routes::reports::{XlsxWorkbook, xlsx_attachment};
use crate::routes::time::{caller, time_module};

#[utoipa::path(
    get,
    path = "/v1/time/roster/import/template",
    tag = "time",
    operation_id = "downloadRosterImportTemplate",
    responses(
        (status = 200, description = "The Excel template of the roster: the columns employee code, date and pattern, and the company's active patterns as a list (attachment, not cached). Needs time.roster.assign.", content_type = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", body = XlsxWorkbook),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn download_roster_import_template(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
) -> Result<Response, ApiError> {
    let caller = caller(&state, principal);
    let file = roster_import::template(&time_module(&state), &caller).await?;
    xlsx_attachment(&file.file_name, file.bytes)
}

#[utoipa::path(
    post,
    path = "/v1/time/roster/import",
    tag = "time",
    operation_id = "importRosterFile",
    request_body(content = FileContent, content_type = "application/octet-stream"),
    responses(
        (status = 200, description = "Every good row is now a DRAFT change of one day (a one-day draft of the same employee and date is replaced); nothing is published. Rejected rows are listed with their problems; downloadRejectedRosterRows gives them as a file. Needs time.roster.assign (403 before the file is read). The file as a whole: 413 `file` TOO_LARGE; 415 `file` NOT_XLSX (not an .xlsx, whatever its name) or MACROS_NOT_ALLOWED (macros, ActiveX or embedded objects); 400 `file` EMPTY_FILE, TOO_MANY_ROWS (more than 1000 rows), MISSING_COLUMNS or REPEATED_COLUMNS. Audited (counts).", body = RosterImportResult),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn import_roster_file(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    body: Body,
) -> Result<ApiJson<RosterImportResult>, ApiError> {
    let (caller, module) = (caller(&state, principal), time_module(&state));
    roster_import::begin(&module, &caller).await?;
    let file = receive(body, roster_import::max_file(), roster_import::too_large).await?;
    Ok(ApiJson(
        roster_import::import(&module, &caller, &meta, file).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/time/roster/import/rejected",
    tag = "time",
    operation_id = "downloadRejectedRosterRows",
    request_body(content = FileContent, content_type = "application/octet-stream"),
    responses(
        (status = 200, description = "The rejected rows of this file as an Excel file, as typed, each with its reason in Arabic as the last column (attachment, not cached). The same check as importRosterFile, so after an import of the same file these are the rows it did not write. Nothing is written. Needs time.roster.assign; the same refusals of the file as a whole.", content_type = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", body = XlsxWorkbook),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn download_rejected_roster_rows(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    body: Body,
) -> Result<Response, ApiError> {
    let (caller, module) = (caller(&state, principal), time_module(&state));
    roster_import::begin(&module, &caller).await?;
    let file = receive(body, roster_import::max_file(), roster_import::too_large).await?;
    let rejected = roster_import::rejected(&module, &caller, file).await?;
    xlsx_attachment(&rejected.file_name, rejected.bytes)
}
