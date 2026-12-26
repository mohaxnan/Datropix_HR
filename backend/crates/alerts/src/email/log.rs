//! The e-mail log for HR (card T-0173 S2), permission [`EMAIL_MANAGE`]: the list of mails with their
//! delivery state (filters, newest first), "send again" for a `FAILED` or `OUTCOME_UNKNOWN` mail, a
//! summary line, and the suppressed members (list, mark, clear).
//!
//! The log shows codes only (`last_result`, the SMTP reply code): never an address, a subject or a
//! server reply text (s727-10). The recipient's name is read live through the [`MemberNames`] port,
//! as the bell does. Another company's ids are unknown ids (404): every query runs in the caller's
//! tenant transaction (RLS) and filters by its tenant.

use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::pin::Pin;

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Days, NaiveDate, Utc};
use db::{Database, DbError, TenantTx};
use kernel::{AppError, CivilDate, ErrorCode, FieldError, PageInfo, PageRequest, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use super::outbox::{EmailPurpose, EmailStatus, enqueue_delivery, kind_counts_from_db};
use crate::{EMAIL_MANAGE, NotificationEmployee, NotificationKind, invalid, query_failed};

/// Audit action of "send again" (the new row, `resent_from`).
pub const RESEND: Action = Action::new("alerts.email.resend");
/// Audit action of marking a member as not to be mailed.
pub const SUPPRESS: Action = Action::new("alerts.email.suppress");
/// Audit action of clearing a member's suppression.
pub const UNSUPPRESS: Action = Action::new("alerts.email.unsuppress");

/// Saudi time (UTC+03:00, no daylight saving): the day filters are Saudi days.
const SAUDI_OFFSET: chrono::TimeDelta = chrono::TimeDelta::hours(3);

/// The future returned by [`MemberNames::names`].
pub type MemberNamesFuture<'a> = Pin<
    Box<dyn Future<Output = Result<BTreeMap<Uuid, NotificationEmployee>, AppError>> + Send + 'a>,
>;

/// Port to the people module (layer 3): the employee of each membership, read live in the caller's
/// transaction. A membership without an employee is missing from the result.
pub trait MemberNames: Send + Sync {
    fn names<'a>(&'a self, tx: &'a mut TenantTx, memberships: &'a [Uuid]) -> MemberNamesFuture<'a>;
}

/// Knows no employee (tests, or a deployment without the people module).
#[derive(Debug, Clone, Copy, Default)]
pub struct NoMemberNames;

impl MemberNames for NoMemberNames {
    fn names<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _memberships: &'a [Uuid],
    ) -> MemberNamesFuture<'a> {
        Box::pin(async { Ok(BTreeMap::new()) })
    }
}

/// One notice kind and how many of it a mail counted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EmailKindCount {
    pub kind: NotificationKind,
    #[cfg_attr(feature = "openapi", schema(minimum = 1))]
    pub count: i64,
}

/// Who a mail went to (no address: the log never shows one).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EmailRecipient {
    pub membership_id: Uuid,
    /// The member's employee record, read live; null when there is none.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub employee: Option<NotificationEmployee>,
}

/// One mail of the log.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EmailLogEntry {
    pub id: Uuid,
    pub recipient: EmailRecipient,
    pub purpose: EmailPurpose,
    /// The count per notice kind (empty for a test mail).
    pub kind_counts: Vec<EmailKindCount>,
    pub status: EmailStatus,
    /// Connections tried so far.
    pub attempts: i32,
    /// Why it ended this way, as a code (CONNECT_FAILED, RECIPIENT_REFUSED, AUTH_FAILED, NOT_ACTIVE, …).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub last_result: Option<String>,
    /// The mail server's reply code, when it answered (never its text).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub smtp_code: Option<i32>,
    /// When the next attempt runs (QUEUED after a refusal before the content).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub next_attempt_at: Option<Timestamp>,
    pub created_at: Timestamp,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub sent_at: Option<Timestamp>,
    /// The mail this one sends again.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub resent_from: Option<Uuid>,
    /// "Send again" is possible: FAILED or OUTCOME_UNKNOWN, not a test mail, not sent again already.
    pub resendable: bool,
}

/// A page of the log, newest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EmailLogPage {
    pub items: Vec<EmailLogEntry>,
    pub page: PageInfo,
}

/// The log's filters (Saudi days, both included).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EmailLogFilter {
    pub status: Option<EmailStatus>,
    pub purpose: Option<EmailPurpose>,
    pub from: Option<CivilDate>,
    pub to: Option<CivilDate>,
}

