//! Damaged, lost and incomplete custody items (card T-0154 B3, spec 13 §16). After a return HR opens
//! ONE case per assignment, and a person decides it with a reason: no charge, or a charge up to the
//! estimated cost, taken from the salary ([`crate::payroll`]) or paid directly. The employee must be TOLD:
//! he opens the case ([`seen`]), or HR records the day and the way it was handed to him ([`tell`]). His
//! time to object starts that day ([`crate::objections`]): inside the company (a company value, default 30
//! days) and at the labour court (15 working days); both last days stand on the case. Until he was told,
//! before the company's period is over, and while his objection is open, nothing is deducted. HR may waive
//! what is left or record that it was paid.
//!
//! Nothing here decides by itself, and nobody handles a case of his own (400 OWN_CUSTODY). Read by the
//! employee concerned and by the holders of `custody.damage.manage` over him; to anyone else a case
//! does not exist. The texts never enter the audit, a log or a notification.

use access::{Caller, Target};
use alerts::{EntityType, NotificationKind, NotificationParams};
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Datelike, Days, Months, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, FieldError, Money, PageInfo, PageRequest, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use crate::assignments::{
    Assignment, AssignmentStatus, Condition, cursor_after, decode_cursor, holder_of, load as item,
};
use crate::{
    ASSIGNMENT_READ, Custody, DAMAGE_DECIDED_EVENT, DAMAGE_MANAGE, clean_text, conflict, covers,
    field_error, notices, own_employee, query_failed, refuse_own, require_on_employee,
    require_on_record,
};

pub const DAMAGE_OPENED: Action = Action::new("custody.damage.open");
pub const DAMAGE_UPDATED: Action = Action::new("custody.damage.update");
pub const DAMAGE_DECIDED: Action = Action::new("custody.damage.decide");
pub const DAMAGE_TOLD: Action = Action::new("custody.damage.tell");
pub const DAMAGE_WAIVED: Action = Action::new("custody.damage.waive");
pub const DAMAGE_PAID: Action = Action::new("custody.damage.payment");
/// Largest cost: 10 million SAR, as the book value of an asset.
const MAX_COST: i64 = crate::assets::MAX_VALUE;
const MAX_TEXT: usize = 1000;
const MIN_DESCRIPTION: usize = 10;
const MAX_REFERENCE: usize = 60;
/// Labour Law Art. 91 (R-DD-03): he may go to the labour court within 15 working days after he was told.
pub const COURT_WORKING_DAYS: u32 = 15;
/// Upper bound of the calendar days either period can span.
const OBJECTION_SPAN_DAYS: u64 = 240;

/// Why the case exists (from the recorded return).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CustodyDamageCause {
    Damaged,
    Lost,
    /// The item came back, some of its accessories did not.
    AccessoriesMissing,
}

impl CustodyDamageCause {
    const ALL: [CustodyDamageCause; 3] = [
        CustodyDamageCause::Damaged,
        CustodyDamageCause::Lost,
        CustodyDamageCause::AccessoriesMissing,
    ];

    const fn db_value(self) -> &'static str {
        match self {
            CustodyDamageCause::Damaged => "DAMAGED",
            CustodyDamageCause::Lost => "LOST",
            CustodyDamageCause::AccessoriesMissing => "ACCESSORIES_MISSING",
        }
    }

    /// What a return gives reason for; `None` = it came back complete and in order.
    fn of(assignment: &Assignment) -> Option<Self> {
        match assignment.condition_in {
            Some(Condition::Lost) => Some(CustodyDamageCause::Lost),
            Some(Condition::Damaged) => Some(CustodyDamageCause::Damaged),
            Some(_) if !assignment.accessories_missing.is_empty() => {
                Some(CustodyDamageCause::AccessoriesMissing)
            }
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CustodyDamageStatus {
    /// Waits for the decision.
    Open,
    /// The employee is to pay `due_amount`.
    Charged,
    /// Decided without a charge, or the objection was accepted.
    NotCharged,
    /// Everything due was deducted or paid.
    Recovered,
    /// HR gave up what was left.
    Waived,
}

impl CustodyDamageStatus {
    pub const ALL: [CustodyDamageStatus; 5] = [
        CustodyDamageStatus::Open,
        CustodyDamageStatus::Charged,
        CustodyDamageStatus::NotCharged,
        CustodyDamageStatus::Recovered,
        CustodyDamageStatus::Waived,
    ];

    pub const fn db_value(self) -> &'static str {
        match self {
            CustodyDamageStatus::Open => "OPEN",
            CustodyDamageStatus::Charged => "CHARGED",
            CustodyDamageStatus::NotCharged => "NOT_CHARGED",
            CustodyDamageStatus::Recovered => "RECOVERED",
            CustodyDamageStatus::Waived => "WAIVED",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.db_value() == value)
    }
}

/// How a charge is recovered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CustodyRecovery {
    /// From the salary, at most five days' wage a month; the rest is carried.
    Payroll,
    /// The employee pays outside payroll; HR records it.
    Direct,
}

impl CustodyRecovery {
    const fn db_value(self) -> &'static str {
        match self {
            CustodyRecovery::Payroll => "PAYROLL",
            CustodyRecovery::Direct => "DIRECT",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CustodyObjectionStatus {
    /// Waits for the answer: nothing is deducted.
    Submitted,
    Withdrawn,
    /// No charge is left.
    Accepted,
    /// A lower charge.
    Reduced,
    /// The charge stands.
    Rejected,
}

impl CustodyObjectionStatus {
    const ALL: [CustodyObjectionStatus; 5] = [
        CustodyObjectionStatus::Submitted,
        CustodyObjectionStatus::Withdrawn,
        CustodyObjectionStatus::Accepted,
        CustodyObjectionStatus::Reduced,
        CustodyObjectionStatus::Rejected,
    ];

    pub const fn db_value(self) -> &'static str {
        match self {
            CustodyObjectionStatus::Submitted => "SUBMITTED",
            CustodyObjectionStatus::Withdrawn => "WITHDRAWN",
            CustodyObjectionStatus::Accepted => "ACCEPTED",
            CustodyObjectionStatus::Reduced => "REDUCED",
            CustodyObjectionStatus::Rejected => "REJECTED",
        }
    }
}

/// How the employee was told of the charge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CustodyToldVia {
    /// He opened the case himself.
    Opened,
    /// A paper he signed.
    SignedPaper,
    RegisteredMail,
    Email,
}

