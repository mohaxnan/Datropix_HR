//! The OpenAPI document generated from code (utoipa), served at `/openapi.json`.
//!
//! ADR-0005: `contracts/openapi.yaml` (hand-written) is the source of truth. This generated
//! document exists so CI can diff the two (`contracts/tools`); it is not edited by hand.
//! Paths come from the routes registered in [`crate::routes::documented`] (T-0031), so a route
//! cannot be served without appearing here. Every schema in the YAML's `components.schemas`
//! must be listed below (the wire convention types too, even before an endpoint uses them), or
//! the diff fails.

use axum::extract::State;
use utoipa::OpenApi;

use crate::error::{ErrorBody, ErrorResponse};
use crate::extract::ApiJson;
use crate::routes::AppState;
use crate::routes::health::{HealthResponse, HealthStatus};

/// Document-level parts: info, shared schemas, tags. Paths are added by the router.
#[derive(OpenApi)]
#[openapi(
    info(
        title = "Datropix HR API",
        description = "The one public API used by the web and mobile apps (ADR-0005)."
    ),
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
    tags(
        (name = "ops", description = "Operational endpoints (health, API description)."),
        (name = "tenancy", description = "Company profile, legal entities, settings and feature flags."),
        (name = "audit", description = "The append-only audit log."),
        (name = "access", description = "Roles, permissions, role assignments and the company's users."),
        (name = "auth", description = "Sign-in through Keycloak, the session, company switch and sign-out.")
    )
)]
pub struct ApiDoc;

/// The full generated document: [`ApiDoc`] plus every registered route. Same value as
/// `GET /openapi.json`; used by the `dump-openapi` bin.
pub fn document() -> utoipa::openapi::OpenApi {
    crate::routes::documented().into_openapi()
}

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
pub async fn openapi_json(State(state): State<AppState>) -> ApiJson<utoipa::openapi::OpenApi> {
    ApiJson(state.openapi.as_ref().clone())
}