/// `202` of "send again".
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EmailResent {
    /// The new row in the log.
    pub outbox_id: Uuid,
}

/// The mails of the last 24 hours, by result.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EmailDayCounts {
    pub sent: i64,
    pub failed: i64,
    /// OUTCOME_UNKNOWN ("may have been sent").
    pub unknown: i64,
}

/// The summary line of the log page: how many people get mail and why some do not.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EmailSummary {
    /// Active members of the company.
    pub members: i64,
    /// Of them, who chose no e-mail (they still get the mandatory kinds).
    pub members_off: i64,
    /// Of them, whose address is suppressed (in-app only).
    pub suppressed: i64,
    pub last_24h: EmailDayCounts,
}

/// Why a member is not mailed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SuppressionReason {
    /// The mail server refused the address for good (a new login e-mail lifts it).
    PermanentRefusal,
    /// HR marked the member.
    HrMarked,
}

impl SuppressionReason {
    fn from_db(value: &str) -> Option<Self> {
        match value {
            "PERMANENT_REFUSAL" => Some(SuppressionReason::PermanentRefusal),
            "HR_MARKED" => Some(SuppressionReason::HrMarked),
            _ => None,
        }
    }
}

/// One suppressed member.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EmailSuppression {
    pub membership_id: Uuid,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub employee: Option<NotificationEmployee>,
    pub reason: SuppressionReason,
    pub created_at: Timestamp,
}

/// The open suppressions, newest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EmailSuppressionList {
    pub items: Vec<EmailSuppression>,
}

/// `POST /v1/alerts/email/suppressions`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct EmailSuppressionInput {
    /// A member of the company.
    pub membership_id: Uuid,
}

type LogRow = (
    Uuid,
    Uuid,
    String,
    Value,
    String,
    i16,
    Option<String>,
    Option<i16>,
    Option<DateTime<Utc>>,
    DateTime<Utc>,
    Option<DateTime<Utc>>,
    Option<Uuid>,
    bool,
);

fn day_start(day: NaiveDate) -> DateTime<Utc> {
    day.and_time(chrono::NaiveTime::MIN).and_utc() - SAUDI_OFFSET
}

/// `<created_at micros>_<id hex>` (URL-safe characters only).
fn encode_cursor(created_at: DateTime<Utc>, id: Uuid) -> String {
    format!("{}_{}", created_at.timestamp_micros(), id.simple())
}

fn decode_cursor(cursor: &str) -> Result<(DateTime<Utc>, Uuid), AppError> {
    let bad = || invalid("cursor", "INVALID_VALUE");
    let (micros, id) = cursor.split_once('_').ok_or_else(bad)?;
    let micros: i64 = micros.parse().map_err(|_| bad())?;
    let created_at = DateTime::from_timestamp_micros(micros).ok_or_else(bad)?;
    let id = Uuid::try_parse(id).map_err(|_| bad())?;
    Ok((created_at, id))
}

async fn names_of(
    tx: &mut TenantTx,
    names: &dyn MemberNames,
    memberships: impl Iterator<Item = Uuid>,
) -> Result<BTreeMap<Uuid, NotificationEmployee>, AppError> {
    let memberships: Vec<Uuid> = memberships.collect::<BTreeSet<_>>().into_iter().collect();
    if memberships.is_empty() {
        return Ok(BTreeMap::new());
    }
    names.names(tx, &memberships).await
}

