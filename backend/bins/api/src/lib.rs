//! The HTTP API server as a library, so integration tests drive the exact router `main` serves.

pub mod auth;
pub mod build_info;
pub mod config;
pub mod error;
pub mod extract;
pub mod middleware;
pub mod openapi;
pub mod routes;
pub mod server;

use axum::Router;
use db::Database;

/// The full application: all routes plus the shared middleware stack. `database` is the api's
/// `app_user` pool (it may be lazy: `/health` reports whether it answers).
pub fn build_router(database: Database) -> Router {
    middleware::apply(routes::router(database))
}

/// [`build_router`] with sign-in (Keycloak, ADR-0017) configured.
pub fn build_router_with_identity(
    database: Database,
    identity: std::sync::Arc<identity::Identity>,
) -> Router {
    middleware::apply(routes::router_with_identity(database, identity))
}

/// [`build_router`] with another permission check than the role-based default
/// ([`access::RoleAccess`]); for tests.
pub fn build_router_with_access(
    database: Database,
    access: std::sync::Arc<dyn access::AccessControl>,
) -> Router {
    middleware::apply(routes::router_with_access(database, access))
}
