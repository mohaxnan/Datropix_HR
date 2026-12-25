//! "I have read this" (`privacy_notice_acks`, migration 0078). A notice acknowledgement is proof that the IR 4 notice
//! was given, **not consent**: rows are only inserted, never changed or withdrawn, and nothing here writes the consent
//! ledger. One row per employee, notice and version; a second acknowledgement of the same version changes nothing.
//! The route that records one belongs to the module that shows the notice (slice 2: the self-punch).

use chrono::{DateTime, Utc};
use db::TenantTx;
use kernel::{AppError, Timestamp};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{invalid, notice, query_failed};

/// Where the notice was shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum NoticeChannel {
    Web,
    Mobile,
}

impl NoticeChannel {
    pub const fn db_value(self) -> &'static str {
        match self {
            NoticeChannel::Web => "WEB",
            NoticeChannel::Mobile => "MOBILE",
        }
    }

    fn from_db(value: &str) -> Option<Self> {
        match value {
            "WEB" => Some(NoticeChannel::Web),
            "MOBILE" => Some(NoticeChannel::Mobile),
            _ => None,
        }
    }
}

/// One acknowledged notice version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct NoticeAck {
    pub notice_key: String,
    pub text_version: String,
    pub channel: NoticeChannel,
    pub shown_at: Timestamp,
    pub acknowledged_at: Timestamp,
}

/// Records that `employee_id` acknowledged `text_version` of `notice_key`, shown at `shown_at` (a time after now is
/// read as now). True when this call wrote the row, false when the version was already acknowledged. 400
/// `notice_key` UNKNOWN; `version` INVALID_VALUE. The caller checks that the version is the current one.
pub async fn record(
    tx: &mut TenantTx,
    employee_id: Uuid,
    notice_key: &str,
    text_version: &str,
    channel: NoticeChannel,
    shown_at: DateTime<Utc>,
) -> Result<bool, AppError> {
    if notice::texts(notice_key).is_none() {
        return Err(invalid("notice_key", "UNKNOWN"));
    }
    if !is_version(text_version) {
        return Err(invalid("version", "INVALID_VALUE"));
    }
    let written = sqlx::query(
        "INSERT INTO privacy_notice_acks (tenant_id, employee_id, notice_key, text_version, channel, shown_at) \
         VALUES ($1, $2, $3, $4, $5, LEAST($6, now())) \
         ON CONFLICT ON CONSTRAINT privacy_notice_acks_version_key DO NOTHING",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(notice_key)
    .bind(text_version)
    .bind(channel.db_value())
    .bind(shown_at)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("insert notice acknowledgement"))?;
    Ok(written.rows_affected() == 1)
}

/// True when `employee_id` acknowledged this version of the notice.
pub async fn acknowledged(
    tx: &mut TenantTx,
    employee_id: Uuid,
    notice_key: &str,
    text_version: &str,
) -> Result<bool, AppError> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM privacy_notice_acks \
         WHERE tenant_id = $1 AND employee_id = $2 AND notice_key = $3 AND text_version = $4)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(notice_key)
    .bind(text_version)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("read notice acknowledgement"))
}

/// notice_key, text_version, channel, shown_at, acknowledged_at.
type AckRow = (String, String, String, DateTime<Utc>, DateTime<Utc>);

/// Every acknowledgement of `employee_id`, oldest first (his own data: access and copy requests).
pub async fn of_employee(tx: &mut TenantTx, employee_id: Uuid) -> Result<Vec<NoticeAck>, AppError> {
    let rows: Vec<AckRow> = sqlx::query_as(
        "SELECT notice_key, text_version, channel, shown_at, acknowledged_at FROM privacy_notice_acks \
         WHERE tenant_id = $1 AND employee_id = $2 ORDER BY acknowledged_at, id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list notice acknowledgements"))?;
    rows.into_iter()
        .map(
            |(notice_key, text_version, channel, shown_at, acknowledged_at)| {
                let channel = NoticeChannel::from_db(&channel).ok_or_else(|| {
                    tracing::error!("unknown notice channel in the database");
                    AppError::internal()
                })?;
                Ok(NoticeAck {
                    notice_key,
                    text_version,
                    channel,
                    shown_at: shown_at.into(),
                    acknowledged_at: acknowledged_at.into(),
                })
            },
        )
        .collect()
}

fn is_version(value: &str) -> bool {
    (16..=64).contains(&value.len())
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_lowercase_hex() {
        assert!(is_version("0123456789abcdef"));
        assert!(is_version(&"a".repeat(64)));
        assert!(!is_version("0123456789abcde"));
        assert!(!is_version("0123456789ABCDEF"));
        assert!(!is_version(&"a".repeat(65)));
        assert!(!is_version("0123456789abcdeg"));
    }
}
