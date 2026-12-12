//! Loans and salary advances (card T-0122): request (the loan, its installment schedule and its
//! approvals request in ONE transaction) → the decision job makes it ACTIVE (or REJECTED /
//! CANCELLED) → payroll deducts one installment per month → COMPLETED. HR can settle the rest early
//! (paid in cash); the end-of-service settlement deducts what is still outstanding.
//!
//! Outstanding = the SCHEDULED installments of an ACTIVE loan. An installment already held by a
//! calculated payroll run stays with that run (it is deducted when the run is locked), so early
//! settlement and end of service settle only the installments no run holds.

use std::collections::HashMap;

use access::Caller;
use approvals::requests::SubmitInput;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Datelike, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, Money, PageInfo, PageRequest, Timestamp};
use people::directory::EmployeeFacts;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::schedule::{month_start, plan};
use crate::{
    APPROVAL_TYPE_CODE, LOAN_MANAGE, LOAN_READ, LOAN_REQUEST, LOAN_REQUEST_ON_BEHALF, Loans,
    conflict, ensure_setup, field_error, invalid, query_failed, require_on_employee,
};

pub const LOAN_REQUESTED: Action = Action::new("loans.loan.request");
pub const LOAN_SETTLED: Action = Action::new("loans.loan.settle_early");
/// Largest principal: 10 million SAR.
pub const MAX_PRINCIPAL: i64 = 1_000_000_000;
/// Smallest principal: 1 SAR.
pub const MIN_PRINCIPAL: i64 = 100;
pub const MAX_INSTALLMENTS: i32 = 120;
const MAX_NOTE: usize = 500;

