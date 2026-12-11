//! Alerts of the Today board (card T-0119): the rows the daily job wrote ([`crate::generate`]),
//! shown to a reader only when the alert's employee is in his scope (an alert about no employee —
//! an overdue approval of a non-employee subject — only with a company-wide grant), with HIS read /
//! dismissed state (`today_alert_receipts`). Dismissed alerts are not listed.

use std::collections::BTreeMap;

use access::Caller;
use chrono::{DateTime, NaiveDate, Utc};
use kernel::{AppError, CivilDate, PageInfo, PageRequest, Timestamp};
use people::insights::EmployeeRef;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{Today, invalid, query_failed};

/// What an alert is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AlertKind {
    /// An identity document expires (subject = the document; detail = its type).
    DocumentExpiring,
    /// A fixed-term contract ends (subject = the contract).
    ContractEnding,
    /// A probation period ends (subject = the contract).
    ProbationEnding,
    /// An approval step is past its due time (subject = the approval request).
    ApprovalOverdue,
}

impl AlertKind {
    pub const fn db_value(self) -> &'static str {
        match self {
            AlertKind::DocumentExpiring => "DOCUMENT_EXPIRING",
            AlertKind::ContractEnding => "CONTRACT_ENDING",
            AlertKind::ProbationEnding => "PROBATION_ENDING",
            AlertKind::ApprovalOverdue => "APPROVAL_OVERDUE",
        }
    }

    fn from_db(value: &str) -> Option<Self> {
        [
            AlertKind::DocumentExpiring,
            AlertKind::ContractEnding,
            AlertKind::ProbationEnding,
            AlertKind::ApprovalOverdue,
        ]
        .into_iter()
        .find(|kind| kind.db_value() == value)
    }
}

/// One alert as the reader sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Alert {
    pub id: Uuid,
    pub kind: AlertKind,
    /// The bucket reached: 90 / 60 / 30 / 7 days before the date, 0 = the date has passed.
    pub threshold_days: i32,
    /// The employee the alert is about (null: an overdue approval about someone who is not an employee).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub employee: Option<EmployeeRef>,
    /// The identity document, contract or approval request the alert is about.
    pub subject_id: Uuid,
    /// DOCUMENT_EXPIRING: the document type code (`IQAMA`, `PASSPORT`, …); null otherwise.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub detail_code: Option<String>,
    /// Expiry / contract end / probation end / step due date.
    pub due_date: CivilDate,
    /// Days from today (Asia/Riyadh) to `due_date`; negative = passed.
    pub days_left: i32,
    pub created_at: Timestamp,
    /// The reader has opened it.
    pub read: bool,
}

/// A page of alerts, soonest due date first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AlertPage {
    pub items: Vec<Alert>,
    pub page: PageInfo,
}

/// List filter.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AlertFilter {
    /// Only alerts the reader has not read yet.
    pub unread_only: bool,
}

type AlertRow = (
    Uuid,
    String,
    i32,
    Option<Uuid>,
    Uuid,
    Option<String>,
    NaiveDate,
    DateTime<Utc>,
    bool,
);

