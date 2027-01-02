//! The producer side: [`notify`] writes one notification per recipient in the caller's tenant
//! transaction (the producing module's own transaction — the notification commits or rolls back with
//! the change that caused it).
//!
//! Idempotent: `UNIQUE (tenant, recipient, dedupe_key)` + `ON CONFLICT DO NOTHING`, the key being
//! `KIND:entity[:discriminator]`, so a job re-run or a re-delivered event adds nothing. Recipients
//! that are not ACTIVE members of the tenant are skipped. A notification never fails its producer
//! for its own sake: a param that is not a code is logged (field name only) and the notice dropped.

use std::collections::{BTreeSet, HashMap};

use chrono::{DateTime, Utc};
use db::TenantTx;
use kernel::AppError;
use uuid::Uuid;

use crate::kinds::{EntityType, NotificationKind, NotificationParams};
use crate::query_failed;

/// One event to tell some people about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub kind: NotificationKind,
    pub entity_type: EntityType,
    pub entity_id: Uuid,
    /// The employee the event is about (the list shows his name, read live).
    pub employee_id: Option<Uuid>,
    pub params: NotificationParams,
    /// Tells apart several notifications of one kind about one entity (an activation number, a due
    /// date + threshold); `None` = one per entity and kind. ASCII letters, digits, `_` `.` `-`.
    pub discriminator: Option<String>,
    /// Shown in the app only: it never goes by e-mail, whatever the company and the person chose.
    pub in_app_only: bool,
    /// Somebody asked for an e-mail about it: it is mailed also when the company does not mail its kind. The mail switch of
    /// the company and the choice of the person still count (T-0236).
    pub mail_asked: bool,
}

impl Notice {
    pub fn new(kind: NotificationKind, entity_type: EntityType, entity_id: Uuid) -> Self {
        Notice {
            kind,
            entity_type,
            entity_id,
            employee_id: None,
            params: NotificationParams::default(),
            discriminator: None,
            in_app_only: false,
            mail_asked: false,
        }
    }

    pub fn about(mut self, employee_id: Option<Uuid>) -> Self {
        self.employee_id = employee_id;
        self
    }

    pub fn with(mut self, params: NotificationParams) -> Self {
        self.params = params;
        self
    }

    pub fn once_per(mut self, discriminator: impl Into<String>) -> Self {
        self.discriminator = Some(discriminator.into());
        self
    }

    /// false: in the app only.
    pub fn by_email(mut self, by_email: bool) -> Self {
        self.in_app_only = !by_email;
        self
    }

    pub fn mail_asked(mut self, mail_asked: bool) -> Self {
        self.mail_asked = mail_asked;
        self
    }

    /// `KIND:entity[:discriminator]` — one notification per recipient and key.
    pub fn dedupe_key(&self) -> String {
        let base = format!("{}:{}", self.kind.db_value(), self.entity_id.simple());
        match &self.discriminator {
            Some(discriminator) => format!("{base}:{discriminator}"),
            None => base,
        }
    }

    fn check(&self) -> Result<(), &'static str> {
        self.params.check()?;
        let valid_discriminator = self.discriminator.as_deref().is_none_or(|value| {
            !value.is_empty()
                && value.len() <= 100
                && value
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
        });
        if valid_discriminator {
            Ok(())
        } else {
            Err("discriminator")
        }
    }
}

/// Writes `notice` for every ACTIVE member among `recipients` (duplicates ignored) that does not have
/// it yet. Returns the number of new rows.
pub async fn notify(
    tx: &mut TenantTx,
    notice: &Notice,
    recipients: &[Uuid],
) -> Result<u64, AppError> {
    let recipients: Vec<Uuid> = recipients
        .iter()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if recipients.is_empty() {
        return Ok(0);
    }
    if let Err(field) = notice.check() {
        tracing::error!(
            kind = notice.kind.db_value(),
            field,
            "notification dropped: a parameter is not a code"
        );
        return Ok(0);
    }
    let inserted = sqlx::query(
        "INSERT INTO notifications (tenant_id, recipient_membership_id, kind, entity_type, entity_id, employee_id, \
           params, dedupe_key, in_app_only, mail_asked) \
         SELECT m.tenant_id, m.id, $3, $4, $5, $6, $7, $8, $9, $10 FROM user_memberships m \
         WHERE m.tenant_id = $1 AND m.id = ANY($2) AND m.status = 'active' \
         ON CONFLICT (tenant_id, recipient_membership_id, dedupe_key) DO NOTHING",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&recipients)
    .bind(notice.kind.db_value())
    .bind(notice.entity_type.db_value())
    .bind(notice.entity_id)
    .bind(notice.employee_id)
    .bind(notice.params.to_db())
    .bind(notice.dedupe_key())
    .bind(notice.in_app_only)
    .bind(notice.mail_asked)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("insert notifications"))?
    .rows_affected();
    Ok(inserted)
}

/// Whether `recipient` has `notice` already: a later notice may only make sense to who was told the first.
pub async fn was_told(
    tx: &mut TenantTx,
    notice: &Notice,
    recipient: Uuid,
) -> Result<bool, AppError> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM notifications \
           WHERE tenant_id = $1 AND recipient_membership_id = $2 AND dedupe_key = $3)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(recipient)
    .bind(notice.dedupe_key())
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("find a notification"))
}