macro_rules! loan_columns {
    () => {
        "id, employee_id, kind, principal, installment_count, first_month, status, completed_via, \
         approval_request_id, note, decided_at, completed_at, created_at"
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LoanKind {
    /// A loan repaid over several months.
    Loan,
    /// A salary advance (usually one installment).
    Advance,
}

impl LoanKind {
    pub const fn db_value(self) -> &'static str {
        match self {
            LoanKind::Loan => "LOAN",
            LoanKind::Advance => "ADVANCE",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        match value {
            "LOAN" => Some(LoanKind::Loan),
            "ADVANCE" => Some(LoanKind::Advance),
            _ => None,
        }
    }

    /// The payslip line code of its installments.
    pub const fn line_code(self) -> &'static str {
        match self {
            LoanKind::Loan => "LOAN_INSTALLMENT",
            LoanKind::Advance => "ADVANCE_RECOVERY",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LoanStatus {
    /// Waiting for the approval decision.
    Pending,
    /// Approved: installments are deducted in payroll.
    Active,
    /// Fully repaid or settled.
    Completed,
    Rejected,
    Cancelled,
}

impl LoanStatus {
    pub const fn db_value(self) -> &'static str {
        match self {
            LoanStatus::Pending => "PENDING",
            LoanStatus::Active => "ACTIVE",
            LoanStatus::Completed => "COMPLETED",
            LoanStatus::Rejected => "REJECTED",
            LoanStatus::Cancelled => "CANCELLED",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        match value {
            "PENDING" => Some(LoanStatus::Pending),
            "ACTIVE" => Some(LoanStatus::Active),
            "COMPLETED" => Some(LoanStatus::Completed),
            "REJECTED" => Some(LoanStatus::Rejected),
            "CANCELLED" => Some(LoanStatus::Cancelled),
            _ => None,
        }
    }
}

/// How a completed loan was closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CompletedVia {
    /// The last installment was deducted by a locked payroll run.
    Payroll,
    /// HR settled the rest early.
    EarlySettlement,
    /// The end-of-service settlement deducted the rest.
    Eos,
}

impl CompletedVia {
    pub const fn db_value(self) -> &'static str {
        match self {
            CompletedVia::Payroll => "PAYROLL",
            CompletedVia::EarlySettlement => "EARLY_SETTLEMENT",
            CompletedVia::Eos => "EOS",
        }
    }

    fn from_db(value: &str) -> Option<Self> {
        match value {
            "PAYROLL" => Some(CompletedVia::Payroll),
            "EARLY_SETTLEMENT" => Some(CompletedVia::EarlySettlement),
            "EOS" => Some(CompletedVia::Eos),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum InstallmentStatus {
    /// Still to be repaid.
    Scheduled,
    /// Deducted by a locked payroll run.
    Deducted,
    /// Settled early or by the end-of-service settlement.
    Settled,
    /// The loan was rejected or cancelled.
    Cancelled,
}

impl InstallmentStatus {
    fn from_db(value: &str) -> Option<Self> {
        match value {
            "SCHEDULED" => Some(InstallmentStatus::Scheduled),
            "DEDUCTED" => Some(InstallmentStatus::Deducted),
            "SETTLED" => Some(InstallmentStatus::Settled),
            "CANCELLED" => Some(InstallmentStatus::Cancelled),
            _ => None,
        }
    }
}

/// One installment of the schedule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LoanInstallment {
    pub seq: i32,
    /// `YYYY-MM`: the payroll month it is deducted in.
    pub due_month: String,
    pub amount: Money,
    pub status: InstallmentStatus,
    /// The payroll run that holds (calculated) or deducted it.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub payroll_run_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub closed_at: Option<Timestamp>,
}

/// A loan or salary advance with its schedule and balance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Loan {
    pub id: Uuid,
    pub employee_id: Uuid,
    pub kind: LoanKind,
    pub principal: Money,
    pub installment_count: i32,
    /// `YYYY-MM` of the first installment.
    pub first_month: String,
    pub status: LoanStatus,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub completed_via: Option<CompletedVia>,
    /// `/v1/approvals/requests/{id}`.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub approval_request_id: Option<Uuid>,
    /// Deducted by payroll or settled.
    pub repaid: Money,
    /// Still to be repaid (ACTIVE loans only; 0 otherwise).
    pub outstanding: Money,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub note: Option<String>,
    pub installments: Vec<LoanInstallment>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub decided_at: Option<Timestamp>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub completed_at: Option<Timestamp>,
    pub created_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LoanPage {
    pub items: Vec<Loan>,
    pub page: PageInfo,
}

/// A new loan or advance request.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct LoanInput {
    /// The employee; omit for yourself.
    pub employee_id: Option<Uuid>,
    pub kind: LoanKind,
    /// Halalas, 100 … 1 000 000 000.
    pub principal: Money,
    /// 1–120 monthly installments.
    #[cfg_attr(feature = "openapi", schema(minimum = 1, maximum = 120))]
    pub installment_count: i32,
    /// `YYYY-MM` of the first installment: this month or later.
    #[cfg_attr(feature = "openapi", schema(pattern = r"^\d{4}-\d{2}$"))]
    pub first_month: String,
    /// Up to 500 characters.
    pub note: Option<String>,
}

/// The list filter.
#[derive(Debug, Clone, Copy, Default)]
pub struct LoanFilter {
    pub employee_id: Option<Uuid>,
    pub status: Option<LoanStatus>,
}

/// The outcome of an early settlement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EarlySettlement {
    /// The amount settled now (to be paid by the employee outside payroll).
    pub settled_amount: Money,
    /// Installments a calculated payroll run already holds: they are deducted by that run.
    pub left_in_payroll: Money,
    pub loan: Loan,
}

/// `YYYY-MM` → the first day of that month.
pub fn parse_month(value: &str) -> Option<NaiveDate> {
    let (year, month) = value.split_once('-')?;
    if year.len() != 4 || month.len() != 2 {
        return None;
    }
    NaiveDate::from_ymd_opt(year.parse().ok()?, month.parse().ok()?, 1)
}

fn format_month(date: NaiveDate) -> String {
    format!("{:04}-{:02}", date.year(), date.month())
}

// --- request ------------------------------------------------------------------------------------

/// Self: `loans.loan.request`; for another employee: `loans.loan.request_on_behalf` with a scope
/// covering him. The approvals permissions apply as well. Audited (no note text in the audit row).
pub async fn request(
    module: &Loans,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &LoanInput,
) -> Result<Loan, AppError> {
    let first_month = check_input(input, module.today())?;
    let note = input
        .note
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty());
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let employee = resolve_employee(&mut tx, caller, input.employee_id).await?;
    if !employee.active {
        return Err(invalid("employee_id", "INACTIVE"));
    }
    if employee.end_date.is_some_and(|end| first_month > end) {
        return Err(invalid("first_month", "AFTER_EMPLOYMENT_END"));
    }
    ensure_setup(&mut tx).await?;
    let principal = input.principal.halalas();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO loans (tenant_id, employee_id, kind, principal, installment_count, first_month, \
         requested_by_membership_id, note) VALUES ($1, $2, $3, $4, $5, $6, $7, $8) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee.id)
    .bind(input.kind.db_value())
    .bind(principal)
    .bind(input.installment_count)
    .bind(first_month)
    .bind(caller.principal.membership_id)
    .bind(note)
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("insert loan"))?;
    for planned in plan(principal, input.installment_count, first_month) {
        sqlx::query(
            "INSERT INTO loan_installments (tenant_id, loan_id, seq, due_month, amount) VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .bind(planned.seq)
        .bind(planned.due_month)
        .bind(planned.amount)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("insert installment"))?;
    }
    let approval = approvals::requests::submit_in(
        &module.approvals,
        &mut tx,
        caller,
        meta,
        &SubmitInput {
            request_type_code: APPROVAL_TYPE_CODE.to_owned(),
            subject_ref: Some(employee.id),
            entity_ref: Some(id),
            facts: Some(json!({
                "kind": input.kind.db_value(), "principal": principal,
                "installment_count": input.installment_count,
            })),
        },
    )
    .await?;
    sqlx::query("UPDATE loans SET approval_request_id = $3 WHERE tenant_id = $1 AND id = $2")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .bind(approval.id)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("link approval request"))?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: LOAN_REQUESTED,
            entity_type: "loan",
            entity_id: Some(id),
            before: None,
            after: Some(json!({
                "employee_id": employee.id, "kind": input.kind, "principal": principal,
                "installment_count": input.installment_count, "first_month": input.first_month,
                "approval_request_id": approval.id,
            })),
        },
    )
    .await?;
    let created = load(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    tx.commit().await?;
    Ok(created)
}

