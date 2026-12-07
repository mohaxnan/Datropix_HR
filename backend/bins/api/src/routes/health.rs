//! Liveness probe for load balancers and monitoring. No database check yet (T-0009 adds DB).

use axum::Json;
use serde::Serialize;
use utoipa::ToSchema;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum HealthStatus {
    Ok,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct HealthResponse {
    pub status: HealthStatus,
    /// Server build version.
    pub version: String,
}

#[utoipa::path(
    get,
    path = "/health",
    tag = "ops",
    operation_id = "getHealth",
    responses(
        (status = 200, description = "The service is running.", body = HealthResponse),
        (status = "default", description = "Any error, in the standard error format.", body = crate::error::ErrorResponse)
    )
)]
pub async fn health() -> Json<HealthResponse> {
    Json(HealthResponse {
        status: HealthStatus::Ok,
        version: env!("CARGO_PKG_VERSION").to_owned(),
    })
}
