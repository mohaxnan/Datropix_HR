//! End-of-service settlements (card T-0122): DRAFT (calculated, recalculated as often as needed) →
//! PENDING_APPROVAL (sent to the approvals engine, request type `eos_settlement`, recalculated in
//! the same transaction) → CONFIRMED (a human decision, applied by [`crate::decision`], which also
//! settles the outstanding loans) — or back to DRAFT on rejection / cancellation; a DRAFT can be
//! CANCELLED. The database enforces the state machine and freezes the amounts once submitted
//! (migration 0021 trigger); one open settlement per employee (unique index).

use access::Caller;
use approvals::requests::SubmitInput;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Datelike, Months, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, Money, PageInfo, PageRequest, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::rules::{
    ContractWage, EosInput, EosLine, EosRules, TerminationType, calculate as calculate_award,
};
use crate::{
    APPROVAL_TYPE_CODE, Eos, RULE_MANAGE, SETTLEMENT_MANAGE, SETTLEMENT_READ, conflict,
    ensure_setup, field_error, invalid, query_failed,
};

pub const SETTLEMENT_CREATED: Action = Action::new("eos.settlement.create");
pub const SETTLEMENT_RECALCULATED: Action = Action::new("eos.settlement.recalculate");
pub const SETTLEMENT_SUBMITTED: Action = Action::new("eos.settlement.submit");
pub const SETTLEMENT_CANCELLED: Action = Action::new("eos.settlement.cancel");
pub const RULES_VERSION_CREATED: Action = Action::new("eos.rule.version_create");
const MAX_NOTE: usize = 500;

macro_rules! settlement_columns {
    () => {
        "id, employee_id, termination_type, last_working_day, status, service_days, wage_base, award_amount, \
         leave_encashment, loan_deduction, net_amount, calculation, warnings, approval_request_id, note, \
         calculated_at, submitted_at, confirmed_at, created_at"
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SettlementStatus {
    /// Calculated; can be recalculated, sent for confirmation or cancelled.
    Draft,
    /// Sent to the approvals engine (frozen).
    PendingApproval,
    /// Confirmed by a person; outstanding loans settled.
    Confirmed,
    Cancelled,
}

impl SettlementStatus {
    pub const fn db_value(self) -> &'static str {
        match self {
            SettlementStatus::Draft => "DRAFT",
            SettlementStatus::PendingApproval => "PENDING_APPROVAL",
            SettlementStatus::Confirmed => "CONFIRMED",
            SettlementStatus::Cancelled => "CANCELLED",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        match value {
            "DRAFT" => Some(SettlementStatus::Draft),
            "PENDING_APPROVAL" => Some(SettlementStatus::PendingApproval),
            "CONFIRMED" => Some(SettlementStatus::Confirmed),
            "CANCELLED" => Some(SettlementStatus::Cancelled),
            _ => None,
        }
    }
}

/// Completed service, calendar years / months / days (hire date … last working day).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ServicePeriod {
    pub years: i32,
    pub months: i32,
    pub days: i32,
}

/// What the settlement row keeps of its calculation (jsonb `calculation`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Calculation {
    lines: Vec<EosLine>,
    full_award: i64,
    fraction: (i64, i64),
    leave_wage: i64,
    leave_days_x100: i64,
    loans_in_payroll: i64,
    rules_effective_from: NaiveDate,
    service: ServicePeriod,
}

/// A settlement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Settlement {
    pub id: Uuid,
    pub employee_id: Uuid,
    pub termination_type: TerminationType,
    pub last_working_day: CivilDate,
    pub status: SettlementStatus,
    /// Hire date … last working day, inclusive.
    pub service_days: i32,
    pub service: ServicePeriod,
    /// Monthly wage the award is based on (the rules' `wage_components` of the last contract).
    pub wage_base: Money,
    /// The Art. 84 award before any reduction.
    pub full_award: Money,
    /// The fraction applied ("1/1", "1/3", "0/1", …).
    pub award_fraction: String,
    pub award_amount: Money,
    /// Unused annual leave on the last working day, hundredths of a day.
    pub leave_days_x100: i64,
    pub leave_encashment: Money,
    /// Outstanding loans deducted by this settlement.
    pub loan_deduction: Money,
    /// Installments a calculated payroll run already holds (deducted by that run, not here).
    pub loans_in_payroll: Money,
    /// award + leave encashment − loan deduction (may be negative: the employee owes the rest).
    pub net_amount: Money,
    pub lines: Vec<EosLine>,
    /// The rules version used.
    pub rules_effective_from: CivilDate,
    /// NO_CONTRACT, NET_NEGATIVE, LOANS_IN_PAYROLL, RULES_NEED_VERIFICATION, NO_ANNUAL_LEAVE_TYPE.
    pub warnings: Vec<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub approval_request_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub note: Option<String>,
    pub calculated_at: Timestamp,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub submitted_at: Option<Timestamp>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub confirmed_at: Option<Timestamp>,
    pub created_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SettlementPage {
    pub items: Vec<Settlement>,
    pub page: PageInfo,
}