impl CustodyToldVia {
    const ALL: [CustodyToldVia; 4] = [
        CustodyToldVia::Opened,
        CustodyToldVia::SignedPaper,
        CustodyToldVia::RegisteredMail,
        CustodyToldVia::Email,
    ];

    const fn db_value(self) -> &'static str {
        match self {
            CustodyToldVia::Opened => "OPENED",
            CustodyToldVia::SignedPaper => "SIGNED_PAPER",
            CustodyToldVia::RegisteredMail => "REGISTERED_MAIL",
            CustodyToldVia::Email => "EMAIL",
        }
    }
}

/// The employee's objection to a charge, and the answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct CustodyObjection {
    pub status: CustodyObjectionStatus,
    pub text: String,
    pub submitted_at: Timestamp,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub answered_at: Option<Timestamp>,
    /// The written answer.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub answer_reason: Option<String>,
}

/// A damaged, lost or incomplete item and what it costs the employee.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct CustodyDamageCase {
    pub id: Uuid,
    pub assignment_id: Uuid,
    pub employee_id: Uuid,
    pub asset_code: String,
    pub asset_name: String,
    pub cause: CustodyDamageCause,
    pub description: String,
    pub estimated_cost: Money,
    pub status: CustodyDamageStatus,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub decided_at: Option<Timestamp>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub decision_reason: Option<String>,
    /// What was charged by the decision.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub charge_amount: Option<Money>,
    /// What he has to pay in all: the charge, or less after an answered objection.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub due_amount: Option<Money>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub recovery: Option<CustodyRecovery>,
    /// The day he was told of the charge; null = not yet, so his time to object has not started and nothing
    /// is deducted.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub told_on: Option<CivilDate>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub told_via: Option<CustodyToldVia>,
    /// The last day to object inside the company; null until he was told.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub objection_deadline: Option<CivilDate>,
    /// The last day to go to the labour court (15 working days after he was told, Art. 91).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub court_deadline: Option<CivilDate>,
    /// The employee may still object today (once per case).
    pub may_object: bool,
    /// The person who reads this may answer the open objection: he manages damage cases, it is not his own
    /// case, and he did not decide the charge.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub may_answer: bool,
    /// Papers and photos of the case that can be opened or are being checked (`GET /v1/files`, owner
    /// `custody_damage_case`).
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub file_count: i64,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub objection: Option<CustodyObjection>,
    /// PAYROLL: the first month (its first day) whose run deducts.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub deduct_from: Option<CivilDate>,
    /// Deducted by locked payroll runs.
    pub deducted_amount: Money,
    /// Held by a payroll run that is not locked yet.
    pub in_payroll: Money,
    /// Still to pay: due, less deducted and paid (0 once the case is closed).
    pub remaining: Money,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub paid_amount: Option<Money>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub paid_on: Option<CivilDate>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub payment_reference: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub waive_reason: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub closed_at: Option<Timestamp>,
    pub created_at: Timestamp,
    /// Who decided: another person answers the objection.
    #[serde(skip)]
    pub(crate) decided_by: Option<Uuid>,
    /// The Riyadh day of the decision.
    #[serde(skip)]
    pub(crate) decided_on: Option<NaiveDate>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct CustodyDamagePage {
    pub items: Vec<CustodyDamageCase>,
    pub page: PageInfo,
}

/// Open a case for a returned item.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct CustodyDamageInput {
    /// RETURNED as DAMAGED or LOST, or with missing accessories.
    pub assignment_id: Uuid,
    /// What happened, 10–1000 characters. The employee reads it.
    pub description: String,
    /// In halalas, 1 … 1 000 000 000. The book value is a hint only.
    pub estimated_cost: Money,
}

/// Correct a case that is not decided yet.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct CustodyDamageUpdate {
    /// 10–1000 characters.
    pub description: String,
    /// In halalas, 1 … 1 000 000 000.
    pub estimated_cost: Money,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CustodyDamageOutcome {
    /// The employee's fault: he pays `charge_amount`.
    Charge,
    /// Not his fault, or not worth charging.
    NoCharge,
}

/// Decide a case.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct CustodyDamageDecisionInput {
    pub outcome: CustodyDamageOutcome,
    /// CHARGE only: in halalas, 1 up to the estimated cost.
    pub charge_amount: Option<Money>,
    /// CHARGE only.
    pub recovery: Option<CustodyRecovery>,
    /// 1–1000 characters. The employee reads it.
    pub reason: String,
}

/// Record that the employee was told of the charge outside the system.
#[derive(Debug, Clone, Copy, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct CustodyToldInput {
    /// The day it was handed to him: on or after the day of the decision, not after today. His time to
    /// object starts here.
    pub told_on: CivilDate,
    /// Not OPENED: that is recorded when he opens the case himself.
    pub told_via: CustodyToldVia,
}

/// Give up what is left of a charge.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct CustodyWaiveInput {
    /// 1–1000 characters. The employee reads it.
    pub reason: String,
}

/// Record that the employee paid what is left, outside payroll.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct CustodyPaymentInput {
    /// All that remains, as the person saw it (409 STALE when it changed).
    pub amount: Money,
    /// On or after the day of the decision, not after today.
    pub paid_on: CivilDate,
    /// The receipt or transfer number, up to 60 characters.
    pub reference: Option<String>,
}

