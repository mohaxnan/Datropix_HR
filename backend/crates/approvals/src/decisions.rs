//! What was decided on some requests, for a module that shows the log of its own record (T-0280): every approval, rejection,
//! return and cancelling, with the comment for whoever may read it.

use access::Caller;
use chrono::{DateTime, Utc};
use db::TenantTx;
use kernel::{AppError, Timestamp};
use sqlx::Row;
use uuid::Uuid;

use crate::requests::HistoryEvent;
use crate::{REQUEST_READ, query_failed};

/// One decision on a request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decision {
    pub request_id: Uuid,
    /// APPROVE, REJECT, RETURN or CANCEL.
    pub event: HistoryEvent,
    pub step: Option<i32>,
    pub at: Timestamp,
    /// None: the system (a time limit, or a rule of the path).
    pub membership_id: Option<Uuid>,
    /// What he wrote; None also when the caller may not read it.
    pub comment: Option<String>,
    /// There is a comment, and the caller may not read it.
    pub comment_withheld: bool,
}

/// The decisions on the requests `ids`, oldest first. Comments are read by the requester, by whoever took part in the request or
/// holds it now, and with `approvals.request.read` for the whole company. No other permission check: the module decides who sees
/// that there was a decision. One statement for all of them.
pub async fn of_requests(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    ids: &[Uuid],
) -> Result<Vec<Decision>, AppError> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let reads_all = caller
        .access
        .grants(tx, &caller.principal, REQUEST_READ)
        .await?
        .has_all();
    let rows = sqlx::query(
        "SELECT h.request_id, h.event, h.step, h.occurred_at, h.actor_membership_id, h.comment, \
                ($3 OR r.requester_membership_id = $4 OR r.assignee_membership_id IS NOT DISTINCT FROM $4 \
                 OR EXISTS (SELECT 1 FROM approval_history m WHERE m.tenant_id = h.tenant_id \
                              AND m.request_id = h.request_id AND m.event <> 'REMIND' \
                              AND (m.actor_membership_id = $4 OR m.to_membership_id = $4 \
                                   OR (m.on_behalf_of_membership_id = $4 AND m.actor_membership_id IS NOT NULL)))) AS reads \
         FROM approval_history h \
         JOIN approval_requests r ON r.tenant_id = h.tenant_id AND r.id = h.request_id \
         WHERE h.tenant_id = $1 AND h.request_id = ANY($2) AND h.event IN ('APPROVE', 'REJECT', 'RETURN', 'CANCEL') \
         ORDER BY h.occurred_at, h.id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(ids)
    .bind(reads_all)
    .bind(caller.principal.membership_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the decisions on requests"))?;
    rows.iter()
        .map(|row| {
            let at: DateTime<Utc> = row.try_get("occurred_at")?;
            let comment: Option<String> = row.try_get("comment")?;
            let reads: bool = row.try_get("reads")?;
            Ok(Decision {
                request_id: row.try_get("request_id")?,
                event: HistoryEvent::from_db(&row.try_get::<String, _>("event")?),
                step: row.try_get("step")?,
                at: Timestamp::from(at),
                membership_id: row.try_get("actor_membership_id")?,
                comment_withheld: !reads && comment.is_some(),
                comment: comment.filter(|_| reads),
            })
        })
        .collect::<Result<Vec<_>, sqlx::Error>>()
        .map_err(query_failed("decode the decisions on requests"))
}