/// The log, newest first. Needs `alerts.email.manage`. 400 `from` AFTER_TO, `cursor` INVALID_VALUE.
pub async fn list(
    database: &Database,
    names: &dyn MemberNames,
    caller: &Caller<'_>,
    filter: EmailLogFilter,
    page: &PageRequest,
) -> Result<EmailLogPage, AppError> {
    if filter
        .from
        .zip(filter.to)
        .is_some_and(|(from, to)| from > to)
    {
        return Err(invalid("from", "AFTER_TO"));
    }
    let after = page.cursor.as_deref().map(decode_cursor).transpose()?;
    let mut tx = database.begin_tenant(&caller.principal.tenant).await?;
    caller.require(&mut tx, EMAIL_MANAGE).await?;
    let from = filter.from.map(|day| day_start(day.as_naive()));
    let before = filter
        .to
        .and_then(|day| day.as_naive().checked_add_days(Days::new(1)))
        .map(day_start);
    let rows: Vec<LogRow> = sqlx::query_as(
        "SELECT o.id, o.membership_id, o.purpose, o.kind_counts, o.status, o.attempts, o.last_result, \
           o.smtp_code, o.next_attempt_at, o.created_at, o.sent_at, o.resent_from, \
           EXISTS (SELECT 1 FROM email_outbox AS r WHERE r.tenant_id = o.tenant_id AND r.resent_from = o.id) \
         FROM email_outbox AS o \
         WHERE o.tenant_id = $1 \
           AND ($2::text IS NULL OR o.status = $2) \
           AND ($3::text IS NULL OR o.purpose = $3) \
           AND ($4::timestamptz IS NULL OR o.created_at >= $4) \
           AND ($5::timestamptz IS NULL OR o.created_at < $5) \
           AND ($6::timestamptz IS NULL OR (o.created_at, o.id) < ($6, $7)) \
         ORDER BY o.created_at DESC, o.id DESC LIMIT $8",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(filter.status.map(EmailStatus::db_value))
    .bind(filter.purpose.map(EmailPurpose::db_value))
    .bind(from)
    .bind(before)
    .bind(after.map(|(created_at, _)| created_at))
    .bind(after.map(|(_, id)| id))
    .bind(i64::from(page.limit) + 1)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list e-mail log"))?;
    let limit = usize::try_from(page.limit).unwrap_or(usize::MAX);
    let has_more = rows.len() > limit;
    let rows: Vec<LogRow> = rows.into_iter().take(limit).collect();
    let employees = names_of(&mut tx, names, rows.iter().map(|row| row.1)).await?;
    tx.commit().await?;

    let corrupt = || {
        tracing::error!("email_outbox row with an unknown code");
        AppError::internal()
    };
    // The cursor before the rows are consumed (tuples this long have no `Clone`).
    let next_cursor = rows
        .last()
        .filter(|_| has_more)
        .map(|last| encode_cursor(last.9, last.0));
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let (
            id,
            member,
            purpose,
            counts,
            status,
            attempts,
            result,
            code,
            next,
            created,
            sent,
            original,
            resent,
        ) = row;
        let purpose = EmailPurpose::from_db(&purpose).ok_or_else(corrupt)?;
        let status = EmailStatus::from_db(&status).ok_or_else(corrupt)?;
        items.push(EmailLogEntry {
            id,
            recipient: EmailRecipient {
                membership_id: member,
                employee: employees.get(&member).cloned(),
            },
            purpose,
            kind_counts: kind_counts_from_db(&counts)
                .into_iter()
                .map(|(kind, count)| EmailKindCount {
                    kind,
                    count: i64::from(count),
                })
                .collect(),
            status,
            attempts: i32::from(attempts),
            last_result: result,
            smtp_code: code.map(i32::from),
            next_attempt_at: next.map(Timestamp::from),
            created_at: Timestamp::from(created),
            sent_at: sent.map(Timestamp::from),
            resent_from: original,
            resendable: status.resendable() && purpose != EmailPurpose::Test && !resent,
        });
    }
    let page = match next_cursor {
        Some(cursor) => PageInfo::more(cursor).map_err(|_| AppError::internal())?,
        None => PageInfo::last(),
    };
    Ok(EmailLogPage { items, page })
}

fn conflict(field: &str, code: &str, message: &str) -> AppError {
    AppError {
        code: ErrorCode::Conflict,
        message: message.to_owned(),
        details: vec![FieldError {
            field: field.to_owned(),
            code: code.to_owned(),
        }],
    }
}

