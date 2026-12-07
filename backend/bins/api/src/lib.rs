//! The HTTP API server as a library, so integration tests drive the exact router `main` serves.

pub mod config;
pub mod error;
pub mod extract;
pub mod middleware;
pub mod openapi;
pub mod routes;
pub mod server;

use axum::Router;

/// The full application: all routes plus the shared middleware stack.
pub fn build_router() -> Router {
    middleware::apply(routes::router())
}
