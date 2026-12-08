//! Rendering `kernel::AppError` as the one JSON error format:
//!
//! ```json
//! {"error": {"code": "NOT_FOUND", "message": "...", "request_id": "...", "details": []}}
//! ```

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use kernel::{AppError, ErrorCode, FieldError, RequestId};
use serde::Serialize;
use utoipa::ToSchema;

tokio::task_local! {
    /// The current request's ID, set by the request middleware for the whole handler call so
    /// error bodies can include it without threading it through every function.
    pub(crate) static CURRENT_REQUEST_ID: RequestId;
}

/// The error response body for every non-2xx response.
#[derive(Debug, Serialize, ToSchema)]
pub struct ErrorResponse {
    pub error: ErrorBody,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ErrorBody {
    /// Stable machine code; the UI translates it (ADR-0005 rule 8).
    pub code: ErrorCode,
    /// Developer-facing English text. Never contains personal data.
    pub message: String,
    /// Same value as the `x-request-id` response header; quote it when reporting a problem.
    /// Always present; null only if the error was produced outside a request.
    #[schema(required = true)]
    pub request_id: Option<String>,
    /// Field-level problems (validation errors); empty otherwise.
    pub details: Vec<FieldError>,
}

/// The error type handlers return. Wraps `kernel::AppError` so it can implement `IntoResponse`.
#[derive(Debug)]
pub struct ApiError(pub AppError);

impl From<AppError> for ApiError {
    fn from(error: AppError) -> Self {
        ApiError(error)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let AppError {
            code,
            message,
            details,
        } = self.0;
        let status =
            StatusCode::from_u16(code.http_status()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        if status.is_server_error() {
            tracing::error!(code = ?code, "request failed with a server error");
        } else {
            tracing::info!(code = ?code, "request rejected");
        }
        let request_id = CURRENT_REQUEST_ID
            .try_with(|id| id.as_str().to_owned())
            .ok();
        let body = ErrorResponse {
            error: ErrorBody {
                code,
                message,
                request_id,
                details,
            },
        };
        (status, crate::extract::ApiJson(body)).into_response()
    }
}

/// Fallback for paths that match no route.
pub async fn not_found() -> ApiError {
    AppError::not_found().into()
}

/// Fallback for a known path called with an unsupported method.
pub async fn method_not_allowed() -> ApiError {
    AppError::method_not_allowed().into()
}
