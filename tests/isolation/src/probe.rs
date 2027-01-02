//! Runtime-role transactions with a chosen `app.tenant_id`, row counts, and error capture.
//!
//! Test code builds SQL text from table names here: every name comes from the registry or from the
//! catalog (`format('%I.%I')`, already quoted), never from a request.

use sqlx::postgres::PgDatabaseError;
use sqlx::{AssertSqlSafe, PgConnection, PgPool, Postgres, Transaction};

/// A transaction on `pool` with `app.tenant_id` set transaction-locally to `context`
/// (`None` = not set at all, `Some("")` = empty, `Some(x)` = any text, a UUID or garbage).
pub async fn begin(pool: &PgPool, context: Option<&str>) -> Transaction<'static, Postgres> {
    let mut tx = pool.begin().await.expect("begin");
    if let Some(value) = context {
        sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
            .bind(value)
            .execute(&mut *tx)
            .await
            .expect("set app.tenant_id");
    }
    tx
}

/// `SELECT count(*) FROM <table>` as the connection sees it (RLS applies).
pub async fn count(conn: &mut PgConnection, table: &str) -> Result<i64, sqlx::Error> {
    // Audited: `table` is a registry/catalog name (quoted by format('%I.%I')), never input.
    sqlx::query_scalar(AssertSqlSafe(format!("SELECT count(*) FROM {table}")))
        .fetch_one(conn)
        .await
}

/// Rows of `table` whose tenant is NOT `tenant` (must always be 0 under a tenant context).
pub async fn foreign_rows(
    conn: &mut PgConnection,
    table: &str,
    tenant: uuid::Uuid,
) -> Result<i64, sqlx::Error> {
    // Audited: registry/catalog table name.
    sqlx::query_scalar(AssertSqlSafe(format!(
        "SELECT count(*) FROM {table} WHERE tenant_id IS DISTINCT FROM $1"
    )))
    .bind(tenant)
    .fetch_one(conn)
    .await
}

/// A database error as the client sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DbFailure {
    pub code: String,
    pub message: String,
    pub detail: Option<String>,
    pub hint: Option<String>,
    /// The constraint that refused, for a broken one.
    pub constraint: Option<String>,
}

impl DbFailure {
    /// Everything a caller could read from the error (to search for another tenant's marker).
    pub fn text(&self) -> String {
        format!(
            "{} | {} | {} | {}",
            self.code,
            self.message,
            self.detail.as_deref().unwrap_or(""),
            self.hint.as_deref().unwrap_or("")
        )
    }

    /// The same error with every UUID and each of `values` replaced by a placeholder, so two
    /// errors can be compared for shape (I-SQL-7 existence oracle).
    pub fn masked(&self, values: &[&str]) -> DbFailure {
        let mask = |text: &str| {
            let mut text = mask_uuids(text);
            for value in values.iter().filter(|v| !v.is_empty()) {
                text = text.replace(value, "<value>");
            }
            text
        };
        DbFailure {
            code: self.code.clone(),
            message: mask(&self.message),
            detail: self.detail.as_deref().map(mask),
            hint: self.hint.as_deref().map(mask),
            constraint: self.constraint.clone(),
        }
    }
}

/// The PostgreSQL error inside `error`; panics on any other kind of error (I/O, pool …).
pub fn failure(error: &sqlx::Error) -> DbFailure {
    let database = error
        .as_database_error()
        .unwrap_or_else(|| panic!("expected a database error, got {error:?}"));
    let pg = database
        .try_downcast_ref::<PgDatabaseError>()
        .expect("a PostgreSQL error");
    DbFailure {
        code: pg.code().to_owned(),
        message: pg.message().to_owned(),
        detail: pg.detail().map(str::to_owned),
        hint: pg.hint().map(str::to_owned),
        constraint: pg.constraint().map(str::to_owned),
    }
}

/// Replaces every canonical UUID (8-4-4-4-12 hex) in `text` by `<uuid>`.
pub fn mask_uuids(text: &str) -> String {
    const SHAPE: [usize; 5] = [8, 4, 4, 4, 12];
    let bytes = text.as_bytes();
    let matches_at = |start: usize| -> Option<usize> {
        let mut at = start;
        for (group, len) in SHAPE.iter().enumerate() {
            if group > 0 {
                if bytes.get(at) != Some(&b'-') {
                    return None;
                }
                at += 1;
            }
            for _ in 0..*len {
                if !bytes.get(at).is_some_and(u8::is_ascii_hexdigit) {
                    return None;
                }
                at += 1;
            }
        }
        Some(at)
    };
    let mut out = String::with_capacity(text.len());
    let mut index = 0;
    while index < bytes.len() {
        if let Some(end) = matches_at(index) {
            out.push_str("<uuid>");
            index = end;
        } else {
            let ch = text[index..].chars().next().expect("char boundary");
            out.push(ch);
            index += ch.len_utf8();
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::mask_uuids;

    #[test]
    fn masks_uuids_and_keeps_everything_else() {
        assert_eq!(
            mask_uuids("Key (tenant_id, id)=(0193a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b, x) — شركة"),
            "Key (tenant_id, id)=(<uuid>, x) — شركة"
        );
        assert_eq!(
            mask_uuids("0193a1b2-c3d4-7e5f-8a9b"),
            "0193a1b2-c3d4-7e5f-8a9b"
        );
    }
}