/// A new settlement draft.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct SettlementInput {
    pub employee_id: Uuid,
    pub termination_type: TerminationType,
    /// On or after the hire date.
    pub last_working_day: CivilDate,
    /// Up to 500 characters.
    pub note: Option<String>,
}

/// Recalculate a draft, optionally with new terms.
#[derive(Debug, Clone, Default, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct RecalculateInput {
    pub termination_type: Option<TerminationType>,
    pub last_working_day: Option<CivilDate>,
}

/// The list filter.
#[derive(Debug, Clone, Copy, Default)]
pub struct SettlementFilter {
    pub employee_id: Option<Uuid>,
    pub status: Option<SettlementStatus>,
}

/// The employee block of the settlement document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct DocumentEmployee {
    pub employee_code: String,
    pub full_name_ar: String,
    pub full_name_en: String,
    pub hire_date: CivilDate,
}

/// The legal entity block of the settlement document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct DocumentEntity {
    pub name_ar: String,
    pub name_en: String,
}

/// Everything the web needs to render (and print to PDF) the settlement: the settlement, who it is
/// for and the employer. Rendering stays in the client.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SettlementDocument {
    pub settlement: Settlement,
    pub employee: DocumentEmployee,
    pub legal_entity: DocumentEntity,
    /// True until the settlement is CONFIRMED: print it as a draft.
    pub is_draft: bool,
    pub generated_on: CivilDate,
}

/// One rules version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EosRulesVersion {
    pub id: Uuid,
    pub effective_from: CivilDate,
    pub rules: EosRules,
    /// Seeded values: verify with counsel before production use.
    pub needs_verification: bool,
    pub created_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EosRulesList {
    /// Oldest first.
    pub items: Vec<EosRulesVersion>,
}

/// A new rules version.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct EosRulesInput {
    pub effective_from: CivilDate,
    pub rules: EosRules,
}

// --- calculation --------------------------------------------------------------------------------

/// A calculated settlement before it is stored.
struct Computed {
    service_days: i64,
    wage_base: i64,
    award: i64,
    leave_encashment: i64,
    loan_deduction: i64,
    net: i64,
    calculation: Calculation,
    warnings: Vec<&'static str>,
}

/// Calendar years / months / days from `from` to `to` (inclusive).
pub fn service_period(from: NaiveDate, to: NaiveDate) -> ServicePeriod {
    let Some(end) = to.succ_opt() else {
        return ServicePeriod {
            years: 0,
            months: 0,
            days: 0,
        };
    };
    if end <= from {
        return ServicePeriod {
            years: 0,
            months: 0,
            days: 0,
        };
    }
    let mut months = (end.year() - from.year()) * 12 + end.month() as i32 - from.month() as i32;
    let anchor = |m: i32| from.checked_add_months(Months::new(u32::try_from(m).unwrap_or(0)));
    while months > 0 && anchor(months).is_none_or(|a| a > end) {
        months -= 1;
    }
    let days = anchor(months).map_or(0, |a| (end - a).num_days());
    ServicePeriod {
        years: months / 12,
        months: months % 12,
        days: i32::try_from(days).unwrap_or(0),
    }
}