/// The list filter.
#[derive(Debug, Clone, Copy, Default)]
pub struct CustodyDamageFilter {
    pub employee_id: Option<Uuid>,
    pub status: Option<CustodyDamageStatus>,
    /// Only cases whose objection waits for an answer.
    pub objection_open: bool,
    /// Only charges the employee was not told of yet.
    pub not_told: bool,
}

// --- deadlines ----------------------------------------------------------------------------------

/// The last of `count` days after `start` that are neither in `weekend` nor an official holiday (pure).
fn last_day(
    start: NaiveDate,
    count: u32,
    weekend: &[u8],
    holidays: &std::collections::BTreeSet<NaiveDate>,
) -> NaiveDate {
    let mut left = count;
    let mut day = start;
    for _ in 0..OBJECTION_SPAN_DAYS {
        if left == 0 {
            break;
        }
        day = day.succ_opt().unwrap_or(day);
        if leave::law::working_days(day, day, weekend, holidays) == 1 {
            left -= 1;
        }
    }
    day
}

/// (last day inside the company, last day for the labour court) for an employee told on `told_on`: the
/// court counts working days, the company `company_days` without official holidays, and never ends before
/// the court's (pure).
pub fn deadlines(
    told_on: NaiveDate,
    company_days: u16,
    weekend: &[u8],
    holidays: &std::collections::BTreeSet<NaiveDate>,
) -> (NaiveDate, NaiveDate) {
    let court = last_day(told_on, COURT_WORKING_DAYS, weekend, holidays);
    let company = last_day(told_on, u32::from(company_days), &[], holidays);
    (company.max(court), court)
}

/// The first day of the month of `day`.
pub(crate) fn month_of(day: NaiveDate) -> NaiveDate {
    day.with_day(1).unwrap_or(day)
}

/// The first month that begins after `deadline`: a run never depends on the day it is calculated.
fn first_month_after(deadline: NaiveDate) -> NaiveDate {
    month_of(deadline)
        .checked_add_months(Months::new(1))
        .unwrap_or(deadline)
}

// --- open / update / decide ---------------------------------------------------------------------

fn check_facts(description: &str, cost: Money, problems: &mut Vec<FieldError>) -> (String, i64) {
    let description = description.trim().to_owned();
    if !(MIN_DESCRIPTION..=MAX_TEXT).contains(&description.chars().count()) {
        problems.push(field_error("description", "INVALID_LENGTH"));
    }
    let cost = cost.halalas();
    if !(1..=MAX_COST).contains(&cost) {
        problems.push(field_error("estimated_cost", "OUT_OF_RANGE"));
    }
    (description, cost)
}

/// A required text of 1–1000 characters.
pub(crate) fn required_text(value: &str, field: &str, problems: &mut Vec<FieldError>) -> String {
    clean_text(Some(value), field, MAX_TEXT, problems).unwrap_or_else(|| {
        problems.push(field_error(field, "REQUIRED"));
        String::new()
    })
}

fn checked(problems: Vec<FieldError>) -> Result<(), AppError> {
    if problems.is_empty() {
        Ok(())
    } else {
        Err(AppError::validation(problems))
    }
}

/// Needs `custody.damage.manage` on the employee of the assignment. 404 unknown or out of reach; 409
/// `assignment_id` NO_DAMAGE (not returned, or complete and in order) / CASE_EXISTS. Audited.
pub async fn open(
    module: &Custody,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &CustodyDamageInput,
) -> Result<CustodyDamageCase, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, DAMAGE_MANAGE).await?;
    let employee = holder_of(&mut tx, input.assignment_id).await?;
    require_on_record(&mut tx, caller, DAMAGE_MANAGE, employee).await?;
    refuse_own(&mut tx, caller, employee, "employee_id").await?;
    let mut problems = Vec::new();
    let (description, cost) = check_facts(&input.description, input.estimated_cost, &mut problems);
    checked(problems)?;
    let today = module.today();
    let assignment = item(&mut tx, input.assignment_id, today)
        .await?
        .ok_or_else(AppError::not_found)?;
    let cause = CustodyDamageCause::of(&assignment)
        .filter(|_| assignment.status == AssignmentStatus::Returned)
        .ok_or_else(|| {
            conflict(
                "Only an item returned damaged, lost or incomplete gets a damage case.",
                "assignment_id",
                "NO_DAMAGE",
            )
        })?;
    let id: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO custody_damage_cases (tenant_id, assignment_id, employee_id, cause, description, estimated_cost, \
         opened_by_membership_id) VALUES ($1, $2, $3, $4, $5, $6, $7) \
         ON CONFLICT (tenant_id, assignment_id) DO NOTHING RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(assignment.id)
    .bind(employee)
    .bind(cause.db_value())
    .bind(&description)
    .bind(cost)
    .bind(caller.principal.membership_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("insert damage case"))?;
    let id = id.ok_or_else(|| {
        conflict(
            "This item already has a damage case.",
            "assignment_id",
            "CASE_EXISTS",
        )
    })?;
    let created = load(&mut tx, id, today)
        .await?
        .ok_or_else(AppError::internal)?;
    record(&mut tx, caller, meta, DAMAGE_OPENED, None, &created).await?;
    tx.commit().await?;
    Ok(created)
}

/// Needs `custody.damage.manage` on the employee. 409 ALREADY_DECIDED. Audited (the cost).
pub async fn update(
    module: &Custody,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &CustodyDamageUpdate,
) -> Result<CustodyDamageCase, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let today = module.today();
    let before = lock_managed(&mut tx, caller, id, today).await?;
    require_undecided(&before)?;
    let mut problems = Vec::new();
    let (description, cost) = check_facts(&input.description, input.estimated_cost, &mut problems);
    checked(problems)?;
    sqlx::query(
        "UPDATE custody_damage_cases SET description = $3, estimated_cost = $4 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(&description)
    .bind(cost)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("update damage case"))?;
    let after = changed(&mut tx, caller, meta, DAMAGE_UPDATED, &before, today).await?;
    tx.commit().await?;
    Ok(after)
}

