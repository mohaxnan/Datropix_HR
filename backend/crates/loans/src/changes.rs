//! The employee's requests to change his repaying loan (card T-0154, spec 13 §6): POSTPONE,
//! RESCHEDULE or SETTLE, through the approvals type `loan_change` (default: HR administrator; the
//! engine never lets the requester or the employee decide). One open request per loan.
//!
//! On approval (the decision job, [`apply_decision`]): a POSTPONE / RESCHEDULE is applied by the
//! system with the same rules as the HR action (APPLIED), or recorded NOT_APPLIED with the reason
//! code when it is no longer possible (held by payroll meanwhile, limit reached, …); a SETTLE waits
//! for HR to record the payment (APPROVED → APPLIED by `settle` with `change_request_id`), unless an
//! early payment was recorded since the request was sent (NOT_APPLIED `PAID_MEANWHILE`, T-0193).
//! The employee is told (LOAN_CHANGE_DECIDED) and `loan.change.decided` is published.
//!
//! An approved SETTLE nobody paid ends without a payment (T-0196): HR closes it with a reason
//! ([`close`], NOT_APPLIED `NOT_PAID`) or the employee withdraws it ([`withdraw`], `WITHDRAWN`).

use access::Caller;
use alerts::{NotificationKind, NotificationParams};
use approvals::requests::SubmitInput;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, Money, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sqlx::Row;
use uuid::Uuid;

use crate::lifecycle::{
    ChangeBy, Event, MAX_POSTPONE, ReschedulePlanInput, SettleEffect, apply_postpone,
    apply_reschedule, check_reason, lock_with_schedule, plan_reschedule, record_event, runs_from,
};
use crate::loans::{
    InstallmentStatus, Loan, format_month, load, lock, parse_month, require_manage,
    require_repaying,
};
use crate::schedule::month_start;
use crate::{
    CHANGE_APPROVAL_TYPE_CODE, LOAN_CHANGE_DECIDED_EVENT, LOAN_MANAGE, LOAN_READ, LOAN_REQUEST,
    Loans, PayrollMonths, conflict, ensure_setup, invalid, notices, query_failed,
    require_on_employee,
};

pub const LOAN_CHANGE_REQUESTED: Action = Action::new("loans.loan.change_request");
pub const LOAN_CHANGE_CLOSED: Action = Action::new("loans.loan.change_close");
const MAX_REASON: usize = 300;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LoanChangeKind {
    Postpone,
    Reschedule,
    Settle,
}

impl LoanChangeKind {
    const fn db_value(self) -> &'static str {
        match self {
            LoanChangeKind::Postpone => "POSTPONE",
            LoanChangeKind::Reschedule => "RESCHEDULE",
            LoanChangeKind::Settle => "SETTLE",
        }
    }

    fn from_db(value: &str) -> Option<Self> {
        match value {
            "POSTPONE" => Some(LoanChangeKind::Postpone),
            "RESCHEDULE" => Some(LoanChangeKind::Reschedule),
            "SETTLE" => Some(LoanChangeKind::Settle),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LoanChangeStatus {
    Pending,
    /// SETTLE approved: waits for HR to record the payment.
    Approved,
    Applied,
    /// Approved but no longer possible (`outcome_code`).
    NotApplied,
    Rejected,
    Cancelled,
}

impl LoanChangeStatus {
    const fn db_value(self) -> &'static str {
        match self {
            LoanChangeStatus::Pending => "PENDING",
            LoanChangeStatus::Approved => "APPROVED",
            LoanChangeStatus::Applied => "APPLIED",
            LoanChangeStatus::NotApplied => "NOT_APPLIED",
            LoanChangeStatus::Rejected => "REJECTED",
            LoanChangeStatus::Cancelled => "CANCELLED",
        }
    }

    fn from_db(value: &str) -> Option<Self> {
        [
            LoanChangeStatus::Pending,
            LoanChangeStatus::Approved,
            LoanChangeStatus::Applied,
            LoanChangeStatus::NotApplied,
            LoanChangeStatus::Rejected,
            LoanChangeStatus::Cancelled,
        ]
        .into_iter()
        .find(|s| s.db_value() == value)
    }
}

/// An employee's request to change his repaying loan.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct LoanChangeInput {
    pub kind: LoanChangeKind,
    pub installment_seqs: Option<Vec<i32>>,
    pub installment_count: Option<i32>,
    pub monthly_amount: Option<Money>,
    /// `YYYY-MM`.
    pub from_month: Option<String>,
    pub amount: Option<Money>,
    pub effect: Option<SettleEffect>,
    pub intended_on: Option<CivilDate>,
    /// Up to 300 characters.
    pub reason: Option<String>,
}