/// The rules version in force on `on` (the latest version starting on or before it; the oldest
/// version when every version starts later).
async fn rules_on(
    tx: &mut TenantTx,
    on: NaiveDate,
) -> Result<(NaiveDate, EosRules, bool), AppError> {
    let row: Option<(NaiveDate, serde_json::Value, bool)> = sqlx::query_as(
        "SELECT effective_from, rules, needs_verification FROM eos_rules WHERE tenant_id = $1 \
         ORDER BY (effective_from <= $2) DESC, \
                  CASE WHEN effective_from <= $2 THEN effective_from END DESC NULLS LAST, effective_from LIMIT 1",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(on)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read eos rules"))?;
    let (from, value, verify) = row.ok_or_else(AppError::internal)?;
    let rules: EosRules = serde_json::from_value(value).map_err(|_| AppError::internal())?;
    Ok((from, rules, verify))
}

/// The settlement of `employee_id` ending on `last_day` (no permission check, no write).
async fn compute(
    tx: &mut TenantTx,
    employee_id: Uuid,
    termination: TerminationType,
    last_day: NaiveDate,
) -> Result<Computed, AppError> {
    let facts = people::directory::employee_facts(tx, employee_id)
        .await?
        .ok_or_else(|| invalid("employee_id", "NOT_FOUND"))?;
    if last_day < facts.hire_date {
        return Err(invalid("last_working_day", "BEFORE_HIRE_DATE"));
    }
    ensure_setup(tx).await?;
    let (rules_from, rules, needs_verification) = rules_on(tx, last_day).await?;
    let mut warnings = Vec::new();
    let paid = people::payroll::employees_for_period(
        tx,
        facts.legal_entity_id,
        last_day,
        last_day,
        Some(employee_id),
    )
    .await?;
    let wage = match paid.first().and_then(|e| e.contract) {
        Some(contract) => ContractWage {
            basic: contract.basic_salary,
            housing: contract.housing_allowance,
            other: contract.other_allowances,
        },
        None => {
            warnings.push("NO_CONTRACT");
            ContractWage::default()
        }
    };
    let leave = leave::payroll::annual_available_x100(tx, employee_id, last_day).await?;
    if leave.is_none() {
        warnings.push("NO_ANNUAL_LEAVE_TYPE");
    }
    let owed = loans::settlement::outstanding_of(tx, employee_id).await?;
    if owed.in_payroll > 0 {
        warnings.push("LOANS_IN_PAYROLL");
    }
    let service_days = (last_day - facts.hire_date).num_days() + 1;
    let result = calculate_award(
        &rules,
        &EosInput {
            service_days,
            termination,
            wage,
            leave_available_x100: leave.unwrap_or(0),
            loan_outstanding: owed.free,
        },
    );
    if result.net < 0 {
        warnings.push("NET_NEGATIVE");
    }
    if needs_verification {
        warnings.push("RULES_NEED_VERIFICATION");
    }
    Ok(Computed {
        service_days,
        wage_base: result.wage_base,
        award: result.award,
        leave_encashment: result.leave_encashment,
        loan_deduction: result.loan_deduction,
        net: result.net,
        calculation: Calculation {
            lines: result.lines,
            full_award: result.full_award,
            fraction: result.fraction,
            leave_wage: result.leave_wage,
            leave_days_x100: leave.unwrap_or(0).max(0),
            loans_in_payroll: owed.in_payroll,
            rules_effective_from: rules_from,
            service: service_period(facts.hire_date, last_day),
        },
        warnings,
    })
}

// --- create / recalculate -----------------------------------------------------------------------

/// Needs `eos.settlement.manage`. 400 unknown employee / last day before hire; 409 OPEN_SETTLEMENT
/// when the employee already has an open settlement. Audited (amounts only).
pub async fn create(
    module: &Eos,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &SettlementInput,
) -> Result<Settlement, AppError> {
    let note = check_note(input.note.as_deref())?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, SETTLEMENT_MANAGE).await?;
    let created = create_in(
        &mut tx,
        input.employee_id,
        input.termination_type,
        input.last_working_day.as_naive(),
        note,
        Some(caller.principal.membership_id),
    )
    .await?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: SETTLEMENT_CREATED,
            entity_type: "eos_settlement",
            entity_id: Some(created.id),
            before: None,
            after: Some(amounts(&created)),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(created)
}

fn check_note(note: Option<&str>) -> Result<Option<&str>, AppError> {
    let note = note.map(str::trim).filter(|n| !n.is_empty());
    if note.is_some_and(|n| n.chars().count() > MAX_NOTE) {
        return Err(invalid("note", "TOO_LONG"));
    }
    Ok(note)
}

fn amounts(s: &Settlement) -> serde_json::Value {
    json!({
        "employee_id": s.employee_id, "termination_type": s.termination_type,
        "last_working_day": s.last_working_day, "status": s.status, "service_days": s.service_days,
        "award_amount": s.award_amount, "leave_encashment": s.leave_encashment,
        "loan_deduction": s.loan_deduction, "net_amount": s.net_amount,
    })
}

