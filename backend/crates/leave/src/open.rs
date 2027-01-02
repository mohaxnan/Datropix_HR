//! The leaves of an employee that are not final yet, as his final settlement asks for them (T-0153 q1190-3, q1190-5, q1190-6).

use approvals::requests::RequestStatus;
use chrono::NaiveDate;
use db::TenantTx;
use kernel::AppError;
use uuid::Uuid;

use crate::changes::LeaveChangeKind;
use crate::payroll::ANNUAL_TYPE_CODE;
use crate::query_failed;

/// A leave request, or a change of an approved leave, that is not applied yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenLeave {
    /// The leave request's own id, or that of the change.
    pub id: Uuid,
    pub leave_request_id: Uuid,
    /// The change; `None` = a leave request.
    pub change: Option<LeaveChangeKind>,
    pub approval_request_id: Option<Uuid>,
    /// The leave as it stands.
    pub start_date: NaiveDate,
    pub end_date: NaiveDate,
    /// Hundredths of a day of the leave; for a change, how many it adds (below 0 = takes away).
    pub days_x100: i64,
    /// Hundredths of a day that the annual balance has less because this is open: a waiting request or extension is off it already.
    pub held_x100: i64,
    /// Hundredths of a day that the annual balance has more when this is approved than when it is refused: below 0 for a request or an
    /// extension (`held_x100`, which a refusal gives back), above 0 for a cancellation or an early return (an approval gives them back).
    /// 0 = the answer cannot move the balance.
    pub moves_x100: i64,
    /// Its approval is over and its job has not applied the answer yet. `false` = it waits for an answer.
    pub decided: bool,
}

/// What is open of `employee` that a settlement up to `last_day` counts, by the rule of [`crate::cancel::SETTLED`]: a day up to
/// `last_day` changes, or the leave has an earned balance and he was not hired again since. By its first day. A confirmation
/// of a return moves no day and is not among them.
pub async fn open_leaves(
    tx: &mut TenantTx,
    employee: Uuid,
    last_day: NaiveDate,
) -> Result<Vec<OpenLeave>, AppError> {
    let hired = people::directory::employee_facts(tx, employee)
        .await?
        .ok_or_else(AppError::internal)?
        .hire_date;
    type Row = (
        Uuid,
        Uuid,
        Option<String>,
        Option<Uuid>,
        NaiveDate,
        NaiveDate,
        i64,
        String,
    );
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT open.id, open.leave_id, open.kind, open.approval_request_id, open.start_date, open.end_date, open.days, \
                open.leave_type_code FROM ( \
           SELECT r.id, r.id AS leave_id, NULL::text AS kind, r.approval_request_id, r.start_date, r.end_date, \
                  r.days_x100::bigint AS days, r.leave_type_code, r.leave_type_id, r.start_date AS first_changed \
           FROM leave_requests r WHERE r.tenant_id = $1 AND r.employee_id = $2 AND r.status = 'PENDING' \
           UNION ALL \
           SELECT c.id, r.id, c.kind, c.approval_request_id, r.start_date, r.end_date, \
                  c.days_change_x100::bigint, r.leave_type_code, r.leave_type_id, \
                  CASE c.kind WHEN 'CANCEL' THEN r.start_date WHEN 'EXTEND' THEN c.end_date_before + 1 ELSE c.return_date END \
           FROM leave_changes c JOIN leave_requests r ON r.tenant_id = c.tenant_id AND r.id = c.leave_request_id \
           WHERE c.tenant_id = $1 AND c.employee_id = $2 AND c.status = 'PENDING' AND c.kind <> 'CONFIRM_RETURN' \
         ) AS open JOIN leave_types t ON t.tenant_id = $1 AND t.id = open.leave_type_id \
         WHERE open.first_changed <= $3 OR (t.balance_rule = 'ACCRUAL' AND $4 <= $3) \
         ORDER BY open.start_date, open.id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee)
    .bind(last_day)
    .bind(hired)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the open leaves of a settlement"))?;
    let mut found = Vec::with_capacity(rows.len());
    for (id, leave_request_id, kind, approval_request_id, start_date, end_date, days, code) in rows
    {
        let change = kind
            .map(|kind| LeaveChangeKind::from_db(&kind).ok_or_else(AppError::internal))
            .transpose()?;
        let decided = match approval_request_id {
            Some(request) => matches!(
                approvals::requests::status_of(tx, request).await?,
                Some(RequestStatus::Approved | RequestStatus::Rejected | RequestStatus::Cancelled)
            ),
            None => false,
        };
        let of_balance = if code == ANNUAL_TYPE_CODE { days } else { 0 };
        found.push(OpenLeave {
            id,
            leave_request_id,
            change,
            approval_request_id,
            start_date,
            end_date,
            days_x100: days,
            held_x100: of_balance.max(0),
            moves_x100: -of_balance,
            decided,
        });
    }
    Ok(found)
}