/// "Send again": a new row for the same member and counts, `resent_from` = `outbox_id`, queued now.
/// Needs `alerts.email.manage`. 404 for an unknown id (another company's too); 409 `status`
/// NOT_RESENDABLE unless the mail is FAILED or OUTCOME_UNKNOWN (and not a test mail), 409 `status`
/// ALREADY_RESENT when it was sent again before. Audited.
pub async fn resend(
    database: &Database,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    outbox_id: Uuid,
) -> Result<EmailResent, AppError> {
    let mut tx = database.begin_tenant(&caller.principal.tenant).await?;
    caller.require(&mut tx, EMAIL_MANAGE).await?;
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let row: Option<(String, String, bool)> = sqlx::query_as(
        "SELECT o.purpose, o.status, \
           EXISTS (SELECT 1 FROM email_outbox AS r WHERE r.tenant_id = o.tenant_id AND r.resent_from = o.id) \
         FROM email_outbox AS o WHERE o.tenant_id = $1 AND o.id = $2",
    )
    .bind(tenant)
    .bind(outbox_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("read e-mail to send again"))?;
    let Some((purpose, status, resent)) = row else {
        return Err(AppError::not_found());
    };
    let resendable = EmailStatus::from_db(&status).is_some_and(EmailStatus::resendable)
        && EmailPurpose::from_db(&purpose).is_some_and(|purpose| purpose != EmailPurpose::Test);
    if !resendable {
        return Err(conflict(
            "status",
            "NOT_RESENDABLE",
            "Only a failed mail, or one that may have been sent, can be sent again.",
        ));
    }
    let already = || {
        conflict(
            "status",
            "ALREADY_RESENT",
            "This mail was sent again already.",
        )
    };
    if resent {
        return Err(already());
    }
    let inserted: Result<Uuid, sqlx::Error> = sqlx::query_scalar(
        "INSERT INTO email_outbox (tenant_id, membership_id, purpose, kind_counts, notification_id, resent_from, \
           next_attempt_at) \
         SELECT tenant_id, membership_id, purpose, kind_counts, notification_id, id, now() \
         FROM email_outbox WHERE tenant_id = $1 AND id = $2 RETURNING id",
    )
    .bind(tenant)
    .bind(outbox_id)
    .fetch_one(&mut *tx)
    .await;
    let new_id = match inserted {
        Ok(id) => id,
        Err(error) => {
            let error = DbError::from(error);
            if error.sqlstate().as_deref() == Some("23505") {
                return Err(already());
            }
            tracing::error!(
                sqlstate = error.sqlstate().as_deref().unwrap_or("none"),
                "send an e-mail again failed"
            );
            return Err(AppError::from(error));
        }
    };
    enqueue_delivery(&mut tx, new_id, None).await?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: RESEND,
            entity_type: "email_outbox",
            entity_id: Some(new_id),
            before: None,
            after: Some(json!({ "resent_from": outbox_id })),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(EmailResent { outbox_id: new_id })
}

/// The summary line. Needs `alerts.email.manage`.
pub async fn summary(database: &Database, caller: &Caller<'_>) -> Result<EmailSummary, AppError> {
    let mut tx = database.begin_tenant(&caller.principal.tenant).await?;
    caller.require(&mut tx, EMAIL_MANAGE).await?;
    let counts: (i64, i64, i64, i64, i64, i64) = sqlx::query_as(
        "WITH members AS (SELECT id FROM user_memberships \
                          WHERE tenant_id = $1 AND status = 'active' AND kind = 'member') \
         SELECT (SELECT count(*) FROM members), \
           (SELECT count(*) FROM email_preferences AS p JOIN members AS m ON m.id = p.membership_id \
            WHERE p.tenant_id = $1 AND p.mode = 'OFF'), \
           (SELECT count(DISTINCT s.membership_id) FROM email_suppressions AS s JOIN members AS m \
              ON m.id = s.membership_id WHERE s.tenant_id = $1 AND s.cleared_at IS NULL), \
           count(*) FILTER (WHERE o.status = 'SENT'), \
           count(*) FILTER (WHERE o.status = 'FAILED'), \
           count(*) FILTER (WHERE o.status = 'OUTCOME_UNKNOWN') \
         FROM email_outbox AS o WHERE o.tenant_id = $1 AND o.created_at > now() - interval '24 hours'",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("e-mail summary"))?;
    tx.commit().await?;
    let (members, members_off, suppressed, sent, failed, unknown) = counts;
    Ok(EmailSummary {
        members,
        members_off,
        suppressed,
        last_24h: EmailDayCounts {
            sent,
            failed,
            unknown,
        },
    })
}

type SuppressionRow = (Uuid, String, DateTime<Utc>);