/// Who of `recipients` has one of `notices` already. With `mail` those notices are also mailed, as [`Notice::mail_asked`]
/// says, unless that is done (T-0236).
pub async fn told_already(
    tx: &mut TenantTx,
    notices: &[Notice],
    recipients: &[Uuid],
    mail: bool,
) -> Result<BTreeSet<Uuid>, AppError> {
    let keys: Vec<String> = notices.iter().map(Notice::dedupe_key).collect();
    let tenant = *tx.tenant().tenant_id.as_uuid();
    if mail {
        sqlx::query(
            "UPDATE notifications SET mail_asked = true \
             WHERE tenant_id = $1 AND recipient_membership_id = ANY($2) AND dedupe_key = ANY($3) \
               AND NOT in_app_only AND NOT mail_asked",
        )
        .bind(tenant)
        .bind(recipients)
        .bind(&keys)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("ask for the mail of notifications"))?;
    }
    let told: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT recipient_membership_id FROM notifications \
         WHERE tenant_id = $1 AND recipient_membership_id = ANY($2) AND dedupe_key = ANY($3)",
    )
    .bind(tenant)
    .bind(recipients)
    .bind(&keys)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("find who was told"))?;
    Ok(told.into_iter().collect())
}

/// When `notice` was written, to anyone; none = nobody has it. No permission check: whether somebody was told,
/// never who (T-0278).
pub async fn told_at(
    tx: &mut TenantTx,
    notice: &Notice,
) -> Result<Option<DateTime<Utc>>, AppError> {
    sqlx::query_scalar(
        "SELECT max(created_at) FROM notifications \
         WHERE tenant_id = $1 AND kind = $2 AND entity_id = $3 AND dedupe_key = $4",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(notice.kind.db_value())
    .bind(notice.entity_id)
    .bind(notice.dedupe_key())
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("find when a notification was written"))
}

/// When the last notification of `kind` about each of `entity_ids` was written, to anyone; an entity
/// without one is left out. No permission check: whether somebody was told, never who (T-0206).
pub async fn last_sent(
    tx: &mut TenantTx,
    kind: NotificationKind,
    entity_ids: &[Uuid],
) -> Result<HashMap<Uuid, DateTime<Utc>>, AppError> {
    if entity_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows: Vec<(Uuid, DateTime<Utc>)> = sqlx::query_as(
        "SELECT entity_id, max(created_at) FROM notifications \
         WHERE tenant_id = $1 AND kind = $2 AND entity_id = ANY($3) GROUP BY entity_id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(kind.db_value())
    .bind(entity_ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read last notifications"))?;
    Ok(rows.into_iter().collect())
}

/// The notifications of `kinds` about these records have nothing left to ask: they count as read for
/// everyone who has them. Returns how many changed.
pub async fn settle(
    tx: &mut TenantTx,
    kinds: &[NotificationKind],
    entity_ids: &[Uuid],
) -> Result<u64, AppError> {
    if entity_ids.is_empty() {
        return Ok(0);
    }
    let kinds: Vec<&str> = kinds.iter().map(|kind| kind.db_value()).collect();
    let settled = sqlx::query(
        "UPDATE notifications SET read_at = now() \
         WHERE tenant_id = $1 AND kind = ANY($2) AND entity_id = ANY($3) AND read_at IS NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&kinds)
    .bind(entity_ids)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("settle notifications"))?
    .rows_affected();
    Ok(settled)
}

/// The records with an unread notification of one of `kinds`, whoever has it.
pub async fn unread_about(
    tx: &mut TenantTx,
    kinds: &[NotificationKind],
) -> Result<Vec<Uuid>, AppError> {
    let kinds: Vec<&str> = kinds.iter().map(|kind| kind.db_value()).collect();
    sqlx::query_scalar(
        "SELECT DISTINCT entity_id FROM notifications \
         WHERE tenant_id = $1 AND kind = ANY($2) AND read_at IS NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&kinds)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("find unread notifications"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dedupe_keys() {
        let id = Uuid::now_v7();
        let notice = Notice::new(
            NotificationKind::DocumentExpiring,
            EntityType::IdentityDocument,
            id,
        );
        assert_eq!(
            notice.dedupe_key(),
            format!("DOCUMENT_EXPIRING:{}", id.simple())
        );
        let notice = notice.once_per("2027-01-05.30");
        assert_eq!(
            notice.dedupe_key(),
            format!("DOCUMENT_EXPIRING:{}:2027-01-05.30", id.simple())
        );
        assert_eq!(notice.check(), Ok(()));
        // The key fits the column CHECK of migration 0028.
        assert!(notice.dedupe_key().len() <= 200);
        assert!(
            Notice::new(NotificationKind::LetterReady, EntityType::HrLetter, id)
                .once_per("a b")
                .check()
                .is_err()
        );
        assert!(
            Notice::new(NotificationKind::LetterReady, EntityType::HrLetter, id)
                .once_per("")
                .check()
                .is_err()
        );
    }
}