/// The charge of a valid decision (`None` = no charge) and the reason (pure).
fn check_decision(
    input: &CustodyDamageDecisionInput,
    estimated_cost: i64,
) -> Result<(Option<(i64, CustodyRecovery)>, String), AppError> {
    let mut problems = Vec::new();
    let charge = match input.outcome {
        CustodyDamageOutcome::NoCharge => {
            for (given, field) in [
                (input.charge_amount.is_some(), "charge_amount"),
                (input.recovery.is_some(), "recovery"),
            ] {
                if given {
                    problems.push(field_error(field, "NOT_ALLOWED"));
                }
            }
            None
        }
        CustodyDamageOutcome::Charge => {
            match input.charge_amount.map(Money::halalas) {
                None => problems.push(field_error("charge_amount", "REQUIRED")),
                Some(amount) if amount > estimated_cost => {
                    problems.push(field_error("charge_amount", "ABOVE_COST"));
                }
                Some(amount) if amount < 1 => {
                    problems.push(field_error("charge_amount", "OUT_OF_RANGE"));
                }
                Some(_) => {}
            }
            if input.recovery.is_none() {
                problems.push(field_error("recovery", "REQUIRED"));
            }
            input.charge_amount.map(Money::halalas).zip(input.recovery)
        }
    };
    let reason = required_text(&input.reason, "reason", &mut problems);
    checked(problems)?;
    Ok((charge, reason))
}

/// Decides an OPEN case with a reason: a person, never a rule. A charge sends the employee a notice
/// (CUSTODY_CHARGED); his time to object starts when he opens the case, or when HR records that he was told
/// ([`tell`]). Needs `custody.damage.manage` on him. 409
/// ALREADY_DECIDED. Audited (amounts, never the reason).
pub async fn decide(
    module: &Custody,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &CustodyDamageDecisionInput,
) -> Result<CustodyDamageCase, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let today = module.today();
    let before = lock_managed(&mut tx, caller, id, today).await?;
    require_undecided(&before)?;
    let (charge, reason) = check_decision(input, before.estimated_cost.halalas())?;
    let status = match charge {
        None => CustodyDamageStatus::NotCharged,
        Some(_) => CustodyDamageStatus::Charged,
    };
    sqlx::query(
        "UPDATE custody_damage_cases SET status = $3, decided_at = $8, decided_by_membership_id = $4, \
         decision_reason = $5, charge_amount = $6::bigint, due_amount = $6::bigint, recovery = $7, \
         closed_at = CASE WHEN $6::bigint IS NULL THEN now() END, \
         closed_by_membership_id = CASE WHEN $6::bigint IS NULL THEN $4 END WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(status.db_value())
    .bind(caller.principal.membership_id)
    .bind(&reason)
    .bind(charge.map(|(amount, _)| amount))
    .bind(charge.map(|(_, recovery)| recovery.db_value()))
    // The same clock as the last day to object.
    .bind(module.clock.now())
    .execute(&mut *tx)
    .await
    .map_err(query_failed("decide damage case"))?;
    let after = changed(&mut tx, caller, meta, DAMAGE_DECIDED, &before, today).await?;
    if after.status == CustodyDamageStatus::Charged {
        tell_employee(
            &mut tx,
            NotificationKind::CustodyCharged,
            &after,
            NotificationParams::default(),
            None,
        )
        .await?;
    }
    publish(&mut tx, &after).await?;
    tx.commit().await?;
    Ok(after)
}

/// The employee opens the case of his own charge: from now on he is told, and his time to object starts
/// today. Opening it again changes nothing, nor does a case without an open charge. 404 for anyone else's.
/// Audited.
pub async fn seen(
    module: &Custody,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
) -> Result<CustodyDamageCase, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let today = module.today();
    let before = lock_own(&mut tx, caller, id, today).await?;
    // Read again behind the row lock: just after midnight the employee must not lose a day (d0062-4).
    let today = module.today();
    let mut after = vec![if needs_telling(&before) {
        write_told(&mut tx, &before, today, CustodyToldVia::Opened, None).await?;
        changed(&mut tx, caller, meta, DAMAGE_TOLD, &before, today).await?
    } else {
        before
    }];
    for_reader(&mut tx, caller, &mut after).await?;
    tx.commit().await?;
    after.pop().ok_or_else(AppError::internal)
}

/// HR records the day and the way the employee was told of the charge outside the system (he has no account,
/// or never opens it). Needs `custody.damage.manage` on him. 409 `status` NOT_CHARGED, `told_on`
/// ALREADY_TOLD; 400 `told_on` IN_THE_FUTURE / BEFORE_DECISION, `told_via` NOT_ALLOWED. Once; audited.
pub async fn tell(
    module: &Custody,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &CustodyToldInput,
) -> Result<CustodyDamageCase, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let today = module.today();
    let before = lock_managed(&mut tx, caller, id, today).await?;
    // Read again behind the row lock: just after midnight the employee must not lose a day (d0062-4).
    let today = module.today();
    require_charged(&before)?;
    if !needs_telling(&before) {
        return Err(conflict(
            "The employee was already told of this charge.",
            "told_on",
            "ALREADY_TOLD",
        ));
    }
    let mut problems = Vec::new();
    let told_on = input.told_on.as_naive();
    if told_on > today {
        problems.push(field_error("told_on", "IN_THE_FUTURE"));
    } else if before.decided_on.is_some_and(|decided| told_on < decided) {
        problems.push(field_error("told_on", "BEFORE_DECISION"));
    }
    if input.told_via == CustodyToldVia::Opened {
        problems.push(field_error("told_via", "NOT_ALLOWED"));
    }
    checked(problems)?;
    let by = Some(caller.principal.membership_id);
    write_told(&mut tx, &before, told_on, input.told_via, by).await?;
    let after = changed(&mut tx, caller, meta, DAMAGE_TOLD, &before, today).await?;
    tx.commit().await?;
    Ok(after)
}