/// HR closes an approved early-payment request that was not paid.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct CloseLoanChangeInput {
    /// 10–300 characters; the employee sees it on his loan. Never logged.
    pub reason: String,
}

/// The employee withdraws his approved early-payment request before it is paid.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct WithdrawLoanChangeInput {
    /// Up to 300 characters.
    pub reason: Option<String>,
}

/// An employee's request to change his loan, with its approval and outcome.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LoanChangeRequest {
    pub id: Uuid,
    pub loan_id: Uuid,
    pub kind: LoanChangeKind,
    pub status: LoanChangeStatus,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub outcome_code: Option<String>,
    pub installment_seqs: Vec<i32>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub installment_count: Option<i32>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub monthly_amount: Option<Money>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub from_month: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub amount: Option<Money>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub effect: Option<SettleEffect>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub intended_on: Option<CivilDate>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub reason: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub approval_request_id: Option<Uuid>,
    pub created_at: Timestamp,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub decided_at: Option<Timestamp>,
    /// When an approved early-payment request ended without a payment (`outcome_code` NOT_PAID or
    /// WITHDRAWN). Left out otherwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub closed_at: Option<Timestamp>,
    /// Why it ended without a payment, if a reason was given. Left out otherwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub close_reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LoanChangeRequestList {
    pub items: Vec<LoanChangeRequest>,
}

/// The stored payload (what was asked), the same keys as the input.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
struct Payload {
    #[serde(default)]
    installment_seqs: Vec<i32>,
    installment_count: Option<i32>,
    monthly_amount: Option<i64>,
    from_month: Option<String>,
    amount: Option<i64>,
    effect: Option<SettleEffect>,
    intended_on: Option<NaiveDate>,
    /// SETTLE: the early payments recorded on the loan when this was asked (T-0193).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    settlements_before: Option<i64>,
    /// What the approver is shown besides kind and loan_id (T-0193): the approval's own facts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    facts: Option<Map<String, Value>>,
}

fn optional_reason(reason: Option<&str>) -> Result<Option<&str>, AppError> {
    let reason = reason.map(str::trim).filter(|r| !r.is_empty());
    if reason.is_some_and(|r| r.chars().count() > MAX_REASON) {
        return Err(invalid("reason", "TOO_LONG"));
    }
    Ok(reason)
}

