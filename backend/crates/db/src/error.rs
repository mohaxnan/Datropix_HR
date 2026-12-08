//! Database errors. `Display` is a fixed text: it never contains SQL values or personal data.
//! The underlying `sqlx::Error` stays reachable through `source()` (logged redacted by `runtime`).

use kernel::{AppError, ErrorCode};

#[derive(Debug, thiserror::Error)]
pub enum DbError {
    /// A tenant transaction was requested for a request that has no tenant. Always a server bug
    /// or a missing authentication step, never something to retry.
    #[error("tenant-scoped database access without a TenantContext")]
    MissingTenantContext,
    /// The database cannot be reached (connect / pool timeout / I/O / TLS).
    #[error("database unavailable")]
    Unavailable(#[source] sqlx::Error),
    /// The statement reached the database and failed (constraint, permission, RLS, syntax...).
    #[error("database statement failed")]
    Query(#[source] sqlx::Error),
}

impl DbError {
    /// The PostgreSQL SQLSTATE of a failed statement (e.g. `42501` insufficient privilege,
    /// `23503` foreign key violation), if there is one.
    pub fn sqlstate(&self) -> Option<String> {
        match self {
            DbError::Query(sqlx::Error::Database(error)) => {
                error.code().map(|code| code.into_owned())
            }
            _ => None,
        }
    }
}

impl From<sqlx::Error> for DbError {
    fn from(error: sqlx::Error) -> Self {
        match error {
            sqlx::Error::PoolTimedOut
            | sqlx::Error::PoolClosed
            | sqlx::Error::Io(_)
            | sqlx::Error::Tls(_) => DbError::Unavailable(error),
            other => DbError::Query(other),
        }
    }
}

impl From<DbError> for AppError {
    fn from(error: DbError) -> Self {
        match error {
            DbError::Unavailable(_) => AppError::new(
                ErrorCode::ServiceUnavailable,
                "A required service is unavailable. Retry later.",
            ),
            DbError::MissingTenantContext | DbError::Query(_) => AppError::internal(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_to_api_errors() {
        let unavailable: AppError = DbError::Unavailable(sqlx::Error::PoolTimedOut).into();
        assert_eq!(unavailable.code, ErrorCode::ServiceUnavailable);
        let missing: AppError = DbError::MissingTenantContext.into();
        assert_eq!(missing.code, ErrorCode::Internal);
        let query: AppError = DbError::from(sqlx::Error::RowNotFound).into();
        assert_eq!(query.code, ErrorCode::Internal);
    }

    #[test]
    fn display_is_fixed_text() {
        let error = DbError::from(sqlx::Error::Protocol("value \"secret\"".to_owned()));
        assert_eq!(error.to_string(), "database statement failed");
    }
}