pub(crate) fn needs_telling(case: &CustodyDamageCase) -> bool {
    case.status == CustodyDamageStatus::Charged && case.told_on.is_none()
}

/// Writes the day he was told with both last days, and the first month that may deduct.
pub(crate) async fn write_told(
    tx: &mut TenantTx,
    case: &CustodyDamageCase,
    told_on: NaiveDate,
    via: CustodyToldVia,
    recorded_by: Option<Uuid>,
) -> Result<(), AppError> {
    let until = told_on
        .checked_add_days(Days::new(OBJECTION_SPAN_DAYS))
        .unwrap_or(told_on);
    let holidays = leave::holidays::official_between(tx, told_on, until).await?;
    let settings = tenancy::current_settings(tx).await?;
    let (company, court) = deadlines(
        told_on,
        settings.custody_objection_days,
        &settings.weekend_days,
        &holidays,
    );
    let from_payroll = case.recovery == Some(CustodyRecovery::Payroll);
    sqlx::query(
        "UPDATE custody_damage_cases SET told_on = $3, told_via = $4, told_recorded_by_membership_id = $5, \
         objection_deadline = $6, court_deadline = $7, deduct_month = $8 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(case.id)
    .bind(told_on)
    .bind(via.db_value())
    .bind(recorded_by)
    .bind(company)
    .bind(court)
    .bind(from_payroll.then(|| first_month_after(company)))
    .execute(&mut **tx)
    .await
    .map_err(query_failed("record that the employee was told"))?;
    Ok(())
}

/// HR gives up what is left of a charge, with a reason; the employee is told. A payroll run that held
/// it is no longer up to date and is refused when it is sent or locked. Needs `custody.damage.manage`
/// on him. 409 `status` NOT_CHARGED. Audited (the amount).
pub async fn waive(
    module: &Custody,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &CustodyWaiveInput,
) -> Result<CustodyDamageCase, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let today = module.today();
    let before = lock_managed(&mut tx, caller, id, today).await?;
    require_charged(&before)?;
    let mut problems = Vec::new();
    let reason = required_text(&input.reason, "reason", &mut problems);
    checked(problems)?;
    // An objection nobody answered ends with the charge itself.
    sqlx::query(
        "UPDATE custody_damage_cases SET status = 'WAIVED', waive_reason = $3, held_amount = 0, payroll_run_id = NULL, \
         closed_at = now(), closed_by_membership_id = $4 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(&reason)
    .bind(caller.principal.membership_id)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("waive damage case"))?;
    let after = changed(&mut tx, caller, meta, DAMAGE_WAIVED, &before, today).await?;
    tell_decision(&mut tx, &after, after.status.db_value()).await?;
    publish(&mut tx, &after).await?;
    tx.commit().await?;
    Ok(after)
}

/// HR records that the employee paid all that is left, outside payroll: the case is RECOVERED. Needs
/// `custody.damage.manage` on him. 409 `status` NOT_CHARGED / OBJECTION_OPEN; 409 `amount` STALE when
/// another amount remains. Audited (no reference).
pub async fn record_payment(
    module: &Custody,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &CustodyPaymentInput,
) -> Result<CustodyDamageCase, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let today = module.today();
    let before = lock_managed(&mut tx, caller, id, today).await?;
    require_charged(&before)?;
    if objection_open(&before) {
        return Err(conflict(
            "The employee's objection waits for an answer.",
            "status",
            "OBJECTION_OPEN",
        ));
    }
    let mut problems = Vec::new();
    let paid_on = input.paid_on.as_naive();
    if paid_on > today {
        problems.push(field_error("paid_on", "IN_THE_FUTURE"));
    } else if paid_on < before.decided_on.unwrap_or(paid_on) {
        problems.push(field_error("paid_on", "BEFORE_DECISION"));
    }
    let reference = clean_text(
        input.reference.as_deref(),
        "reference",
        MAX_REFERENCE,
        &mut problems,
    );
    checked(problems)?;
    if input.amount != before.remaining {
        return Err(conflict(
            "Another amount remains now: read the case again.",
            "amount",
            "STALE",
        ));
    }
    sqlx::query(
        "UPDATE custody_damage_cases SET status = 'RECOVERED', paid_amount = $3, paid_on = $4, payment_reference = $5, \
         held_amount = 0, payroll_run_id = NULL, closed_at = now(), closed_by_membership_id = $6 \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(before.remaining.halalas())
    .bind(paid_on)
    .bind(&reference)
    .bind(caller.principal.membership_id)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("record damage payment"))?;
    let after = changed(&mut tx, caller, meta, DAMAGE_PAID, &before, today).await?;
    tx.commit().await?;
    Ok(after)
}

// --- shared with the objections -------------------------------------------------------------------

/// The locked case an officer is about to change: `custody.damage.manage` on its employee, who is not
/// himself. 404 unknown or out of reach.
pub(crate) async fn lock_managed(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    id: Uuid,
    today: NaiveDate,
) -> Result<CustodyDamageCase, AppError> {
    caller.grants(tx, DAMAGE_MANAGE).await?;
    let employee = employee_of(tx, id).await?;
    require_on_record(tx, caller, DAMAGE_MANAGE, employee).await?;
    refuse_own(tx, caller, employee, "employee_id").await?;
    lock(tx, id, today).await
}

/// The caller's OWN case, locked; to anyone else it does not exist.
pub(crate) async fn lock_own(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    id: Uuid,
    today: NaiveDate,
) -> Result<CustodyDamageCase, AppError> {
    caller.grants(tx, ASSIGNMENT_READ).await?;
    let employee = employee_of(tx, id).await?;
    if own_employee(tx, caller).await? != Some(employee) {
        return Err(AppError::not_found());
    }
    lock(tx, id, today).await
}

