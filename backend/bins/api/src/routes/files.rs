//! `/v1/files/*`: uploaded files (T-0111). Thin HTTP layer: every rule lives in the `files` crate,
//! and the module that owns the record decides who may attach, open or remove. The bytes pass
//! through here in both directions (why: `crates/files/README.md`), with the declared size as the
//! limit and a time limit on slow senders.

use std::time::Duration;

use ::files::content::{attachment_header, too_large};
use ::files::{FileLink, FileList, FileRecord, NewFileInput};
use access::Caller;
use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use kernel::{AppError, ErrorCode};
use serde::Deserialize;
use utoipa::openapi::RefOr;
use utoipa::openapi::schema::{KnownFormat, ObjectBuilder, Schema, SchemaFormat, Type};
use utoipa::{IntoParams, PartialSchema, ToSchema};
use uuid::Uuid;

use crate::auth::{Authenticated, Meta};
use crate::error::{ApiError, ErrorResponse};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::routes::AppState;
use crate::routes::auth::MaybeSession;

/// 10 MiB in this time is about 0.7 Mbit/s; a slower sender gives its place to others.
const RECEIVE_TIMEOUT: Duration = Duration::from_secs(120);

fn caller(state: &AppState, principal: access::Principal) -> Caller<'_> {
    Caller {
        principal,
        access: state.access.as_ref(),
    }
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct FilePath {
    pub file_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
pub struct FileLinkPath {
    /// The last part of the link's `url`.
    pub token: String,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct FileQuery {
    /// Code of the kind of record.
    pub owner_type: String,
    /// Id of the record.
    pub owner_id: Uuid,
}

/// The one kind of record whose files the session may open: a new hire's (T-0264) opens only his
/// papers, whatever file id he sends; every other session is judged by the owning module alone.
fn only_kind(session: &MaybeSession) -> Option<&'static str> {
    session
        .0
        .as_ref()
        .is_some_and(|session| session.membership_kind == identity::MembershipKind::Prehire)
        .then_some(people::prehire::papers::PREHIRE_PAPER)
}

/// The bytes of a file. Documentation type only: the handlers read and write them themselves.
#[derive(Debug)]
pub struct FileContent;

impl PartialSchema for FileContent {
    fn schema() -> RefOr<Schema> {
        ObjectBuilder::new()
            .schema_type(Type::String)
            .format(Some(SchemaFormat::KnownFormat(KnownFormat::Binary)))
            .description(Some("The bytes of a file."))
            .into()
    }
}
impl ToSchema for FileContent {}

#[utoipa::path(
    get,
    path = "/v1/files",
    tag = "files",
    operation_id = "listFiles",
    params(FileQuery),
    responses(
        (status = 200, description = "The files of one record, oldest first. 403 when the caller may not see the record's files.", body = FileList),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn list_files(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiQuery(query): ApiQuery<FileQuery>,
) -> Result<ApiJson<FileList>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        state
            .files
            .list(&caller, &query.owner_type, query.owner_id)
            .await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/files",
    tag = "files",
    operation_id = "registerFile",
    request_body = NewFileInput,
    responses(
        (status = 201, description = "Registered (AWAITING_UPLOAD): send the bytes next.", body = FileRecord),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn register_file(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiJson(input): ApiJson<NewFileInput>,
) -> Result<(StatusCode, ApiJson<FileRecord>), ApiError> {
    let caller = caller(&state, principal);
    let record = state.files.register(&caller, &meta, &input).await?;
    Ok((StatusCode::CREATED, ApiJson(record)))
}

#[utoipa::path(
    get,
    path = "/v1/files/{file_id}",
    tag = "files",
    operation_id = "getFile",
    params(FilePath),
    responses(
        (status = 200, description = "One file (ask again while it is QUARANTINED).", body = FileRecord),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn get_file(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    ApiPath(path): ApiPath<FilePath>,
) -> Result<ApiJson<FileRecord>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(state.files.get(&caller, path.file_id).await?))
}

#[utoipa::path(
    delete,
    path = "/v1/files/{file_id}",
    tag = "files",
    operation_id = "removeFile",
    params(FilePath),
    responses(
        (status = 204, description = "Removed."),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn remove_file(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<FilePath>,
) -> Result<StatusCode, ApiError> {
    let caller = caller(&state, principal);
    state.files.remove(&caller, &meta, path.file_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    put,
    path = "/v1/files/{file_id}/content",
    tag = "files",
    operation_id = "uploadFileContent",
    params(FilePath),
    request_body(content = FileContent, content_type = "application/octet-stream"),
    responses(
        (status = 200, description = "Received; QUARANTINED until it is checked.", body = FileRecord),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn upload_file_content(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<FilePath>,
    body: Body,
) -> Result<ApiJson<FileRecord>, ApiError> {
    let caller = caller(&state, principal);
    let pending = state.files.begin_upload(&caller, path.file_id).await?;
    let bytes = receive(body, pending.size(), too_large).await?;
    let record = state
        .files
        .finish_upload(&caller, &meta, pending, &bytes)
        .await?;
    Ok(ApiJson(record))
}

#[utoipa::path(
    post,
    path = "/v1/files/{file_id}/check",
    tag = "files",
    operation_id = "checkFileAgain",
    params(FilePath),
    responses(
        (status = 200, description = "The file is being checked again (QUARANTINED), or as it is when it is already being checked or CLEAN.", body = FileRecord),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn check_file_again(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    ApiPath(path): ApiPath<FilePath>,
) -> Result<ApiJson<FileRecord>, ApiError> {
    let caller = caller(&state, principal);
    Ok(ApiJson(
        state
            .files
            .check_again(&caller, &meta, path.file_id)
            .await?,
    ))
}

#[utoipa::path(
    post,
    path = "/v1/files/{file_id}/links",
    tag = "files",
    operation_id = "createFileLink",
    params(FilePath),
    responses(
        (status = 201, description = "A download link for the caller, for 60 seconds.", body = FileLink),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn create_file_link(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    session: MaybeSession,
    ApiPath(path): ApiPath<FilePath>,
) -> Result<(StatusCode, ApiJson<FileLink>), ApiError> {
    let caller = caller(&state, principal);
    let link = match only_kind(&session) {
        Some(owner_type) => {
            state
                .files
                .create_link_of(&caller, path.file_id, owner_type)
                .await?
        }
        None => state.files.create_link(&caller, path.file_id).await?,
    };
    Ok((StatusCode::CREATED, ApiJson(link)))
}

#[utoipa::path(
    get,
    path = "/v1/files/links/{token}",
    tag = "files",
    operation_id = "openFileLink",
    params(FileLinkPath),
    responses(
        (status = 200, description = "The file (attachment, not cached; `Content-Type` is the file's own type). 404 for another person, another company and an expired link.", content_type = "application/octet-stream", body = FileContent),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn open_file_link(
    State(state): State<AppState>,
    Authenticated(principal): Authenticated,
    Meta(meta): Meta,
    session: MaybeSession,
    ApiPath(path): ApiPath<FileLinkPath>,
) -> Result<Response, ApiError> {
    let caller = caller(&state, principal);
    let file = match only_kind(&session) {
        Some(owner_type) => {
            state
                .files
                .open_link_of(&caller, &meta, &path.token, owner_type)
                .await?
        }
        None => state.files.open_link(&caller, &meta, &path.token).await?,
    };
    let value =
        |text: &str| HeaderValue::from_str(text).map_err(|_| ApiError(AppError::internal()));
    Ok((
        [
            (header::CONTENT_TYPE, value(&file.content_type)?),
            (
                header::CONTENT_DISPOSITION,
                value(&attachment_header(&file.file_name, &file.content_type))?,
            ),
            (
                header::CACHE_CONTROL,
                HeaderValue::from_static("private, no-store"),
            ),
            (
                header::X_CONTENT_TYPE_OPTIONS,
                HeaderValue::from_static("nosniff"),
            ),
            (
                header::CONTENT_SECURITY_POLICY,
                HeaderValue::from_static("default-src 'none'; sandbox"),
            ),
        ],
        file.bytes,
    )
        .into_response())
}

/// Reads at most `size` bytes within [`RECEIVE_TIMEOUT`]; more is refused with `refusal`. Fewer bytes are
/// judged by the crate. Also receives the entry file of a payroll run (T-0170).
pub(super) async fn receive(
    body: Body,
    size: usize,
    refusal: fn() -> AppError,
) -> Result<Vec<u8>, ApiError> {
    match tokio::time::timeout(RECEIVE_TIMEOUT, axum::body::to_bytes(body, size)).await {
        Ok(Ok(bytes)) => Ok(bytes.into()),
        Ok(Err(error)) if over_limit(&error) => Err(ApiError(refusal())),
        // The connection broke; whoever is still there may send the file again.
        Ok(Err(_)) => Err(ApiError(AppError::new(
            ErrorCode::ValidationFailed,
            "The content did not arrive completely.",
        ))),
        Err(_) => Err(ApiError(AppError::new(
            ErrorCode::ServiceUnavailable,
            "The content arrived too slowly. Retry.",
        ))),
    }
}

fn over_limit(error: &axum::Error) -> bool {
    let mut cause = std::error::Error::source(error);
    while let Some(inner) = cause {
        if inner.is::<http_body_util::LengthLimitError>() {
            return true;
        }
        cause = inner.source();
    }
    false
}
