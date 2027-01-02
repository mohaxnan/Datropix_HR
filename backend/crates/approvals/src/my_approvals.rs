//! The list of one approver (T-0298): what waits for him (the rule of [`crate::requests::inbox`]) and what was decided by him or in
//! his name. He may open every one of them, so nothing here tells of a request out of his reach.

use access::Caller;
use kernel::{AppError, PageInfo, PageRequest};
use serde::Serialize;
use sqlx::Row;

use crate::counts::RequestStatusCounts;
use crate::engine::request_columns;
use crate::requests::{
    ApprovalRequest, Found, RequestStatus, fill_refusals, found, request_page,
    waiting_for_membership,
};
use crate::{Approvals, cursor, query_failed, require_module_access, saudi_date};

/// Which of them; everything unset = all.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MyApprovalsFilter {
    /// Type name, request number or a person of the request, as in `listMyRequests`.
    pub q: Option<String>,
    pub status: Option<RequestStatus>,
    /// Waits for him now, or does not.
    pub waiting: Option<bool>,
}

/// A request that waits for you or on which you decided.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct MyApproval {
    pub request: ApprovalRequest,
    /// It waits for your decision now. Only then `request` has `bulk_refusal` and `approve_refusal`.
    pub waiting: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct MyApprovalPage {
    pub items: Vec<MyApproval>,
    pub page: PageInfo,
}

/// For the chips above the list.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct MyApprovalCounts {
    /// Wait for your decision now.
    pub waiting: i64,
    pub states: RequestStatusCounts,
}

/// `$1` tenant, `$2` membership, `$3` to `$5` see [`found`], `$6` today (Saudi time). `waits` is a column of `w`.
/// A row of the system that names somebody gives him no part in the request (T-0236), so it does not count as his decision.
macro_rules! my_approvals {
    () => {
        concat!(
            " FROM approval_requests r JOIN approval_request_types t \
                ON t.tenant_id = r.tenant_id AND t.id = r.request_type_id \
              CROSS JOIN LATERAL (SELECT COALESCE(",
            waiting_for_membership!("$6"),
            ", false) AS waits) w \
              WHERE r.tenant_id = $1 AND (w.waits OR EXISTS (SELECT 1 FROM approval_history h \
                WHERE h.tenant_id = $1 AND h.request_id = r.id AND h.event IN ('APPROVE', 'REJECT', 'RETURN') \
                  AND h.actor_membership_id IS NOT NULL \
                  AND (h.actor_membership_id = $2 OR h.on_behalf_of_membership_id = $2)))",
            found!()
        )
    };
}

/// The caller's approvals that fit `filter`, newest first.
pub async fn list(
    engine: &Approvals,
    caller: &Caller<'_>,
    filter: &MyApprovalsFilter,
    page: &PageRequest,
) -> Result<MyApprovalPage, AppError> {
    let (after_at, after_id) = page
        .cursor
        .as_deref()
        .map(cursor::decode)
        .transpose()?
        .unzip();
    let mut tx = engine
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    require_module_access(&mut tx, caller).await?;
    let found = Found::by(engine, &mut tx, filter.q.as_deref()).await?;
    let rows = sqlx::query(concat!(
        "SELECT ",
        request_columns!(),
        ", w.waits",
        my_approvals!(),
        " AND ($7::text IS NULL OR r.status = $7) AND ($8::boolean IS NULL OR w.waits = $8) \
            AND ($9::timestamptz IS NULL OR (r.created_at, r.id) < ($9, $10)) \
          ORDER BY r.created_at DESC, r.id DESC LIMIT $11"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(caller.principal.membership_id)
    .bind(found.text())
    .bind(found.number())
    .bind(found.people())
    .bind(saudi_date(engine.now()))
    .bind(filter.status.map(RequestStatus::db_value))
    .bind(filter.waiting)
    .bind(after_at)
    .bind(after_id)
    .bind(i64::from(page.limit) + 1)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list my approvals"))?;
    let waits = rows
        .iter()
        .map(|row| row.try_get::<bool, _>("waits"))
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("read my approvals"))?;
    let mut requests = request_page(&rows, page.limit)?;
    let waiting = waits.iter().copied();
    fill_refusals(
        engine,
        &mut tx,
        caller,
        requests.items.iter_mut(),
        &rows,
        waiting,
    )
    .await?;
    crate::names::fill(engine, &mut tx, &mut requests.items, &mut []).await?;
    crate::shares::band(engine, &mut tx, caller, &mut requests.items).await?;
    tx.commit().await?;
    Ok(MyApprovalPage {
        items: requests
            .items
            .into_iter()
            .zip(waits)
            .map(|(request, waiting)| MyApproval { request, waiting })
            .collect(),
        page: requests.page,
    })
}

/// How many of the caller's approvals that fit `q` wait for him and are in each state.
pub async fn counts(
    engine: &Approvals,
    caller: &Caller<'_>,
    q: Option<&str>,
) -> Result<MyApprovalCounts, AppError> {
    let mut tx = engine
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    require_module_access(&mut tx, caller).await?;
    let found = Found::by(engine, &mut tx, q).await?;
    let rows: Vec<(String, i64, i64)> = sqlx::query_as(concat!(
        "SELECT r.status, count(*), count(*) FILTER (WHERE w.waits)",
        my_approvals!(),
        " GROUP BY r.status"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(caller.principal.membership_id)
    .bind(found.text())
    .bind(found.number())
    .bind(found.people())
    .bind(saudi_date(engine.now()))
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("count my approvals"))?;
    tx.commit().await?;
    Ok(MyApprovalCounts {
        // Only requests IN_APPROVAL wait, so at most one row is not 0.
        waiting: rows.iter().map(|(_, _, waiting)| waiting).sum(),
        states: RequestStatusCounts::of(
            rows.into_iter()
                .map(|(status, count, _)| (status, count))
                .collect(),
        )?,
    })
}