/// Calculates and stores a DRAFT in the caller's transaction, WITHOUT permission check or audit
/// (the API service and the demo seed call it).
pub async fn create_in(
    tx: &mut TenantTx,
    employee_id: Uuid,
    termination: TerminationType,
    last_day: NaiveDate,
    note: Option<&str>,
    created_by: Option<Uuid>,
) -> Result<Settlement, AppError> {
    let computed = compute(tx, employee_id, termination, last_day).await?;
    let open: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM eos_settlements WHERE tenant_id = $1 AND employee_id = $2 \
         AND status <> 'CANCELLED')",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("check open settlement"))?;
    if open {
        return Err(open_settlement());
    }
    let id: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO eos_settlements (tenant_id, employee_id, termination_type, last_working_day, service_days, \
         wage_base, award_amount, leave_encashment, loan_deduction, net_amount, calculation, warnings, \
         created_by_membership_id, note) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14) \
         ON CONFLICT (tenant_id, employee_id) WHERE status <> 'CANCELLED' DO NOTHING RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(termination.db_value())
    .bind(last_day)
    .bind(i32::try_from(computed.service_days).map_err(|_| AppError::internal())?)
    .bind(computed.wage_base)
    .bind(computed.award)
    .bind(computed.leave_encashment)
    .bind(computed.loan_deduction)
    .bind(computed.net)
    .bind(serde_json::to_value(&computed.calculation).map_err(|_| AppError::internal())?)
    .bind(warning_texts(&computed.warnings))
    .bind(created_by)
    .bind(note)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("insert settlement"))?;
    let id = id.ok_or_else(open_settlement)?;
    load(tx, id).await?.ok_or_else(AppError::internal)
}

fn open_settlement() -> AppError {
    conflict(
        "The employee already has an open end-of-service settlement.",
        "employee_id",
        "OPEN_SETTLEMENT",
    )
}

fn warning_texts(warnings: &[&str]) -> Vec<String> {
    warnings.iter().map(|w| (*w).to_owned()).collect()
}

/// Needs `eos.settlement.manage`. 404 unknown; 409 NOT_DRAFT. Recalculates with today's data (and
/// the new terms, when given). Audited.
pub async fn recalculate(
    module: &Eos,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &RecalculateInput,
) -> Result<Settlement, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, SETTLEMENT_MANAGE).await?;
    let before = lock_draft(&mut tx, id).await?;
    let after = recalculate_in(
        &mut tx,
        &before,
        input.termination_type.unwrap_or(before.termination_type),
        input
            .last_working_day
            .unwrap_or(before.last_working_day)
            .as_naive(),
    )
    .await?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: SETTLEMENT_RECALCULATED,
            entity_type: "eos_settlement",
            entity_id: Some(id),
            before: Some(amounts(&before)),
            after: Some(amounts(&after)),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(after)
}

async fn recalculate_in(
    tx: &mut TenantTx,
    current: &Settlement,
    termination: TerminationType,
    last_day: NaiveDate,
) -> Result<Settlement, AppError> {
    let computed = compute(tx, current.employee_id, termination, last_day).await?;
    sqlx::query(
        "UPDATE eos_settlements SET termination_type = $3, last_working_day = $4, service_days = $5, wage_base = $6, \
         award_amount = $7, leave_encashment = $8, loan_deduction = $9, net_amount = $10, calculation = $11, \
         warnings = $12, calculated_at = now() WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(current.id)
    .bind(termination.db_value())
    .bind(last_day)
    .bind(i32::try_from(computed.service_days).map_err(|_| AppError::internal())?)
    .bind(computed.wage_base)
    .bind(computed.award)
    .bind(computed.leave_encashment)
    .bind(computed.loan_deduction)
    .bind(computed.net)
    .bind(serde_json::to_value(&computed.calculation).map_err(|_| AppError::internal())?)
    .bind(warning_texts(&computed.warnings))
    .execute(&mut **tx)
    .await
    .map_err(query_failed("update settlement"))?;
    load(tx, current.id).await?.ok_or_else(AppError::internal)
}

/// The settlement row-locked (404), 409 NOT_DRAFT unless DRAFT.
async fn lock_draft(tx: &mut TenantTx, id: Uuid) -> Result<Settlement, AppError> {
    sqlx::query("SELECT id FROM eos_settlements WHERE tenant_id = $1 AND id = $2 FOR UPDATE")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("lock settlement"))?;
    let current = load(tx, id).await?.ok_or_else(AppError::not_found)?;
    if current.status != SettlementStatus::Draft {
        return Err(conflict(
            "Only a draft settlement can change.",
            "status",
            "NOT_DRAFT",
        ));
    }
    Ok(current)
}