/// The employee asks to change his OWN repaying loan (`loans.loan.request`). 404 unknown / out of
/// read scope; 403 someone else's loan; 409 NOT_REPAYING / PENDING_REQUEST; field errors as for
/// the HR actions. Audited (no reason text).
pub async fn create(
    module: &Loans,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    loan_id: Uuid,
    input: &LoanChangeInput,
) -> Result<LoanChangeRequest, AppError> {
    let kind = input.kind;
    let reason = optional_reason(input.reason.as_deref())?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, LOAN_REQUEST).await?;
    let loan = lock_with_schedule(&mut tx, loan_id).await?;
    require_own(&mut tx, caller, &loan).await?;
    if require_repaying(&loan).is_err() {
        return Err(conflict(
            "Only a loan being repaid can be changed.",
            "status",
            "NOT_REPAYING",
        ));
    }
    let employee = people::directory::employee_facts(&mut tx, loan.employee_id)
        .await?
        .ok_or_else(AppError::internal)?;
    let payload = check_request(&mut tx, module, &loan, &employee, kind, input).await?;
    // An approved early payment HR has not recorded yet is open too: a second one would let the
    // same money be recorded twice (T-0193).
    let pending: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM loan_change_requests WHERE tenant_id = $1 AND loan_id = $2 \
           AND (status = 'PENDING' OR ($3 AND kind = 'SETTLE' AND status = 'APPROVED')))",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(loan_id)
    .bind(kind == LoanChangeKind::Settle)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("check pending change"))?;
    if pending {
        return Err(conflict(
            "This loan already has an open change request.",
            "loan_id",
            "PENDING_REQUEST",
        ));
    }
    ensure_setup(&mut tx).await?;
    let payload_json = serde_json::to_value(&payload).map_err(|_| AppError::internal())?;
    let mut facts = payload.facts.unwrap_or_default();
    facts.insert("kind".to_owned(), json!(kind.db_value()));
    facts.insert("loan_id".to_owned(), json!(loan_id));
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO loan_change_requests (tenant_id, loan_id, employee_id, kind, payload, reason, \
         requested_by_membership_id) VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(loan_id)
    .bind(loan.employee_id)
    .bind(kind.db_value())
    .bind(&payload_json)
    .bind(reason)
    .bind(caller.principal.membership_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("insert change request"))?;
    let approval = approvals::requests::submit_in(
        &module.approvals,
        &mut tx,
        caller,
        meta,
        &SubmitInput {
            request_type_code: CHANGE_APPROVAL_TYPE_CODE.to_owned(),
            subject_ref: Some(loan.employee_id),
            entity_ref: Some(id),
            facts: Some(Value::Object(facts)),
        },
    )
    .await?;
    sqlx::query(
        "UPDATE loan_change_requests SET approval_request_id = $3 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(approval.id)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("link change approval"))?;
    record_event(
        &mut tx,
        loan_id,
        Event {
            kind: "CHANGE_REQUESTED",
            change_request_id: Some(id),
            actor: Some(caller.principal.membership_id),
            ..Event::default()
        },
    )
    .await?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: LOAN_CHANGE_REQUESTED,
            entity_type: "loan_change_request",
            entity_id: Some(id),
            before: None,
            after: Some(json!({
                "loan_id": loan_id, "kind": kind, "payload": payload_json,
                "approval_request_id": approval.id,
            })),
        },
    )
    .await?;
    let created = get_one(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    tx.commit().await?;
    Ok(created)
}

/// His own loan only: readers learn it exists (403), others get the read check's answer.
async fn require_own(tx: &mut TenantTx, caller: &Caller<'_>, loan: &Loan) -> Result<(), AppError> {
    let own = people::directory::employee_of_membership(tx, caller.principal.membership_id).await?;
    if own == Some(loan.employee_id) {
        return Ok(());
    }
    require_on_employee(tx, caller, LOAN_READ, loan.employee_id).await?;
    Err(access::AccessDenied.into())
}