/// The first month of a valid input (field errors otherwise).
fn check_input(input: &LoanInput, today: NaiveDate) -> Result<NaiveDate, AppError> {
    let mut problems = Vec::new();
    let principal = input.principal.halalas();
    if !(MIN_PRINCIPAL..=MAX_PRINCIPAL).contains(&principal) {
        problems.push(field_error("principal", "OUT_OF_RANGE"));
    }
    if !(1..=MAX_INSTALLMENTS).contains(&input.installment_count) {
        problems.push(field_error("installment_count", "OUT_OF_RANGE"));
    } else if principal < i64::from(input.installment_count) {
        problems.push(field_error("installment_count", "TOO_MANY_FOR_PRINCIPAL"));
    }
    let first = parse_month(&input.first_month);
    match first {
        None => problems.push(field_error("first_month", "INVALID_FORMAT")),
        Some(first) if first < month_start(today) => {
            problems.push(field_error("first_month", "IN_THE_PAST"));
        }
        Some(_) => {}
    }
    if input
        .note
        .as_deref()
        .is_some_and(|n| n.trim().chars().count() > MAX_NOTE)
    {
        problems.push(field_error("note", "TOO_LONG"));
    }
    match first {
        Some(first) if problems.is_empty() => Ok(first),
        _ => Err(AppError::validation(problems)),
    }
}

/// The employee the request is for, with the permission checked.
async fn resolve_employee(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    employee_id: Option<Uuid>,
) -> Result<EmployeeFacts, AppError> {
    let own = people::directory::employee_of_membership(tx, caller.principal.membership_id).await?;
    match employee_id {
        Some(id) if Some(id) != own => {
            require_on_employee(tx, caller, LOAN_REQUEST_ON_BEHALF, id).await
        }
        _ => {
            caller.grants(tx, LOAN_REQUEST).await?;
            let own = own.ok_or_else(|| invalid("employee_id", "NOT_LINKED"))?;
            people::directory::employee_facts(tx, own)
                .await?
                .ok_or_else(AppError::internal)
        }
    }
}

// --- read ---------------------------------------------------------------------------------------

