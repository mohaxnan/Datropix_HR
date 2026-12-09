//! Health probe for load balancers and monitoring (T-0035): the process runs AND the database
//! answers `SELECT 1` within 2 s (`db::Database::ping`). Otherwise 503.
//!
//! The probe runs on the api pool (`app_user`) outside any transaction, so `app.tenant_id` is
//! never set: it reads no tenant data (RLS would hide every tenant row anyway).

use axum::extract::State;
use kernel::{AppError, ErrorCode, FieldError};
use serde::Serialize;
use utoipa::ToSchema;

use crate::error::ApiError;
use crate::extract::ApiJson;
use crate::routes::AppState;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum HealthStatus {
    Ok,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct HealthResponse {
    pub status: HealthStatus,
    /// The build this server runs: the git commit SHA baked in at image build time (`APP_VERSION`),
    /// or `dev` for a local build. An identifier only, never free text.
    #[schema(pattern = r"^[0-9A-Za-z._-]{1,64}$")]
    pub version: String,
    /// The database answered the health query (an unavailable database is a 503, not a value here).
    pub database: HealthStatus,
}

#[utoipa::path(
    get,
    path = "/health",
    tag = "ops",
    operation_id = "getHealth",
    responses(
        (status = 200, description = "The service and its database are up.", body = HealthResponse),
        (status = 503, description = "The database is unavailable (details name the failed check).", body = crate::error::ErrorResponse),
        (status = "default", description = "Any error, in the standard error format.", body = crate::error::ErrorResponse)
    )
)]
pub async fn health(State(state): State<AppState>) -> Result<ApiJson<HealthResponse>, ApiError> {
    if state.database.ping().await.is_err() {
        // Fixed text only: the error's source could name the host or carry driver detail.
        tracing::warn!("database health check failed");
        return Err(database_unavailable().into());
    }
    Ok(ApiJson(HealthResponse {
        status: HealthStatus::Ok,
        version: crate::build_info::APP_VERSION.to_owned(),
        database: HealthStatus::Ok,
    }))
}

fn database_unavailable() -> AppError {
    AppError {
        code: ErrorCode::ServiceUnavailable,
        message: "A required service is unavailable. Retry later.".to_owned(),
        details: vec![FieldError {
            field: "database".to_owned(),
            code: "UNAVAILABLE".to_owned(),
        }],
    }
}