/// The request's own checks (the same rules the HR action applies when it is approved), and the
/// facts that tell the approver what is asked: months, amounts and the new plan, never the reason.
async fn check_request(
    tx: &mut TenantTx,
    module: &Loans,
    loan: &Loan,
    employee: &people::directory::EmployeeFacts,
    kind: LoanChangeKind,
    input: &LoanChangeInput,
) -> Result<Payload, AppError> {
    let mut payload = Payload::default();
    let mut facts = Map::new();
    let mut fact = |key: &str, value: Value| facts.insert(key.to_owned(), value);
    match kind {
        LoanChangeKind::Postpone => {
            let seqs = input
                .installment_seqs
                .clone()
                .filter(|s| !s.is_empty())
                .ok_or_else(|| invalid("installment_seqs", "REQUIRED"))?;
            let mut distinct = seqs.clone();
            distinct.sort_unstable();
            distinct.dedup();
            if distinct.len() != seqs.len() || seqs.len() > MAX_POSTPONE {
                return Err(invalid("installment_seqs", "INVALID_VALUE"));
            }
            let mut months = Vec::new();
            let mut total = 0;
            for seq in &seqs {
                let row = loan
                    .installments
                    .iter()
                    .find(|i| i.seq == *seq)
                    .ok_or_else(|| invalid("installment_seqs", "UNKNOWN"))?;
                if row.status != InstallmentStatus::Scheduled {
                    return Err(invalid("installment_seqs", "NOT_OPEN"));
                }
                if row.payroll_run_id.is_some() {
                    return Err(conflict(
                        "This installment is in a payroll being calculated.",
                        "installment_seqs",
                        "IN_PAYROLL",
                    ));
                }
                months.push(row.due_month.as_str());
                total += row.amount.halalas();
            }
            // At most MAX_POSTPONE × "YYYY-MM": inside the length of a text fact.
            months.sort_unstable();
            fact("months", json!(months.join(",")));
            fact("postponed_amount", json!(total));
            payload.installment_seqs = seqs;
        }
        LoanChangeKind::Reschedule => {
            let plan = ReschedulePlanInput {
                from_month: input
                    .from_month
                    .clone()
                    .ok_or_else(|| invalid("from_month", "REQUIRED"))?,
                installment_count: input.installment_count,
                monthly_amount: input.monthly_amount,
            };
            let from = runs_from(loan, month_start(module.today()))?;
            let runs = module
                .payroll_months
                .read_runs(tx, loan.employee_id, from, &[])
                .await?;
            let plan_now = plan_reschedule(tx, &runs, loan, employee, &plan, module.today());
            let planned = plan_now.await?.planned;
            if let (Some(first), Some(last)) = (planned.first(), planned.last()) {
                fact("from_month", json!(format_month(first.due_month)));
                fact("last_month", json!(format_month(last.due_month)));
                fact("installment_count", json!(planned.len()));
                fact("monthly_amount", json!(first.amount));
            }
            payload.from_month = Some(plan.from_month);
            payload.installment_count = plan.installment_count;
            payload.monthly_amount = plan.monthly_amount.map(Money::halalas);
        }
        LoanChangeKind::Settle => {
            let free: i64 = loan.free().iter().map(|i| i.amount.halalas()).sum();
            if input
                .amount
                .is_some_and(|amount| amount.halalas() < 1 || amount.halalas() > free)
            {
                return Err(invalid("amount", "ABOVE_FREE_BALANCE"));
            }
            if input
                .intended_on
                .is_some_and(|d| d.as_naive() < module.today())
            {
                return Err(invalid("intended_on", "IN_THE_PAST"));
            }
            // As `settle` records it: no amount, or all of it, pays the whole free balance.
            let amount = input.amount.map_or(free, Money::halalas);
            let effect = if amount == free {
                "FULL"
            } else {
                input
                    .effect
                    .unwrap_or(SettleEffect::FewerInstallments)
                    .db_value()
            };
            fact("settle_amount", json!(amount));
            fact("effect", json!(effect));
            if let Some(day) = input.intended_on {
                fact("intended_on", json!(day));
            }
            payload.amount = input.amount.map(Money::halalas);
            payload.effect = input.effect;
            payload.intended_on = input.intended_on.map(|d| d.as_naive());
            payload.settlements_before = Some(recorded_settlements(tx, loan.id).await?);
        }
    }
    payload.facts = Some(facts);
    Ok(payload)
}

macro_rules! change_columns {
    () => {
        "id, loan_id, kind, status, outcome_code, payload, reason, approval_request_id, created_at, decided_at, \
         closed_at, close_reason"
    };
}