// --- submit / cancel ----------------------------------------------------------------------------

/// Needs `eos.settlement.manage` (and the approvals submit-on-behalf permission). 409 NOT_DRAFT.
/// Recalculates, then moves the settlement to PENDING_APPROVAL and submits the approvals request
/// (`eos_settlement`, subject = the employee, entity = the settlement) in ONE transaction. Audited.
pub async fn submit(
    module: &Eos,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
) -> Result<Settlement, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, SETTLEMENT_MANAGE).await?;
    let before = lock_draft(&mut tx, id).await?;
    let fresh = recalculate_in(
        &mut tx,
        &before,
        before.termination_type,
        before.last_working_day.as_naive(),
    )
    .await?;
    let approval = approvals::requests::submit_in(
        &module.approvals,
        &mut tx,
        caller,
        meta,
        &SubmitInput {
            request_type_code: APPROVAL_TYPE_CODE.to_owned(),
            subject_ref: Some(fresh.employee_id),
            entity_ref: Some(id),
            facts: Some(json!({
                "termination_type": fresh.termination_type.db_value(),
                "service_days": fresh.service_days,
                "net_amount": fresh.net_amount.halalas(),
            })),
        },
    )
    .await?;
    sqlx::query(
        "UPDATE eos_settlements SET status = 'PENDING_APPROVAL', approval_request_id = $3, submitted_at = now() \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(approval.id)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("submit settlement"))?;
    let after = load(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: SETTLEMENT_SUBMITTED,
            entity_type: "eos_settlement",
            entity_id: Some(id),
            before: Some(json!({ "status": before.status })),
            after: Some(json!({
                "status": after.status, "approval_request_id": approval.id, "net_amount": after.net_amount,
            })),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(after)
}

/// Needs `eos.settlement.manage`. 409 NOT_DRAFT. Audited.
pub async fn cancel(
    module: &Eos,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
) -> Result<Settlement, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, SETTLEMENT_MANAGE).await?;
    let before = lock_draft(&mut tx, id).await?;
    sqlx::query("UPDATE eos_settlements SET status = 'CANCELLED' WHERE tenant_id = $1 AND id = $2")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("cancel settlement"))?;
    let after = load(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: SETTLEMENT_CANCELLED,
            entity_type: "eos_settlement",
            entity_id: Some(id),
            before: Some(json!({ "status": before.status })),
            after: Some(json!({ "status": after.status })),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(after)
}

// --- read ---------------------------------------------------------------------------------------