/// The employee of a case (he never changes), without a lock. 404 unknown.
async fn employee_of(tx: &mut TenantTx, id: Uuid) -> Result<Uuid, AppError> {
    sqlx::query_scalar(
        "SELECT employee_id FROM custody_damage_cases WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find damage case"))?
    .ok_or_else(AppError::not_found)
}

async fn lock(
    tx: &mut TenantTx,
    id: Uuid,
    today: NaiveDate,
) -> Result<CustodyDamageCase, AppError> {
    sqlx::query("SELECT id FROM custody_damage_cases WHERE tenant_id = $1 AND id = $2 FOR UPDATE")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("lock damage case"))?;
    load(tx, id, today).await?.ok_or_else(AppError::not_found)
}

fn require_undecided(case: &CustodyDamageCase) -> Result<(), AppError> {
    if case.status == CustodyDamageStatus::Open {
        Ok(())
    } else {
        Err(conflict(
            "The case is already decided.",
            "status",
            "ALREADY_DECIDED",
        ))
    }
}

pub(crate) fn require_charged(case: &CustodyDamageCase) -> Result<(), AppError> {
    if case.status == CustodyDamageStatus::Charged {
        Ok(())
    } else {
        Err(conflict(
            "The case has no open charge.",
            "status",
            "NOT_CHARGED",
        ))
    }
}

/// A charge with an objection that waits for its answer.
pub(crate) fn objection_open(case: &CustodyDamageCase) -> bool {
    case.status == CustodyDamageStatus::Charged
        && case
            .objection
            .as_ref()
            .is_some_and(|o| o.status == CustodyObjectionStatus::Submitted)
}

/// Reads the case after a change and writes the audit row.
pub(crate) async fn changed(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    action: Action,
    before: &CustodyDamageCase,
    today: NaiveDate,
) -> Result<CustodyDamageCase, AppError> {
    let after = load(tx, before.id, today)
        .await?
        .ok_or_else(AppError::internal)?;
    record(tx, caller, meta, action, Some(before), &after).await?;
    let mut after = vec![after];
    for_reader(tx, caller, &mut after).await?;
    after.pop().ok_or_else(AppError::internal)
}

/// What depends on who reads (`may_answer`), and the number of files. The caller checked that he may read
/// every one of `cases`: each is his own, or he holds `custody.damage.manage` over its employee.
async fn for_reader(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    cases: &mut [CustodyDamageCase],
) -> Result<(), AppError> {
    if cases.is_empty() {
        return Ok(());
    }
    let own = own_employee(tx, caller).await?;
    let ids: Vec<Uuid> = cases.iter().map(|case| case.id).collect();
    let files =
        files::lifecycle::count_of_records(tx, crate::damage_files::OWNER_TYPE, &ids).await?;
    for case in cases {
        case.may_answer = objection_open(case)
            && own != Some(case.employee_id)
            && case.decided_by != Some(caller.principal.membership_id);
        case.file_count = files.get(&case.id).map_or(0, |count| count.usable);
    }
    Ok(())
}

async fn record(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    action: Action,
    before: Option<&CustodyDamageCase>,
    after: &CustodyDamageCase,
) -> Result<(), AppError> {
    audit::record(
        tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action,
            entity_type: "custody_damage_case",
            entity_id: Some(after.id),
            before: before.map(audit_view),
            after: Some(audit_view(after)),
        },
    )
    .await?;
    Ok(())
}

/// What the audit row keeps (no free text).
fn audit_view(case: &CustodyDamageCase) -> Value {
    json!({
        "assignment_id": case.assignment_id, "employee_id": case.employee_id, "cause": case.cause,
        "estimated_cost": case.estimated_cost, "status": case.status, "charge_amount": case.charge_amount,
        "due_amount": case.due_amount, "recovery": case.recovery, "told_on": case.told_on, "told_via": case.told_via,
        "objection_deadline": case.objection_deadline, "court_deadline": case.court_deadline,
        "objection": case.objection.as_ref().map(|o| o.status), "deducted_amount": case.deducted_amount,
        "paid_amount": case.paid_amount, "remaining": case.remaining,
    })
}

async fn tell_employee(
    tx: &mut TenantTx,
    kind: NotificationKind,
    case: &CustodyDamageCase,
    params: NotificationParams,
    once_per: Option<String>,
) -> Result<(), AppError> {
    notices::to_employee_about(
        tx,
        kind,
        EntityType::CustodyDamageCase,
        case.id,
        case.employee_id,
        params,
        once_per,
    )
    .await
}

/// CUSTODY_CHARGE_DECIDED: his objection was answered, or the charge was waived (`decision`).
pub(crate) async fn tell_decision(
    tx: &mut TenantTx,
    case: &CustodyDamageCase,
    decision: &str,
) -> Result<(), AppError> {
    let params = NotificationParams {
        decision: Some(decision.to_owned()),
        ..NotificationParams::default()
    };
    // A reduced charge may be waived later: two notices about one case.
    tell_employee(
        tx,
        NotificationKind::CustodyChargeDecided,
        case,
        params,
        Some(decision.to_owned()),
    )
    .await
}

pub(crate) async fn publish(tx: &mut TenantTx, case: &CustodyDamageCase) -> Result<(), AppError> {
    notices::publish(
        tx,
        DAMAGE_DECIDED_EVENT,
        json!({
            "case_id": case.id, "assignment_id": case.assignment_id, "employee_id": case.employee_id,
            "status": case.status,
        }),
    )
    .await
}

// --- read ---------------------------------------------------------------------------------------