async fn suppressions_of(
    tx: &mut TenantTx,
    names: &dyn MemberNames,
    membership_id: Option<Uuid>,
) -> Result<Vec<EmailSuppression>, AppError> {
    let rows: Vec<SuppressionRow> = sqlx::query_as(
        "SELECT membership_id, reason, created_at FROM email_suppressions \
         WHERE tenant_id = $1 AND cleared_at IS NULL AND ($2::uuid IS NULL OR membership_id = $2) \
         ORDER BY created_at DESC, id DESC LIMIT 1000",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(membership_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list e-mail suppressions"))?;
    let employees = names_of(tx, names, rows.iter().map(|row| row.0)).await?;
    rows.into_iter()
        .map(|(member, reason, created_at)| {
            Ok(EmailSuppression {
                membership_id: member,
                employee: employees.get(&member).cloned(),
                reason: SuppressionReason::from_db(&reason).ok_or_else(AppError::internal)?,
                created_at: Timestamp::from(created_at),
            })
        })
        .collect()
}

/// The open suppressions. Needs `alerts.email.manage`.
pub async fn suppressions(
    database: &Database,
    names: &dyn MemberNames,
    caller: &Caller<'_>,
) -> Result<EmailSuppressionList, AppError> {
    let mut tx = database.begin_tenant(&caller.principal.tenant).await?;
    caller.require(&mut tx, EMAIL_MANAGE).await?;
    let items = suppressions_of(&mut tx, names, None).await?;
    tx.commit().await?;
    Ok(EmailSuppressionList { items })
}

/// HR marks a member as not to be mailed (HR_MARKED; marking him twice changes nothing). Needs
/// `alerts.email.manage`. 404 when the membership is not a member of the company. Audited.
pub async fn suppress(
    database: &Database,
    names: &dyn MemberNames,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: EmailSuppressionInput,
) -> Result<EmailSuppressionList, AppError> {
    let mut tx = database.begin_tenant(&caller.principal.tenant).await?;
    caller.require(&mut tx, EMAIL_MANAGE).await?;
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let (member, marked): (bool, bool) = sqlx::query_as(
        "SELECT EXISTS (SELECT 1 FROM user_memberships WHERE tenant_id = $1 AND id = $2 AND kind = 'member'), \
           EXISTS (SELECT 1 FROM email_suppressions WHERE tenant_id = $1 AND membership_id = $2 \
                   AND reason = 'HR_MARKED' AND cleared_at IS NULL)",
    )
    .bind(tenant)
    .bind(input.membership_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("check member to suppress"))?;
    if !member {
        return Err(AppError::not_found());
    }
    if !marked {
        sqlx::query(
            "INSERT INTO email_suppressions (tenant_id, membership_id, reason) VALUES ($1, $2, 'HR_MARKED')",
        )
        .bind(tenant)
        .bind(input.membership_id)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("suppress member"))?;
        audit::record(
            &mut tx,
            &Actor::from_principal(&caller.principal),
            meta,
            AuditEvent {
                action: SUPPRESS,
                entity_type: "email_suppression",
                entity_id: Some(input.membership_id),
                before: None,
                after: Some(json!({ "reason": "HR_MARKED" })),
            },
        )
        .await?;
    }
    let items = suppressions_of(&mut tx, names, Some(input.membership_id)).await?;
    tx.commit().await?;
    Ok(EmailSuppressionList { items })
}

/// Clears every open suppression of the member: he is mailed again. Needs `alerts.email.manage`.
/// 404 when he has none (another company's member too). Audited.
pub async fn unsuppress(
    database: &Database,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    membership_id: Uuid,
) -> Result<(), AppError> {
    let mut tx = database.begin_tenant(&caller.principal.tenant).await?;
    caller.require(&mut tx, EMAIL_MANAGE).await?;
    let cleared: Vec<String> = sqlx::query_scalar(
        "UPDATE email_suppressions SET cleared_at = now(), cleared_by_membership_id = $3 \
         WHERE tenant_id = $1 AND membership_id = $2 AND cleared_at IS NULL RETURNING reason",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(membership_id)
    .bind(caller.principal.membership_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("clear e-mail suppression"))?;
    if cleared.is_empty() {
        return Err(AppError::not_found());
    }
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: UNSUPPRESS,
            entity_type: "email_suppression",
            entity_id: Some(membership_id),
            before: Some(json!({ "reasons": cleared })),
            after: None,
        },
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cursor_round_trips_and_refuses_garbage() {
        let created = DateTime::from_timestamp_micros(1_767_000_000_123_456).unwrap();
        let id = Uuid::from_u128(77);
        let cursor = encode_cursor(created, id);
        assert!(PageInfo::more(cursor.clone()).is_ok(), "URL-safe");
        assert_eq!(decode_cursor(&cursor).unwrap(), (created, id));
        for bad in ["", "x_y", "12", "12_nothex"] {
            assert!(decode_cursor(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_saudi_day_starts_at_21_utc_the_day_before() {
        let day = NaiveDate::from_ymd_opt(2026, 12, 26).unwrap();
        assert_eq!(day_start(day).to_rfc3339(), "2026-12-25T21:00:00+00:00");
    }
}