/// Every change request of the loan, newest first. Needs `loans.loan.read` on the employee.
pub async fn list(
    module: &Loans,
    caller: &Caller<'_>,
    loan_id: Uuid,
) -> Result<LoanChangeRequestList, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, LOAN_READ).await?;
    let loan = load(&mut tx, loan_id)
        .await?
        .ok_or_else(AppError::not_found)?;
    require_on_employee(&mut tx, caller, LOAN_READ, loan.employee_id).await?;
    let rows = sqlx::query(concat!(
        "SELECT ",
        change_columns!(),
        " FROM loan_change_requests WHERE tenant_id = $1 AND loan_id = $2 ORDER BY created_at DESC, id DESC"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(loan_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list change requests"))?;
    let items = rows
        .iter()
        .map(to_request)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode change request"))?;
    tx.commit().await?;
    Ok(LoanChangeRequestList { items })
}

async fn get_one(tx: &mut TenantTx, id: Uuid) -> Result<Option<LoanChangeRequest>, AppError> {
    let row = sqlx::query(concat!(
        "SELECT ",
        change_columns!(),
        " FROM loan_change_requests WHERE tenant_id = $1 AND id = $2"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find change request"))?;
    row.as_ref()
        .map(to_request)
        .transpose()
        .map_err(query_failed("decode change request"))
}

fn to_request(row: &sqlx::postgres::PgRow) -> Result<LoanChangeRequest, sqlx::Error> {
    let kind: String = row.try_get("kind")?;
    let status: String = row.try_get("status")?;
    let payload: Value = row.try_get("payload")?;
    let payload: Payload =
        serde_json::from_value(payload).map_err(|e| sqlx::Error::Decode(Box::new(e)))?;
    let created: DateTime<Utc> = row.try_get("created_at")?;
    let decided: Option<DateTime<Utc>> = row.try_get("decided_at")?;
    let closed: Option<DateTime<Utc>> = row.try_get("closed_at")?;
    Ok(LoanChangeRequest {
        id: row.try_get("id")?,
        loan_id: row.try_get("loan_id")?,
        kind: LoanChangeKind::from_db(&kind)
            .ok_or_else(|| sqlx::Error::Decode("unknown kind".into()))?,
        status: LoanChangeStatus::from_db(&status)
            .ok_or_else(|| sqlx::Error::Decode("unknown status".into()))?,
        outcome_code: row.try_get("outcome_code")?,
        installment_seqs: payload.installment_seqs,
        installment_count: payload.installment_count,
        monthly_amount: payload.monthly_amount.map(Money::from_halalas),
        from_month: payload.from_month,
        amount: payload.amount.map(Money::from_halalas),
        effect: payload.effect,
        intended_on: payload.intended_on.map(CivilDate::from_naive),
        reason: row.try_get("reason")?,
        approval_request_id: row.try_get("approval_request_id")?,
        created_at: Timestamp::from_datetime(created),
        decided_at: decided.map(Timestamp::from_datetime),
        closed_at: closed.map(Timestamp::from_datetime),
        close_reason: row.try_get("close_reason")?,
    })
}

/// `outcome_code` of an approved SETTLE request when an early payment was recorded after it was sent
/// (T-0193): the money is already in the loan, so nothing waits for HR any more.
pub const PAID_MEANWHILE: &str = "PAID_MEANWHILE";

/// The early payments recorded on the loan so far, with or without a request.
async fn recorded_settlements(tx: &mut TenantTx, loan_id: Uuid) -> Result<i64, AppError> {
    sqlx::query_scalar(
        "SELECT count(*) FROM loan_events WHERE tenant_id = $1 AND loan_id = $2 AND kind = 'SETTLED_EARLY'",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(loan_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("count early payments"))
}

/// `settle` WITHOUT `change_request_id` (T-0193): refused while an approved settlement of this loan
/// waits for its payment (409 `change_request_id` APPROVED_REQUEST_OPEN), or the same money could be
/// recorded again against the request. The loan is locked by the caller; the decision takes the same
/// lock, so the two cannot pass each other.
pub(crate) async fn refuse_beside_approved(
    tx: &mut TenantTx,
    loan_id: Uuid,
) -> Result<(), AppError> {
    let open: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM loan_change_requests WHERE tenant_id = $1 AND loan_id = $2 \
           AND kind = 'SETTLE' AND status = 'APPROVED')",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(loan_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("check approved settlement"))?;
    if open {
        return Err(conflict(
            "An approved early payment of this loan waits to be recorded: record it on that request.",
            "change_request_id",
            "APPROVED_REQUEST_OPEN",
        ));
    }
    Ok(())
}

/// `settle` with `change_request_id`: the request must be this loan's APPROVED SETTLE request
/// (409 `change_request_id` NOT_APPROVED); it becomes APPLIED.
pub(crate) async fn mark_settle_applied(
    tx: &mut TenantTx,
    loan_id: Uuid,
    request_id: Uuid,
) -> Result<(), AppError> {
    let updated = sqlx::query(
        "UPDATE loan_change_requests SET status = 'APPLIED' WHERE tenant_id = $1 AND id = $2 AND loan_id = $3 \
         AND kind = 'SETTLE' AND status = 'APPROVED'",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(request_id)
    .bind(loan_id)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("apply settle request"))?;
    if updated.rows_affected() != 1 {
        return Err(conflict(
            "The change request is not an approved settlement of this loan.",
            "change_request_id",
            "NOT_APPROVED",
        ));
    }
    Ok(())
}

/// `outcome_code` of an approved early payment HR closed because it was not paid (T-0196).
pub const NOT_PAID: &str = "NOT_PAID";
/// `outcome_code` of an approved early payment the employee withdrew before it was paid (T-0196).
pub const WITHDRAWN: &str = "WITHDRAWN";

/// HR closes an approved early-payment request nobody paid (T-0196). Needs `loans.loan.manage` on
/// the employee, never on one's own loan. 404 unknown or of another loan; 409 NOT_OPEN unless it is
/// an approved SETTLE. Afterwards the employee may send a new request and a payment may be recorded
/// without one. Audited (no reason text); notice LOAN_CHANGE_DECIDED.
pub async fn close(
    module: &Loans,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    loan_id: Uuid,
    request_id: Uuid,
    input: &CloseLoanChangeInput,
) -> Result<LoanChangeRequest, AppError> {
    let reason = check_reason(&input.reason)?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, LOAN_MANAGE).await?;
    let loan = lock(&mut tx, loan_id).await?;
    require_manage(&mut tx, caller, &loan).await?;
    let reason = Some(reason.as_str());
    let closed = end_unpaid(&mut tx, caller, meta, loan_id, request_id, NOT_PAID, reason).await?;
    notices::to_employee(
        &mut tx,
        NotificationKind::LoanChangeDecided,
        loan_id,
        loan.employee_id,
        NotificationParams {
            decision: Some(closed.status.db_value().to_owned()),
            ..NotificationParams::default()
        },
        // Not the key of the approval's notice, or this one would be dropped as a repeat.
        Some(format!("{}-closed", request_id.simple())),
    )
    .await?;
    tx.commit().await?;
    Ok(closed)
}

/// The employee withdraws his OWN approved early-payment request before it is paid (T-0196;
/// `loans.loan.request`; a PENDING one is withdrawn through its approval). 403 someone else's; the
/// other refusals as for [`close`]. Audited (no reason text); nobody is notified.
pub async fn withdraw(
    module: &Loans,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    loan_id: Uuid,
    request_id: Uuid,
    input: &WithdrawLoanChangeInput,
) -> Result<LoanChangeRequest, AppError> {
    let reason = optional_reason(input.reason.as_deref())?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, LOAN_REQUEST).await?;
    let loan = lock(&mut tx, loan_id).await?;
    require_own(&mut tx, caller, &loan).await?;
    let closed = end_unpaid(
        &mut tx, caller, meta, loan_id, request_id, WITHDRAWN, reason,
    )
    .await?;
    tx.commit().await?;
    Ok(closed)
}

/// APPROVED SETTLE → NOT_APPLIED with `outcome`. The caller holds the lock of the loan, as `settle`
/// does: of a payment and a closing at the same moment exactly one gets through. The request itself
/// is not locked first: [`apply_decision`] locks it before the loan, so waiting for it here could
/// deadlock.
async fn end_unpaid(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    loan_id: Uuid,
    request_id: Uuid,
    outcome: &'static str,
    reason: Option<&str>,
) -> Result<LoanChangeRequest, AppError> {
    get_one(tx, request_id)
        .await?
        .filter(|request| request.loan_id == loan_id)
        .ok_or_else(AppError::not_found)?;
    let updated = sqlx::query(
        "UPDATE loan_change_requests SET status = 'NOT_APPLIED', outcome_code = $4, closed_at = now(), \
         closed_by_membership_id = $5, close_reason = $6 \
         WHERE tenant_id = $1 AND id = $2 AND loan_id = $3 AND kind = 'SETTLE' AND status = 'APPROVED'",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(request_id)
    .bind(loan_id)
    .bind(outcome)
    .bind(caller.principal.membership_id)
    .bind(reason)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("close change request"))?;
    if updated.rows_affected() != 1 {
        return Err(conflict(
            "Only an approved early payment that is not recorded yet can be closed.",
            "status",
            "NOT_OPEN",
        ));
    }
    record_event(
        tx,
        loan_id,
        Event {
            kind: "CHANGE_CLOSED",
            reason,
            change_request_id: Some(request_id),
            actor: Some(caller.principal.membership_id),
            ..Event::default()
        },
    )
    .await?;
    audit::record(
        tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: LOAN_CHANGE_CLOSED,
            entity_type: "loan_change_request",
            entity_id: Some(request_id),
            before: Some(json!({ "status": LoanChangeStatus::Approved })),
            after: Some(json!({
                "loan_id": loan_id, "status": LoanChangeStatus::NotApplied, "outcome_code": outcome,
                "has_reason": reason.is_some(),
            })),
        },
    )
    .await?;
    get_one(tx, request_id)
        .await?
        .ok_or_else(AppError::internal)
}

/// `outcome_code` of an approved change whose job ran out of attempts on an unexpected (server)
/// error while applying it (T-0166).
pub const APPLY_FAILED: &str = "APPLY_FAILED";

/// The decision of one change request (worker job, in its transaction). Idempotent: a request
/// that is no longer PENDING with that approval is left alone (the row is locked, and APPLIED is
/// written in the same transaction as the schedule change, so a retried job never applies twice).
/// Returns the new status, or `None`.
///
/// `last_attempt` (T-0166): a transient failure while applying (`PAYROLL_BUSY`, a server error)
/// is returned so the job retries; on the job's last attempt it is recorded instead as
/// NOT_APPLIED (`PAYROLL_BUSY` / [`APPLY_FAILED`]) after rolling back to the savepoint, in this
/// same transaction, and the employee is told as for any other NOT_APPLIED.
pub(crate) async fn apply_decision(
    tx: &mut TenantTx,
    months: &dyn PayrollMonths,
    request_id: Uuid,
    approval_request_id: Uuid,
    approved: Option<bool>,
    today: NaiveDate,
    last_attempt: bool,
) -> Result<Option<LoanChangeStatus>, AppError> {
    let row: Option<(Uuid, Uuid, String, String, Value, Option<String>)> = sqlx::query_as(
        "SELECT loan_id, employee_id, kind, status, payload, reason FROM loan_change_requests \
         WHERE tenant_id = $1 AND id = $2 AND approval_request_id = $3 FOR UPDATE",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(request_id)
    .bind(approval_request_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("lock change request"))?;
    let Some((loan_id, employee_id, kind, status, payload, reason)) = row else {
        return Ok(None);
    };
    if status != LoanChangeStatus::Pending.db_value() {
        return Ok(None);
    }
    let kind = LoanChangeKind::from_db(&kind).ok_or_else(AppError::internal)?;
    let payload: Payload = serde_json::from_value(payload).map_err(|_| AppError::internal())?;
    let (next, outcome) = match approved {
        None => (LoanChangeStatus::Cancelled, None),
        Some(false) => (LoanChangeStatus::Rejected, None),
        Some(true) => {
            // Applied inside a savepoint: a refusal leaves no partial change behind.
            sqlx::query("SAVEPOINT loan_change")
                .execute(&mut **tx)
                .await
                .map_err(query_failed("savepoint"))?;
            let by = ChangeBy {
                actor: None,
                reason: reason.as_deref(),
                change_request_id: Some(request_id),
                today,
            };
            match apply_approved(tx, months, loan_id, kind, &payload, by).await {
                // HR still has to record the payment.
                Ok(()) if kind == LoanChangeKind::Settle => (LoanChangeStatus::Approved, None),
                Ok(()) => (LoanChangeStatus::Applied, None),
                // T-0164: a payroll run of that month is being processed right now; a server
                // error may be transient too. Retried later, while attempts are left (T-0166).
                Err(error) if !last_attempt && is_transient(&error) => return Err(error),
                Err(error) => {
                    sqlx::query("ROLLBACK TO SAVEPOINT loan_change")
                        .execute(&mut **tx)
                        .await
                        .map_err(query_failed("rollback savepoint"))?;
                    let code = if error.is_server_error() {
                        tracing::warn!(
                            change_request_id = %request_id,
                            "loan change not applied: attempts exhausted on a server error"
                        );
                        APPLY_FAILED.to_owned()
                    } else {
                        error
                            .details
                            .first()
                            .map_or_else(|| "NOT_POSSIBLE".to_owned(), |d| d.code.clone())
                    };
                    (LoanChangeStatus::NotApplied, Some(code))
                }
            }
        }
    };
    sqlx::query(
        "UPDATE loan_change_requests SET status = $3, outcome_code = $4, decided_at = now() \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(request_id)
    .bind(next.db_value())
    .bind(outcome.as_deref())
    .execute(&mut **tx)
    .await
    .map_err(query_failed("decide change request"))?;
    record_event(
        tx,
        loan_id,
        Event {
            kind: "CHANGE_DECIDED",
            change_request_id: Some(request_id),
            ..Event::default()
        },
    )
    .await?;
    notices::to_employee(
        tx,
        NotificationKind::LoanChangeDecided,
        loan_id,
        employee_id,
        NotificationParams {
            decision: Some(next.db_value().to_owned()),
            ..NotificationParams::default()
        },
        Some(request_id.simple().to_string()),
    )
    .await?;
    notices::publish(
        tx,
        LOAN_CHANGE_DECIDED_EVENT,
        loan_id,
        employee_id,
        Some(request_id),
    )
    .await?;
    Ok(Some(next))
}

/// Worth another attempt of the decision job: payroll busy (409 `PAYROLL_BUSY`) or a server error.
fn is_transient(error: &AppError) -> bool {
    error.is_server_error() || error.details.iter().any(|d| d.code == crate::PAYROLL_BUSY)
}

async fn apply_approved(
    tx: &mut TenantTx,
    months: &dyn PayrollMonths,
    loan_id: Uuid,
    kind: LoanChangeKind,
    payload: &Payload,
    by: ChangeBy<'_>,
) -> Result<(), AppError> {
    let loan = lock_with_schedule(tx, loan_id).await?;
    // Requests from before T-0193 have no count to compare with.
    if let Some(before) = payload.settlements_before
        && recorded_settlements(tx, loan_id).await? > before
    {
        return Err(conflict(
            "An early payment was recorded after this request.",
            "status",
            PAID_MEANWHILE,
        ));
    }
    if require_repaying(&loan).is_err() {
        return Err(conflict("Not repaying.", "status", "NOT_REPAYING"));
    }
    let employee = people::directory::employee_facts(tx, loan.employee_id)
        .await?
        .ok_or_else(AppError::internal)?;
    match kind {
        LoanChangeKind::Postpone => {
            apply_postpone(tx, months, &loan, &employee, &payload.installment_seqs, by).await?;
        }
        LoanChangeKind::Reschedule => {
            let from_month = payload.from_month.clone().unwrap_or_default();
            if parse_month(&from_month).is_none() {
                return Err(invalid("from_month", "INVALID_FORMAT"));
            }
            let plan = ReschedulePlanInput {
                from_month,
                installment_count: payload.installment_count,
                monthly_amount: payload.monthly_amount.map(Money::from_halalas),
            };
            apply_reschedule(tx, months, &loan, &employee, &plan, by).await?;
        }
        LoanChangeKind::Settle => {}
    }
    Ok(())
}
