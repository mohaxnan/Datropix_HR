//! All routes. Business modules add their routers here under `/v1/<module>` (repo-structure.md).

pub mod health;

use axum::Router;
use axum::routing::get;

use crate::{error, openapi};

pub fn router() -> Router {
    Router::new()
        .route("/health", get(health::health))
        .route("/openapi.json", get(openapi::openapi_json))
        .fallback(error::not_found)
        .method_not_allowed_fallback(error::method_not_allowed)
}