macro_rules! case_select {
    () => {
        "SELECT c.id, c.assignment_id, c.employee_id, a.asset_code, a.name AS asset_name, c.cause, c.description, \
                c.estimated_cost, c.status, c.decided_at, c.decided_by_membership_id, c.decision_reason, \
                c.charge_amount, c.due_amount, c.recovery, c.told_on, c.told_via, c.court_deadline, c.objection_deadline, c.objection_status, c.objection_text, \
                c.objected_at, c.answered_at, c.answer_reason, c.deduct_month, c.deducted_total, c.held_amount, \
                c.paid_amount, c.paid_on, c.payment_reference, c.waive_reason, c.closed_at, c.created_at \
         FROM custody_damage_cases c \
         JOIN custody_assignments s ON s.tenant_id = c.tenant_id AND s.id = c.assignment_id \
         JOIN custody_assets a ON a.tenant_id = s.tenant_id AND a.id = s.asset_id \
         WHERE c.tenant_id = $1"
    };
}

/// The employee himself, or `custody.damage.manage` on him. 404 unknown or out of reach.
pub async fn get(
    module: &Custody,
    caller: &Caller<'_>,
    id: Uuid,
) -> Result<CustodyDamageCase, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, ASSIGNMENT_READ).await?;
    let found = load(&mut tx, id, module.today())
        .await?
        .ok_or_else(AppError::not_found)?;
    if own_employee(&mut tx, caller).await? != Some(found.employee_id) {
        let subject = people::directory::subject_of_employee(&mut tx, found.employee_id)
            .await?
            .ok_or_else(AppError::internal)?;
        let target = Target::Subject(subject);
        if !covers(&mut tx, caller, DAMAGE_MANAGE, &target).await? {
            return Err(AppError::not_found());
        }
    }
    let mut found = vec![found];
    for_reader(&mut tx, caller, &mut found).await?;
    tx.commit().await?;
    found.pop().ok_or_else(AppError::internal)
}

/// With `employee_id`: one's own cases, or `custody.damage.manage` on that employee; without it:
/// company-wide. Newest first.
pub async fn list(
    module: &Custody,
    caller: &Caller<'_>,
    filter: CustodyDamageFilter,
    page: &PageRequest,
) -> Result<CustodyDamagePage, AppError> {
    let (after_at, after_id) = page
        .cursor
        .as_deref()
        .map(decode_cursor)
        .transpose()?
        .unzip();
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, ASSIGNMENT_READ).await?;
    match filter.employee_id {
        Some(employee) => {
            if own_employee(&mut tx, caller).await? != Some(employee) {
                require_on_employee(&mut tx, caller, DAMAGE_MANAGE, employee).await?;
            }
        }
        None => caller.require(&mut tx, DAMAGE_MANAGE).await?,
    }
    let rows = sqlx::query(concat!(
        case_select!(),
        " AND ($2::uuid IS NULL OR c.employee_id = $2) AND ($3::text IS NULL OR c.status = $3) \
          AND (NOT $4::boolean OR (c.status = 'CHARGED' AND c.objection_status = 'SUBMITTED')) \
          AND ($5::timestamptz IS NULL OR (c.created_at, c.id) < ($5, $6)) \
          AND (NOT $8::boolean OR (c.status = 'CHARGED' AND c.told_on IS NULL)) \
          ORDER BY c.created_at DESC, c.id DESC LIMIT $7"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(filter.employee_id)
    .bind(filter.status.map(CustodyDamageStatus::db_value))
    .bind(filter.objection_open)
    .bind(after_at)
    .bind(after_id)
    .bind(i64::from(page.limit) + 1)
    .bind(filter.not_told)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list damage cases"))?;
    let today = module.today();
    let mut items = rows
        .iter()
        .map(|row| to_case(row, today))
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode damage case"))?;
    for_reader(&mut tx, caller, &mut items).await?;
    tx.commit().await?;
    let limit = usize::try_from(page.limit).unwrap_or(usize::MAX);
    let more = items.len() > limit;
    items.truncate(limit);
    let page = match items.last().filter(|_| more) {
        Some(last) => cursor_after(last.created_at, last.id)?,
        None => PageInfo::last(),
    };
    Ok(CustodyDamagePage { items, page })
}

/// Whether a case of the employee still waits for a decision, an answer or money (the clearance).
pub(crate) async fn has_open_case(tx: &mut TenantTx, employee: Uuid) -> Result<bool, AppError> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM custody_damage_cases WHERE tenant_id = $1 AND employee_id = $2 \
         AND status IN ('OPEN', 'CHARGED'))",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("check damage cases"))
}

pub(crate) async fn load(
    tx: &mut TenantTx,
    id: Uuid,
    today: NaiveDate,
) -> Result<Option<CustodyDamageCase>, AppError> {
    let row = sqlx::query(concat!(case_select!(), " AND c.id = $2"))
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(query_failed("find damage case"))?;
    row.as_ref()
        .map(|row| to_case(row, today))
        .transpose()
        .map_err(query_failed("decode damage case"))
}