/// Needs `loans.loan.read` on the loan's employee. 404 unknown (or out of scope after the
/// any-scope check).
pub async fn get(module: &Loans, caller: &Caller<'_>, id: Uuid) -> Result<Loan, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, LOAN_READ).await?;
    let loan = load(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    require_on_employee(&mut tx, caller, LOAN_READ, loan.employee_id).await?;
    tx.commit().await?;
    Ok(loan)
}

/// With `employee_id`: needs `loans.loan.read` on that employee; without it: company-wide read
/// (scope ALL). Newest first.
pub async fn list(
    module: &Loans,
    caller: &Caller<'_>,
    filter: LoanFilter,
    page: &PageRequest,
) -> Result<LoanPage, AppError> {
    let after = page.cursor.as_deref().map(decode_cursor).transpose()?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    match filter.employee_id {
        Some(employee) => {
            require_on_employee(&mut tx, caller, LOAN_READ, employee).await?;
        }
        None => caller.require(&mut tx, LOAN_READ).await?,
    }
    let (after_at, after_id) = after.unzip();
    let rows = sqlx::query(concat!(
        "SELECT ",
        loan_columns!(),
        " FROM loans WHERE tenant_id = $1 \
           AND ($2::uuid IS NULL OR employee_id = $2) AND ($3::text IS NULL OR status = $3) \
           AND ($4::timestamptz IS NULL OR (created_at, id) < ($4, $5)) \
         ORDER BY created_at DESC, id DESC LIMIT $6"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(filter.employee_id)
    .bind(filter.status.map(LoanStatus::db_value))
    .bind(after_at)
    .bind(after_id)
    .bind(i64::from(page.limit) + 1)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list loans"))?;
    let mut items = Vec::with_capacity(rows.len());
    let ids: Vec<Uuid> = rows
        .iter()
        .map(|row| row.try_get("id"))
        .collect::<Result<_, _>>()
        .map_err(query_failed("decode loan"))?;
    let mut schedules = installments_of(&mut tx, &ids).await?;
    for row in &rows {
        let id: Uuid = row.try_get("id").map_err(query_failed("decode loan"))?;
        items.push(
            to_loan(row, schedules.remove(&id).unwrap_or_default())
                .map_err(query_failed("decode loan"))?,
        );
    }
    tx.commit().await?;
    let limit = usize::try_from(page.limit).unwrap_or(usize::MAX);
    let page = if items.len() > limit {
        items.truncate(limit);
        match items.last() {
            Some(last) => PageInfo::more(format!(
                "{}_{}",
                last.created_at.as_datetime().timestamp_micros(),
                last.id.simple()
            ))
            .map_err(|_| AppError::internal())?,
            None => PageInfo::last(),
        }
    } else {
        PageInfo::last()
    };
    Ok(LoanPage { items, page })
}

fn decode_cursor(cursor: &str) -> Result<(DateTime<Utc>, Uuid), AppError> {
    let bad = || invalid("cursor", "INVALID_VALUE");
    let (micros, id) = cursor.split_once('_').ok_or_else(bad)?;
    let at = DateTime::from_timestamp_micros(micros.parse().map_err(|_| bad())?).ok_or_else(bad)?;
    Ok((at, Uuid::try_parse(id).map_err(|_| bad())?))
}

pub(crate) async fn load(tx: &mut TenantTx, id: Uuid) -> Result<Option<Loan>, AppError> {
    let row = sqlx::query(concat!(
        "SELECT ",
        loan_columns!(),
        " FROM loans WHERE tenant_id = $1 AND id = $2"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find loan"))?;
    let Some(row) = row else {
        return Ok(None);
    };
    let mut schedules = installments_of(tx, &[id]).await?;
    to_loan(&row, schedules.remove(&id).unwrap_or_default())
        .map(Some)
        .map_err(query_failed("decode loan"))
}

async fn installments_of(
    tx: &mut TenantTx,
    loans: &[Uuid],
) -> Result<HashMap<Uuid, Vec<LoanInstallment>>, AppError> {
    let rows = sqlx::query(
        "SELECT loan_id, seq, due_month, amount, status, payroll_run_id, closed_at FROM loan_installments \
         WHERE tenant_id = $1 AND loan_id = ANY($2) ORDER BY loan_id, seq",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(loans)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list installments"))?;
    let mut out: HashMap<Uuid, Vec<LoanInstallment>> = HashMap::new();
    for row in &rows {
        let decode = || -> Result<(Uuid, LoanInstallment), sqlx::Error> {
            let status: String = row.try_get("status")?;
            let due: NaiveDate = row.try_get("due_month")?;
            let closed: Option<DateTime<Utc>> = row.try_get("closed_at")?;
            Ok((
                row.try_get("loan_id")?,
                LoanInstallment {
                    seq: row.try_get("seq")?,
                    due_month: format_month(due),
                    amount: Money::from_halalas(row.try_get("amount")?),
                    status: InstallmentStatus::from_db(&status)
                        .ok_or_else(|| sqlx::Error::Decode("unknown installment status".into()))?,
                    payroll_run_id: row.try_get("payroll_run_id")?,
                    closed_at: closed.map(Timestamp::from_datetime),
                },
            ))
        };
        let (loan, installment) = decode().map_err(query_failed("decode installment"))?;
        out.entry(loan).or_default().push(installment);
    }
    Ok(out)
}

fn to_loan(
    row: &sqlx::postgres::PgRow,
    installments: Vec<LoanInstallment>,
) -> Result<Loan, sqlx::Error> {
    let kind: String = row.try_get("kind")?;
    let status: String = row.try_get("status")?;
    let status =
        LoanStatus::from_db(&status).ok_or_else(|| sqlx::Error::Decode("unknown status".into()))?;
    let via: Option<String> = row.try_get("completed_via")?;
    let first: NaiveDate = row.try_get("first_month")?;
    let at = |column: &str| -> Result<Option<Timestamp>, sqlx::Error> {
        let value: Option<DateTime<Utc>> = row.try_get(column)?;
        Ok(value.map(Timestamp::from_datetime))
    };
    let created: DateTime<Utc> = row.try_get("created_at")?;
    let sum = |wanted: &[InstallmentStatus]| -> i64 {
        installments
            .iter()
            .filter(|i| wanted.contains(&i.status))
            .map(|i| i.amount.halalas())
            .sum()
    };
    let repaid = sum(&[InstallmentStatus::Deducted, InstallmentStatus::Settled]);
    let outstanding = if status == LoanStatus::Active {
        sum(&[InstallmentStatus::Scheduled])
    } else {
        0
    };
    Ok(Loan {
        id: row.try_get("id")?,
        employee_id: row.try_get("employee_id")?,
        kind: LoanKind::from_db(&kind).ok_or_else(|| sqlx::Error::Decode("unknown kind".into()))?,
        principal: Money::from_halalas(row.try_get("principal")?),
        installment_count: row.try_get("installment_count")?,
        first_month: format_month(first),
        status,
        completed_via: via.as_deref().and_then(CompletedVia::from_db),
        approval_request_id: row.try_get("approval_request_id")?,
        repaid: Money::from_halalas(repaid),
        outstanding: Money::from_halalas(outstanding),
        note: row.try_get("note")?,
        installments,
        decided_at: at("decided_at")?,
        completed_at: at("completed_at")?,
        created_at: Timestamp::from_datetime(created),
    })
}

// --- early settlement ---------------------------------------------------------------------------

/// Needs `loans.loan.manage` on the loan's employee. 404 unknown; 409 NOT_ACTIVE; 409
/// NOTHING_TO_SETTLE when every open installment is already held by a payroll run. Settles every
/// SCHEDULED installment no payroll run holds; the loan is COMPLETED (EARLY_SETTLEMENT) when none
/// is left. Audited.
pub async fn settle_early(
    module: &Loans,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
) -> Result<EarlySettlement, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, LOAN_MANAGE).await?;
    let loan = lock(&mut tx, id).await?;
    require_on_employee(&mut tx, caller, LOAN_MANAGE, loan.employee_id).await?;
    if loan.status != LoanStatus::Active {
        return Err(conflict(
            "Only an active loan can be settled.",
            "status",
            "NOT_ACTIVE",
        ));
    }
    let settled = settle_free_installments(&mut tx, &[id], None).await?;
    if settled == 0 {
        return Err(conflict(
            "Every open installment is already in a payroll run.",
            "status",
            "NOTHING_TO_SETTLE",
        ));
    }
    complete_if_done(&mut tx, &[id], CompletedVia::EarlySettlement).await?;
    let after = load(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: LOAN_SETTLED,
            entity_type: "loan",
            entity_id: Some(id),
            before: Some(json!({ "status": loan.status, "outstanding": loan.outstanding })),
            after: Some(json!({
                "status": after.status, "settled_amount": settled, "outstanding": after.outstanding,
            })),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(EarlySettlement {
        settled_amount: Money::from_halalas(settled),
        left_in_payroll: after.outstanding,
        loan: after,
    })
}

/// The loan, row-locked for the rest of the transaction (404 unknown).
pub(crate) async fn lock(tx: &mut TenantTx, id: Uuid) -> Result<Loan, AppError> {
    sqlx::query("SELECT id FROM loans WHERE tenant_id = $1 AND id = $2 FOR UPDATE")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("lock loan"))?;
    load(tx, id).await?.ok_or_else(AppError::not_found)
}

/// Settles the SCHEDULED installments of ACTIVE `loans` that no payroll run holds; returns the
/// settled amount. `eos` = the end-of-service settlement that settles them.
pub(crate) async fn settle_free_installments(
    tx: &mut TenantTx,
    loans: &[Uuid],
    eos: Option<Uuid>,
) -> Result<i64, AppError> {
    let settled: Option<i64> = sqlx::query_scalar(
        "WITH s AS (UPDATE loan_installments i SET status = 'SETTLED', closed_at = now(), eos_settlement_id = $3 \
         FROM loans l WHERE i.tenant_id = $1 AND i.loan_id = ANY($2) AND i.status = 'SCHEDULED' \
           AND i.payroll_run_id IS NULL AND l.tenant_id = i.tenant_id AND l.id = i.loan_id AND l.status = 'ACTIVE' \
         RETURNING i.amount) SELECT SUM(amount)::bigint FROM s",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(loans)
    .bind(eos)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("settle installments"))?;
    Ok(settled.unwrap_or(0))
}

/// Marks the ACTIVE loans among `loans` without any SCHEDULED installment COMPLETED.
pub(crate) async fn complete_if_done(
    tx: &mut TenantTx,
    loans: &[Uuid],
    via: CompletedVia,
) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE loans l SET status = 'COMPLETED', completed_via = $3, completed_at = now() \
         WHERE l.tenant_id = $1 AND l.id = ANY($2) AND l.status = 'ACTIVE' AND NOT EXISTS ( \
             SELECT 1 FROM loan_installments i WHERE i.tenant_id = l.tenant_id AND i.loan_id = l.id \
               AND i.status = 'SCHEDULED')",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(loans)
    .bind(via.db_value())
    .execute(&mut **tx)
    .await
    .map_err(query_failed("complete loans"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input() -> LoanInput {
        LoanInput {
            employee_id: None,
            kind: LoanKind::Loan,
            principal: Money::from_halalas(1_000_000),
            installment_count: 10,
            first_month: "2026-12".to_owned(),
            note: None,
        }
    }

    fn today() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 12).unwrap()
    }

    #[test]
    fn months_parse() {
        assert_eq!(parse_month("2026-12"), NaiveDate::from_ymd_opt(2026, 12, 1));
        assert_eq!(parse_month("2026-13"), None);
        assert_eq!(parse_month("26-12"), None);
        assert_eq!(parse_month("2026-1"), None);
    }

    #[test]
    fn input_checks() {
        assert_eq!(
            check_input(&input(), today()).unwrap(),
            NaiveDate::from_ymd_opt(2026, 12, 1).unwrap()
        );
        let mut bad = input();
        bad.principal = Money::from_halalas(5);
        bad.installment_count = 0;
        bad.first_month = "2026-11".to_owned();
        let fields: Vec<_> = check_input(&bad, today())
            .unwrap_err()
            .details
            .into_iter()
            .map(|d| (d.field, d.code))
            .collect();
        assert_eq!(
            fields,
            vec![
                ("principal".to_owned(), "OUT_OF_RANGE".to_owned()),
                ("installment_count".to_owned(), "OUT_OF_RANGE".to_owned()),
                ("first_month".to_owned(), "IN_THE_PAST".to_owned()),
            ]
        );
        let mut many = input();
        many.principal = Money::from_halalas(100);
        many.installment_count = 120;
        assert!(check_input(&many, today()).is_err());
    }

    #[test]
    fn line_codes() {
        assert_eq!(LoanKind::Loan.line_code(), "LOAN_INSTALLMENT");
        assert_eq!(LoanKind::Advance.line_code(), "ADVANCE_RECOVERY");
    }
}
