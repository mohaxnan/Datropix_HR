//! The migrations in `backend/migrations/`, embedded at compile time.
//!
//! File names: `NNNN_<module>_<what>.sql` (one linear sequence; never edit a merged file).
//! They run as `app_migrator` (the owner) after `bootstrap/roles.sql` created the roles.

use sqlx::PgPool;
use sqlx::migrate::{MigrateError, Migrator};

/// Every migration, in order.
pub static MIGRATOR: Migrator = sqlx::migrate!("../../migrations");

/// Applies every pending migration. Each file runs in its own transaction.
pub async fn run(pool: &PgPool) -> Result<(), MigrateError> {
    MIGRATOR.run(pool).await
}

/// The newest embedded migration version.
pub fn latest_version() -> Option<i64> {
    MIGRATOR.iter().map(|migration| migration.version).max()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_a_gapless_sequence_from_one() {
        let versions: Vec<i64> = MIGRATOR.iter().map(|m| m.version).collect();
        let expected: Vec<i64> = (1..=i64::try_from(versions.len()).unwrap()).collect();
        assert_eq!(
            versions, expected,
            "migrations must be numbered 0001, 0002, ... with no gap"
        );
    }
}