fn to_case(
    row: &sqlx::postgres::PgRow,
    today: NaiveDate,
) -> Result<CustodyDamageCase, sqlx::Error> {
    let unknown = |what: &'static str| sqlx::Error::Decode(what.into());
    let at = |column: &str| -> Result<Option<Timestamp>, sqlx::Error> {
        let value: Option<DateTime<Utc>> = row.try_get(column)?;
        Ok(value.map(Timestamp::from_datetime))
    };
    let day = |column: &str| -> Result<Option<CivilDate>, sqlx::Error> {
        let value: Option<NaiveDate> = row.try_get(column)?;
        Ok(value.map(CivilDate::from_naive))
    };
    let money = |column: &str| -> Result<Option<Money>, sqlx::Error> {
        let value: Option<i64> = row.try_get(column)?;
        Ok(value.map(Money::from_halalas))
    };
    let cause: String = row.try_get("cause")?;
    let status: String = row.try_get("status")?;
    let status =
        CustodyDamageStatus::from_db(&status).ok_or_else(|| unknown("unknown damage status"))?;
    let recovery: Option<String> = row.try_get("recovery")?;
    let objection_status: Option<String> = row.try_get("objection_status")?;
    let objection = match (objection_status, at("objected_at")?) {
        (Some(stored), Some(submitted_at)) => Some(CustodyObjection {
            status: CustodyObjectionStatus::ALL
                .into_iter()
                .find(|s| s.db_value() == stored)
                .ok_or_else(|| unknown("unknown objection status"))?,
            text: row.try_get("objection_text")?,
            submitted_at,
            answered_at: at("answered_at")?,
            answer_reason: row.try_get("answer_reason")?,
        }),
        _ => None,
    };
    let decided_at: Option<DateTime<Utc>> = row.try_get("decided_at")?;
    let told_on = day("told_on")?;
    let told_via: Option<String> = row.try_get("told_via")?;
    // A deadline without the day he was told is of before 0062: it never started.
    let deadline = day("objection_deadline")?.filter(|_| told_on.is_some());
    let charged = status == CustodyDamageStatus::Charged;
    let deducted: i64 = row.try_get("deducted_total")?;
    let held: i64 = row.try_get("held_amount")?;
    let due = money("due_amount")?;
    let remaining = if charged {
        due.map_or(0, Money::halalas) - deducted
    } else {
        0
    };
    Ok(CustodyDamageCase {
        id: row.try_get("id")?,
        assignment_id: row.try_get("assignment_id")?,
        employee_id: row.try_get("employee_id")?,
        asset_code: row.try_get("asset_code")?,
        asset_name: row.try_get("asset_name")?,
        cause: CustodyDamageCause::ALL
            .into_iter()
            .find(|c| c.db_value() == cause)
            .ok_or_else(|| unknown("unknown damage cause"))?,
        description: row.try_get("description")?,
        estimated_cost: money("estimated_cost")?.ok_or_else(|| unknown("no cost"))?,
        status,
        decided_at: decided_at.map(Timestamp::from_datetime),
        decision_reason: row.try_get("decision_reason")?,
        charge_amount: money("charge_amount")?,
        due_amount: due,
        recovery: match recovery.as_deref() {
            None => None,
            Some("PAYROLL") => Some(CustodyRecovery::Payroll),
            Some("DIRECT") => Some(CustodyRecovery::Direct),
            Some(_) => return Err(unknown("unknown recovery")),
        },
        told_on,
        told_via: match told_via {
            None => None,
            Some(stored) => Some(
                CustodyToldVia::ALL
                    .into_iter()
                    .find(|via| via.db_value() == stored)
                    .ok_or_else(|| unknown("unknown way of telling"))?,
            ),
        },
        objection_deadline: deadline,
        court_deadline: day("court_deadline")?,
        may_object: charged
            && objection.is_none()
            && deadline.is_none_or(|last| today <= last.as_naive()),
        may_answer: false,
        file_count: 0,
        objection,
        deduct_from: day("deduct_month")?,
        deducted_amount: Money::from_halalas(deducted),
        in_payroll: Money::from_halalas(held),
        remaining: Money::from_halalas(remaining),
        paid_amount: money("paid_amount")?,
        paid_on: day("paid_on")?,
        payment_reference: row.try_get("payment_reference")?,
        waive_reason: row.try_get("waive_reason")?,
        closed_at: at("closed_at")?,
        created_at: at("created_at")?.ok_or_else(|| unknown("no creation time"))?,
        decided_by: row.try_get("decided_by_membership_id")?,
        decided_on: decided_at.map(approvals::saudi_date),
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    fn day(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    #[test]
    fn the_two_periods_start_when_he_was_told() {
        // 2026-12-10 is a Thursday; Friday (5) and Saturday (6) are the weekend.
        let told = day(2026, 12, 10);
        let none = BTreeSet::new();
        assert_eq!(
            deadlines(told, 30, &[5, 6], &none),
            (day(2027, 1, 9), day(2026, 12, 31))
        );
        // The company's period never ends before the court's.
        assert_eq!(
            deadlines(told, 15, &[5, 6], &none),
            (day(2026, 12, 31), day(2026, 12, 31))
        );
        // An official holiday counts in neither.
        let holiday: BTreeSet<_> = [day(2026, 12, 14)].into_iter().collect();
        assert_eq!(
            deadlines(told, 30, &[5, 6], &holiday),
            (day(2027, 1, 10), day(2027, 1, 3))
        );
        assert_eq!(first_month_after(day(2026, 12, 31)), day(2027, 1, 1));
        assert_eq!(first_month_after(day(2027, 1, 3)), day(2027, 2, 1));
    }

    #[test]
    fn a_decision_names_a_charge_or_none() {
        let charge = CustodyDamageDecisionInput {
            outcome: CustodyDamageOutcome::Charge,
            charge_amount: Some(Money::from_halalas(500)),
            recovery: Some(CustodyRecovery::Payroll),
            reason: " dropped ".into(),
        };
        let codes = |input: &CustodyDamageDecisionInput| -> Vec<(String, String)> {
            check_decision(input, 1_000)
                .err()
                .map(|e| e.details.into_iter().map(|d| (d.field, d.code)).collect())
                .unwrap_or_default()
        };
        let (decided, reason) = check_decision(&charge, 1_000).unwrap();
        assert_eq!(decided, Some((500, CustodyRecovery::Payroll)));
        assert_eq!(reason, "dropped");
        let high = CustodyDamageDecisionInput {
            charge_amount: Some(Money::from_halalas(1_001)),
            recovery: None,
            reason: " ".into(),
            ..charge.clone()
        };
        let expected = [
            ("charge_amount", "ABOVE_COST"),
            ("recovery", "REQUIRED"),
            ("reason", "REQUIRED"),
        ]
        .map(|(field, code)| (field.to_owned(), code.to_owned()));
        assert_eq!(codes(&high), expected);
        let none = CustodyDamageDecisionInput {
            outcome: CustodyDamageOutcome::NoCharge,
            ..charge
        };
        let expected = [
            ("charge_amount", "NOT_ALLOWED"),
            ("recovery", "NOT_ALLOWED"),
        ]
        .map(|(field, code)| (field.to_owned(), code.to_owned()));
        assert_eq!(codes(&none), expected);
    }
}