/// Needs `today.board.read`. Alerts in the caller's scope that he has not dismissed.
pub async fn list(
    today: &Today,
    caller: &Caller<'_>,
    filter: AlertFilter,
    page: &PageRequest,
) -> Result<AlertPage, AppError> {
    let after = page.cursor.as_deref().map(decode_cursor).transpose()?;
    let day = today.today();
    let (mut tx, scope) = today.open(caller).await?;
    let (after_date, after_id) = after.unzip();
    let rows: Vec<AlertRow> = sqlx::query_as(
        "SELECT a.id, a.kind, a.threshold_days, a.employee_id, a.subject_id, a.detail_code, a.due_date, \
           a.created_at, (r.read_at IS NOT NULL) AS read \
         FROM today_alerts a \
         LEFT JOIN today_alert_receipts r \
           ON r.tenant_id = a.tenant_id AND r.alert_id = a.id AND r.membership_id = $2 \
         WHERE a.tenant_id = $1 AND r.dismissed_at IS NULL \
           AND ($3::uuid[] IS NULL OR a.employee_id = ANY($3)) \
           AND (NOT $4 OR r.read_at IS NULL) \
           AND ($5::date IS NULL OR (a.due_date, a.id) > ($5, $6)) \
         ORDER BY a.due_date, a.id LIMIT $7",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(caller.principal.membership_id)
    .bind(scope.ids())
    .bind(filter.unread_only)
    .bind(after_date)
    .bind(after_id)
    .bind(i64::from(page.limit) + 1)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list alerts"))?;
    let employee_ids: Vec<Uuid> = rows.iter().filter_map(|row| row.3).collect();
    let employees: BTreeMap<Uuid, EmployeeRef> =
        people::insights::employee_refs(&mut tx, &employee_ids)
            .await?
            .into_iter()
            .map(|employee| (employee.id, employee))
            .collect();
    tx.commit().await?;
    let mut items = Vec::with_capacity(rows.len());
    for (id, kind, threshold_days, employee_id, subject_id, detail_code, due, created_at, read) in
        rows
    {
        let kind = AlertKind::from_db(&kind).ok_or_else(|| {
            tracing::error!("unknown alert kind in the database");
            AppError::internal()
        })?;
        items.push(Alert {
            id,
            kind,
            threshold_days,
            employee: employee_id.and_then(|id| employees.get(&id).cloned()),
            subject_id,
            detail_code,
            due_date: CivilDate::from_naive(due),
            days_left: i32::try_from((due - day).num_days()).unwrap_or(i32::MAX),
            created_at: Timestamp::from(created_at),
            read,
        });
    }
    let limit = usize::try_from(page.limit).unwrap_or(usize::MAX);
    let page = if items.len() > limit {
        items.truncate(limit);
        match items.last() {
            Some(last) => PageInfo::more(format!(
                "{}_{}",
                last.due_date.as_naive().format("%Y%m%d"),
                last.id.simple()
            ))
            .map_err(|_| AppError::internal())?,
            None => PageInfo::last(),
        }
    } else {
        PageInfo::last()
    };
    Ok(AlertPage { items, page })
}

/// Number of alerts in the caller's scope he has neither read nor dismissed.
pub(crate) async fn unread_count(
    tx: &mut db::TenantTx,
    membership_id: Uuid,
    scope: &people::insights::EmployeeScope,
) -> Result<i64, AppError> {
    sqlx::query_scalar(
        "SELECT count(*) FROM today_alerts a \
         LEFT JOIN today_alert_receipts r \
           ON r.tenant_id = a.tenant_id AND r.alert_id = a.id AND r.membership_id = $2 \
         WHERE a.tenant_id = $1 AND r.id IS NULL AND ($3::uuid[] IS NULL OR a.employee_id = ANY($3))",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(membership_id)
    .bind(scope.ids())
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("count unread alerts"))
}

/// Needs `today.board.read`; 404 when the alert is unknown, 403 when it is outside the caller's scope.
/// Idempotent.
pub async fn mark_read(today: &Today, caller: &Caller<'_>, alert_id: Uuid) -> Result<(), AppError> {
    receipt(today, caller, alert_id, false).await
}

/// Needs `today.board.read`; 404 when the alert is unknown, 403 when it is outside the caller's scope. A
/// dismissed alert is also read. Idempotent. Applies to the caller only.
pub async fn dismiss(today: &Today, caller: &Caller<'_>, alert_id: Uuid) -> Result<(), AppError> {
    receipt(today, caller, alert_id, true).await
}

async fn receipt(
    today: &Today,
    caller: &Caller<'_>,
    alert_id: Uuid,
    dismiss: bool,
) -> Result<(), AppError> {
    let (mut tx, scope) = today.open(caller).await?;
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let found: Option<Option<Uuid>> =
        sqlx::query_scalar("SELECT employee_id FROM today_alerts WHERE tenant_id = $1 AND id = $2")
            .bind(tenant)
            .bind(alert_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(query_failed("find alert"))?;
    let employee_id = found.ok_or_else(AppError::not_found)?;
    let in_scope = match employee_id {
        Some(id) => scope.covers(id),
        None => scope.is_all(),
    };
    if !in_scope {
        tracing::info!("access denied: alert outside the caller's scope");
        return Err(access::AccessDenied.into());
    }
    let now = today.now();
    sqlx::query(
        "INSERT INTO today_alert_receipts (tenant_id, alert_id, membership_id, read_at, dismissed_at) \
         VALUES ($1, $2, $3, $4, CASE WHEN $5 THEN $4 END) \
         ON CONFLICT (tenant_id, alert_id, membership_id) DO UPDATE SET \
           read_at = coalesce(today_alert_receipts.read_at, EXCLUDED.read_at), \
           dismissed_at = coalesce(today_alert_receipts.dismissed_at, EXCLUDED.dismissed_at)",
    )
    .bind(tenant)
    .bind(alert_id)
    .bind(caller.principal.membership_id)
    .bind(now)
    .bind(dismiss)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("write alert receipt"))?;
    tx.commit().await?;
    Ok(())
}

fn decode_cursor(cursor: &str) -> Result<(NaiveDate, Uuid), AppError> {
    let bad = || invalid("cursor", "INVALID_VALUE");
    let (date, id) = cursor.split_once('_').ok_or_else(bad)?;
    let date = NaiveDate::parse_from_str(date, "%Y%m%d").map_err(|_| bad())?;
    Ok((date, Uuid::try_parse(id).map_err(|_| bad())?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_round_trip() {
        for kind in [
            AlertKind::DocumentExpiring,
            AlertKind::ContractEnding,
            AlertKind::ProbationEnding,
            AlertKind::ApprovalOverdue,
        ] {
            assert_eq!(AlertKind::from_db(kind.db_value()), Some(kind));
        }
        assert_eq!(AlertKind::from_db("OTHER"), None);
    }

    #[test]
    fn cursors() {
        let id = Uuid::now_v7();
        let cursor = format!("20261211_{}", id.simple());
        assert_eq!(
            decode_cursor(&cursor).unwrap(),
            (NaiveDate::from_ymd_opt(2026, 12, 11).unwrap(), id)
        );
        assert!(decode_cursor("2026-12-11").is_err());
        assert!(decode_cursor("x_y").is_err());
    }
}
