//! The OpenAPI document generated from code (utoipa), served at `/openapi.json`.
//!
//! ADR-0005: `contracts/openapi.yaml` (hand-written) is the source of truth. This generated
//! document exists so CI can diff the two (`contracts/tools`, run by T-0013); it is not edited
//! by hand. Every schema in the YAML's `components.schemas` must be listed here (the wire
//! convention types too, even before an endpoint uses them), or the diff fails.

use axum::Json;
use utoipa::OpenApi;

use crate::error::{ErrorBody, ErrorResponse};
use crate::routes::health::{HealthResponse, HealthStatus};

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Datropix HR API",
        description = "The one public API used by the web and mobile apps (ADR-0005)."
    ),
    paths(crate::routes::health::health, openapi_json),
    components(schemas(
        HealthResponse,
        HealthStatus,
        ErrorResponse,
        ErrorBody,
        kernel::ErrorCode,
        kernel::FieldError,
        kernel::Money,
        kernel::CivilDate,
        kernel::HijriDate,
        kernel::CalendarSource,
        kernel::RecordedDate,
        kernel::Timestamp,
        kernel::PageInfo
    )),
    tags((name = "ops", description = "Operational endpoints (health, API description)."))
)]
pub struct ApiDoc;

#[utoipa::path(
    get,
    path = "/openapi.json",
    tag = "ops",
    operation_id = "getOpenApiDocument",
    responses(
        (status = 200, description = "The generated OpenAPI document.", body = Object),
        (status = "default", description = "Any error, in the standard error format.", body = ErrorResponse)
    )
)]
pub async fn openapi_json() -> Json<utoipa::openapi::OpenApi> {
    Json(ApiDoc::openapi())
}