/// Needs `eos.settlement.read`. 404 unknown.
pub async fn get(module: &Eos, caller: &Caller<'_>, id: Uuid) -> Result<Settlement, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, SETTLEMENT_READ).await?;
    let found = load(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    tx.commit().await?;
    Ok(found)
}

/// Needs `eos.settlement.read`. Newest first.
pub async fn list(
    module: &Eos,
    caller: &Caller<'_>,
    filter: SettlementFilter,
    page: &PageRequest,
) -> Result<SettlementPage, AppError> {
    let after = page.cursor.as_deref().map(decode_cursor).transpose()?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, SETTLEMENT_READ).await?;
    let (after_at, after_id) = after.unzip();
    let rows = sqlx::query(concat!(
        "SELECT ",
        settlement_columns!(),
        " FROM eos_settlements WHERE tenant_id = $1 \
           AND ($2::uuid IS NULL OR employee_id = $2) AND ($3::text IS NULL OR status = $3) \
           AND ($4::timestamptz IS NULL OR (created_at, id) < ($4, $5)) \
         ORDER BY created_at DESC, id DESC LIMIT $6"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(filter.employee_id)
    .bind(filter.status.map(SettlementStatus::db_value))
    .bind(after_at)
    .bind(after_id)
    .bind(i64::from(page.limit) + 1)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list settlements"))?;
    tx.commit().await?;
    let mut items = rows
        .iter()
        .map(to_settlement)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode settlement"))?;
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
    Ok(SettlementPage { items, page })
}

fn decode_cursor(cursor: &str) -> Result<(DateTime<Utc>, Uuid), AppError> {
    let bad = || invalid("cursor", "INVALID_VALUE");
    let (micros, id) = cursor.split_once('_').ok_or_else(bad)?;
    let at = DateTime::from_timestamp_micros(micros.parse().map_err(|_| bad())?).ok_or_else(bad)?;
    Ok((at, Uuid::try_parse(id).map_err(|_| bad())?))
}

/// Needs `eos.settlement.read`. 404 unknown. The data of the printable settlement (names of the
/// employee and the employer included; never logged).
pub async fn document(
    module: &Eos,
    caller: &Caller<'_>,
    id: Uuid,
) -> Result<SettlementDocument, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, SETTLEMENT_READ).await?;
    let settlement = load(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    let facts = people::directory::employee_facts(&mut tx, settlement.employee_id)
        .await?
        .ok_or_else(AppError::internal)?;
    let employee = people::insights::employee_refs(&mut tx, &[settlement.employee_id])
        .await?
        .into_iter()
        .next()
        .ok_or_else(AppError::internal)?;
    let entity = tenancy::legal_entities::names(&mut tx)
        .await?
        .into_iter()
        .find(|(entity, _, _)| *entity == facts.legal_entity_id)
        .map(|(_, name_ar, name_en)| DocumentEntity { name_ar, name_en })
        .ok_or_else(AppError::internal)?;
    tx.commit().await?;
    Ok(SettlementDocument {
        is_draft: settlement.status != SettlementStatus::Confirmed,
        settlement,
        employee: DocumentEmployee {
            employee_code: employee.employee_code,
            full_name_ar: employee.full_name_ar,
            full_name_en: employee.full_name_en,
            hire_date: CivilDate::from_naive(facts.hire_date),
        },
        legal_entity: entity,
        generated_on: CivilDate::from_naive(module.today()),
    })
}

pub(crate) async fn load(tx: &mut TenantTx, id: Uuid) -> Result<Option<Settlement>, AppError> {
    let row = sqlx::query(concat!(
        "SELECT ",
        settlement_columns!(),
        " FROM eos_settlements WHERE tenant_id = $1 AND id = $2"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find settlement"))?;
    row.as_ref()
        .map(to_settlement)
        .transpose()
        .map_err(query_failed("decode settlement"))
}

fn to_settlement(row: &sqlx::postgres::PgRow) -> Result<Settlement, sqlx::Error> {
    let decode = |what: &str| sqlx::Error::Decode(what.to_owned().into());
    let termination: String = row.try_get("termination_type")?;
    let status: String = row.try_get("status")?;
    let calculation: serde_json::Value = row.try_get("calculation")?;
    let calculation: Calculation =
        serde_json::from_value(calculation).map_err(|_| decode("calculation"))?;
    let last: NaiveDate = row.try_get("last_working_day")?;
    let at = |column: &str| -> Result<Option<Timestamp>, sqlx::Error> {
        let value: Option<DateTime<Utc>> = row.try_get(column)?;
        Ok(value.map(Timestamp::from_datetime))
    };
    let money = |column: &str| -> Result<Money, sqlx::Error> {
        Ok(Money::from_halalas(row.try_get(column)?))
    };
    let calculated: DateTime<Utc> = row.try_get("calculated_at")?;
    let created: DateTime<Utc> = row.try_get("created_at")?;
    Ok(Settlement {
        id: row.try_get("id")?,
        employee_id: row.try_get("employee_id")?,
        termination_type: TerminationType::from_db(&termination)
            .ok_or_else(|| decode("termination type"))?,
        last_working_day: CivilDate::from_naive(last),
        status: SettlementStatus::from_db(&status).ok_or_else(|| decode("status"))?,
        service_days: row.try_get("service_days")?,
        service: calculation.service,
        wage_base: money("wage_base")?,
        full_award: Money::from_halalas(calculation.full_award),
        award_fraction: format!("{}/{}", calculation.fraction.0, calculation.fraction.1),
        award_amount: money("award_amount")?,
        leave_days_x100: calculation.leave_days_x100,
        leave_encashment: money("leave_encashment")?,
        loan_deduction: money("loan_deduction")?,
        loans_in_payroll: Money::from_halalas(calculation.loans_in_payroll),
        net_amount: money("net_amount")?,
        lines: calculation.lines,
        rules_effective_from: CivilDate::from_naive(calculation.rules_effective_from),
        warnings: row.try_get("warnings")?,
        approval_request_id: row.try_get("approval_request_id")?,
        note: row.try_get("note")?,
        calculated_at: Timestamp::from_datetime(calculated),
        submitted_at: at("submitted_at")?,
        confirmed_at: at("confirmed_at")?,
        created_at: Timestamp::from_datetime(created),
    })
}

// --- rules --------------------------------------------------------------------------------------

/// Needs `eos.settlement.read`. Every version, oldest first (seeds the defaults on first use).
pub async fn list_rules(module: &Eos, caller: &Caller<'_>) -> Result<EosRulesList, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, SETTLEMENT_READ).await?;
    ensure_setup(&mut tx).await?;
    let items = rule_versions(&mut tx).await?;
    tx.commit().await?;
    Ok(EosRulesList { items })
}

async fn rule_versions(tx: &mut TenantTx) -> Result<Vec<EosRulesVersion>, AppError> {
    let rows: Vec<(Uuid, NaiveDate, serde_json::Value, bool, DateTime<Utc>)> = sqlx::query_as(
        "SELECT id, effective_from, rules, needs_verification, created_at FROM eos_rules WHERE tenant_id = $1 \
         ORDER BY effective_from",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list eos rules"))?;
    rows.into_iter()
        .map(|(id, from, rules, verify, created)| {
            Ok(EosRulesVersion {
                id,
                effective_from: CivilDate::from_naive(from),
                rules: serde_json::from_value(rules).map_err(|_| AppError::internal())?,
                needs_verification: verify,
                created_at: Timestamp::from_datetime(created),
            })
        })
        .collect()
}

/// Needs `eos.rule.manage`. 400 invalid rules; 409 DUPLICATE when a version already starts on
/// that date. A version written by a person is not flagged for verification. Audited.
pub async fn create_rules_version(
    module: &Eos,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &EosRulesInput,
) -> Result<EosRulesVersion, AppError> {
    let problems = input.rules.problems();
    if !problems.is_empty() {
        return Err(AppError::validation(
            problems
                .into_iter()
                .map(|(field, code)| field_error(field, code))
                .collect(),
        ));
    }
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RULE_MANAGE).await?;
    ensure_setup(&mut tx).await?;
    let rules = serde_json::to_value(&input.rules).map_err(|_| AppError::internal())?;
    let id: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO eos_rules (tenant_id, effective_from, rules, needs_verification) VALUES ($1, $2, $3, false) \
         ON CONFLICT (tenant_id, effective_from) DO NOTHING RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(input.effective_from.as_naive())
    .bind(&rules)
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("insert eos rules"))?;
    let Some(id) = id else {
        return Err(conflict(
            "A rules version already starts on that date.",
            "effective_from",
            "DUPLICATE",
        ));
    };
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: RULES_VERSION_CREATED,
            entity_type: "eos_rules",
            entity_id: Some(id),
            before: None,
            after: Some(json!({ "effective_from": input.effective_from, "rules": rules })),
        },
    )
    .await?;
    let created = rule_versions(&mut tx)
        .await?
        .into_iter()
        .find(|v| v.id == id)
        .ok_or_else(AppError::internal)?;
    tx.commit().await?;
    Ok(created)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn service_periods() {
        let p = |a, b| {
            let s = service_period(a, b);
            (s.years, s.months, s.days)
        };
        assert_eq!(p(d(2020, 1, 1), d(2026, 12, 31)), (7, 0, 0));
        assert_eq!(p(d(2020, 1, 15), d(2026, 3, 20)), (6, 2, 6));
        assert_eq!(p(d(2026, 1, 10), d(2026, 2, 9)), (0, 1, 0));
        assert_eq!(p(d(2026, 1, 10), d(2026, 2, 8)), (0, 0, 30));
        assert_eq!(p(d(2026, 5, 1), d(2026, 5, 1)), (0, 0, 1));
        assert_eq!(p(d(2026, 5, 2), d(2026, 5, 1)), (0, 0, 0));
    }

    #[test]
    fn statuses_round_trip() {
        for s in [
            SettlementStatus::Draft,
            SettlementStatus::PendingApproval,
            SettlementStatus::Confirmed,
            SettlementStatus::Cancelled,
        ] {
            assert_eq!(SettlementStatus::from_db(s.db_value()), Some(s));
        }
        for t in TerminationType::ALL {
            assert_eq!(TerminationType::from_db(t.db_value()), Some(t));
        }
    }
}
