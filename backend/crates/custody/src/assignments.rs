//! Custody assignments (cards T-0124, T-0154 B2): HR hands an AVAILABLE asset to an employee
//! (condition and accessories out, and optionally the signed paper form) → the asset is ASSIGNED; the
//! employee acknowledges receipt in the app (or HR records the signed form later), or disputes it:
//! HR then corrects the hand-over and asks again, or cancels it. HR records the return (condition in,
//! missing accessories) → the asset is AVAILABLE again, in MAINTENANCE when it came back DAMAGED and
//! LOST when it did not come back; or moves the item to another employee in one step. An assignment
//! is OPEN until returned; the OPEN ones are the employee's outstanding custody.
//!
//! Whoever hands custody out does not handle his own: a hand-over or a transfer to oneself, a return, a
//! transfer, a correction, a cancellation and a new return date of one's own item are another officer's
//! (400 OWN_CUSTODY).
//!
//! [`CustodyStage`] is derived in SQL from the stored facts and today; every query here binds `$1` =
//! tenant and `$2` = today. Reasons and notes never enter the audit, a log or a notification.

use access::Caller;
use alerts::{EntityType, NotificationKind, NotificationParams};
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Days, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, FieldError, Money, PageInfo, PageRequest, Timestamp};
use people::directory::EmployeeFacts;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use crate::assets::{AssetCategory, AssetState, AssetTypeRef};
use crate::damage::CustodyDamageStatus;
use crate::requests::CustodyRequestStatus;
use crate::types::clean_accessories;
use crate::{
    ASSIGNMENT_ACKNOWLEDGED_EVENT, ASSIGNMENT_MANAGE, ASSIGNMENT_READ, ASSIGNMENT_RETURNED_EVENT,
    Custody, assets, clean_text, conflict, field_error, invalid, notices, own_employee,
    query_failed, refuse_own, requests, require_on_employee, require_on_record, types,
};

pub const ASSIGNMENT_CREATED: Action = Action::new("custody.assignment.create");
pub const ASSIGNMENT_ACKNOWLEDGED: Action = Action::new("custody.assignment.acknowledge");
pub const ASSIGNMENT_RETURNED: Action = Action::new("custody.assignment.return");
pub const ASSIGNMENT_DISPUTED: Action = Action::new("custody.assignment.dispute");
pub const ASSIGNMENT_CORRECTED: Action = Action::new("custody.assignment.correct");
pub const ASSIGNMENT_CANCELLED: Action = Action::new("custody.assignment.cancel");
pub const ASSIGNMENT_SETTLED: Action = Action::new("custody.assignment.settle");
pub const ASSIGNMENT_EXPECTED_RETURN: Action = Action::new("custody.assignment.expected_return");
const MAX_NOTE: usize = 500;
const MAX_DISPUTE_NOTE: usize = 300;
/// An assignment or return may be dated at most this many days back.
const MAX_BACKDATE_DAYS: i64 = 366;
/// An expected return within this many days is "due" (spec 13 §10 C4).
pub const RETURN_DUE_DAYS: u64 = 7;

/// The stage of the assignment `s` on `$2`.
macro_rules! stage {
    () => {
        "CASE WHEN s.status <> 'OPEN' THEN s.status \
              WHEN s.disputed_at IS NOT NULL AND s.dispute_resolved_at IS NULL THEN 'DISPUTED' \
              WHEN s.acknowledged_at IS NULL THEN 'AWAITING_RECEIPT' \
              WHEN s.expected_return_on <= $2::date + 7 OR EXISTS ( \
                   SELECT 1 FROM custody_requests r WHERE r.tenant_id = s.tenant_id AND r.assignment_id = s.id \
                   AND r.kind = 'RETURN' AND r.status IN ('PENDING', 'APPROVED')) THEN 'RETURN_DUE' \
              ELSE 'HELD' END"
    };
}

macro_rules! assignment_columns {
    () => {
        concat!(
            "s.id, s.asset_id, s.employee_id, s.assigned_on, s.condition_out, s.acknowledged_at, s.acknowledged_via, \
             s.status, s.returned_on, s.condition_in, s.note, s.return_note, s.created_at, \
             s.expected_return_on, s.accessories, s.accessories_missing, s.undertaking_id, s.request_id, \
             s.disputed_at, s.dispute_reason, s.dispute_note, s.dispute_resolved_at, s.settled_as, s.settled_on, \
             dc.id AS damage_case_id, dc.status AS damage_case_status, \
             (s.status = 'OPEN' AND coalesce(s.expected_return_on < $2::date, false)) AS overdue, \
             a.asset_code, a.category, a.name AS asset_name, a.serial_number, a.value, \
             t.id AS type_ref, t.name_ar AS type_name_ar, t.name_en AS type_name_en, \
             t.number_kind AS type_number_kind, coalesce(t.undertaking_required, false) AS undertaking_required, ",
            stage!(),
            " AS stage"
        )
    };
}

/// The asset, its type (no `type_id` = the built-in type of the category) and its damage case.
macro_rules! asset_join {
    () => {
        " JOIN custody_assets a ON a.tenant_id = s.tenant_id AND a.id = s.asset_id \
          LEFT JOIN custody_types t ON t.tenant_id = a.tenant_id \
            AND (t.id = a.type_id OR (a.type_id IS NULL AND t.seed_code = a.category)) \
          LEFT JOIN custody_damage_cases dc ON dc.tenant_id = s.tenant_id AND dc.assignment_id = s.id"
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Condition {
    New,
    Good,
    Fair,
    Poor,
    Damaged,
    /// Only on return: the asset was not given back.
    Lost,
}

impl Condition {
    /// Where the asset goes when it is returned in this condition.
    const fn state_after_return(self) -> AssetState {
        match self {
            Condition::Lost => AssetState::Lost,
            Condition::Damaged => AssetState::Maintenance,
            Condition::New | Condition::Good | Condition::Fair | Condition::Poor => {
                AssetState::Available
            }
        }
    }

    pub const fn db_value(self) -> &'static str {
        match self {
            Condition::New => "NEW",
            Condition::Good => "GOOD",
            Condition::Fair => "FAIR",
            Condition::Poor => "POOR",
            Condition::Damaged => "DAMAGED",
            Condition::Lost => "LOST",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        Some(match value {
            "NEW" => Condition::New,
            "GOOD" => Condition::Good,
            "FAIR" => Condition::Fair,
            "POOR" => Condition::Poor,
            "DAMAGED" => Condition::Damaged,
            "LOST" => Condition::Lost,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AssignmentStatus {
    /// With the employee: outstanding custody.
    Open,
    Returned,
    /// The hand-over did not take place: cancelled by HR after the employee disputed it (T-0154).
    Cancelled,
    /// Not given back at the end of service: charged or waived on the confirmed settlement (T-0154).
    Settled,
}

impl AssignmentStatus {
    pub const fn db_value(self) -> &'static str {
        match self {
            AssignmentStatus::Open => "OPEN",
            AssignmentStatus::Returned => "RETURNED",
            AssignmentStatus::Cancelled => "CANCELLED",
            AssignmentStatus::Settled => "SETTLED",
        }
    }
}

/// Where an assignment stands today (spec 13 §10), derived by the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CustodyStage {
    /// Waits for the employee to confirm the receipt.
    AwaitingReceipt,
    /// The employee reported a problem with the hand-over: HR corrects or cancels it.
    Disputed,
    /// With the employee.
    Held,
    /// The employee asked to give it back, or it is expected back within 7 days (or late).
    ReturnDue,
    Returned,
    Cancelled,
    /// Charged or waived at the end of service.
    Settled,
}

impl CustodyStage {
    pub const ALL: [CustodyStage; 7] = [
        CustodyStage::AwaitingReceipt,
        CustodyStage::Disputed,
        CustodyStage::Held,
        CustodyStage::ReturnDue,
        CustodyStage::Returned,
        CustodyStage::Cancelled,
        CustodyStage::Settled,
    ];

    pub const fn db_value(self) -> &'static str {
        match self {
            CustodyStage::AwaitingReceipt => "AWAITING_RECEIPT",
            CustodyStage::Disputed => "DISPUTED",
            CustodyStage::Held => "HELD",
            CustodyStage::ReturnDue => "RETURN_DUE",
            CustodyStage::Returned => "RETURNED",
            CustodyStage::Cancelled => "CANCELLED",
            CustodyStage::Settled => "SETTLED",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.db_value() == value)
    }
}

/// Why the employee does not confirm the receipt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CustodyDisputeReason {
    NotReceived,
    ConditionDiffers,
    MissingAccessories,
    Other,
}

impl CustodyDisputeReason {
    const ALL: [CustodyDisputeReason; 4] = [
        CustodyDisputeReason::NotReceived,
        CustodyDisputeReason::ConditionDiffers,
        CustodyDisputeReason::MissingAccessories,
        CustodyDisputeReason::Other,
    ];

    const fn db_value(self) -> &'static str {
        match self {
            CustodyDisputeReason::NotReceived => "NOT_RECEIVED",
            CustodyDisputeReason::ConditionDiffers => "CONDITION_DIFFERS",
            CustodyDisputeReason::MissingAccessories => "MISSING_ACCESSORIES",
            CustodyDisputeReason::Other => "OTHER",
        }
    }

    fn from_db(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.db_value() == value)
    }
}

/// The employee's last objection to a hand-over.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct CustodyDispute {
    pub reason: CustodyDisputeReason,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub note: Option<String>,
    pub disputed_at: Timestamp,
    /// null = HR has not answered yet.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub resolved_at: Option<Timestamp>,
}

/// How an item that did not come back was settled at the end of service.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CustodySettledAs {
    /// Deducted from the settlement.
    Charged,
    /// Nothing was charged, with a reason on the settlement.
    Waived,
}

/// The damage case of an assignment; its details are for the employee and who decides it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct CustodyDamageRef {
    pub id: Uuid,
    pub status: CustodyDamageStatus,
}

/// How the receipt was acknowledged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AcknowledgedVia {
    /// The employee confirmed in the app.
    Employee,
    /// HR recorded the signed paper form.
    SignedForm,
}

impl AcknowledgedVia {
    const fn db_value(self) -> &'static str {
        match self {
            AcknowledgedVia::Employee => "EMPLOYEE",
            AcknowledgedVia::SignedForm => "SIGNED_FORM",
        }
    }

    fn from_db(value: &str) -> Option<Self> {
        match value {
            "EMPLOYEE" => Some(AcknowledgedVia::Employee),
            "SIGNED_FORM" => Some(AcknowledgedVia::SignedForm),
            _ => None,
        }
    }
}

/// An asset handed to an employee.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Assignment {
    pub id: Uuid,
    pub asset_id: Uuid,
    pub asset_code: String,
    pub asset_name: String,
    pub category: AssetCategory,
    /// The company's type of the item (absent until the types were first used).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub custody_type: Option<AssetTypeRef>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub serial_number: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub value: Option<Money>,
    pub employee_id: Uuid,
    pub assigned_on: CivilDate,
    pub condition_out: Condition,
    /// The signed acknowledgement of receipt.
    pub acknowledged: bool,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub acknowledged_at: Option<Timestamp>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub acknowledged_via: Option<AcknowledgedVia>,
    pub status: AssignmentStatus,
    /// Derived by the server.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub stage: CustodyStage,
    /// The day the item is expected back.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected_return_on: Option<CivilDate>,
    /// OPEN after the expected day.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub overdue: bool,
    /// What was handed over with the item.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub accessories: Vec<String>,
    /// Accessories that did not come back with it.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub accessories_missing: Vec<String>,
    /// The undertaking must be accepted to confirm the receipt in the app.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub undertaking_required: bool,
    /// The wording of the undertaking accepted with the receipt.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub undertaking_id: Option<Uuid>,
    /// The custody request this hand-over answers.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dispute: Option<CustodyDispute>,
    /// SETTLED only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub settled_as: Option<CustodySettledAs>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub settled_on: Option<CivilDate>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub damage_case: Option<CustodyDamageRef>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub returned_on: Option<CivilDate>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub condition_in: Option<Condition>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub note: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub return_note: Option<String>,
    pub created_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AssignmentPage {
    pub items: Vec<Assignment>,
    pub page: PageInfo,
}

/// Hand an asset to an employee.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct AssignmentInput {
    pub asset_id: Uuid,
    pub employee_id: Uuid,
    /// Today or up to a year back; not after today.
    pub assigned_on: CivilDate,
    /// The condition handed over (not LOST).
    pub condition: Condition,
    /// The employee signed the paper acknowledgement form (otherwise he acknowledges in the app).
    #[serde(default)]
    pub signed_form: bool,
    /// Up to 500 characters.
    pub note: Option<String>,
    /// On or after the assignment date; omit when no return is planned.
    pub expected_return_on: Option<CivilDate>,
    /// What goes with the item: at most 20 names of 1–60 characters.
    pub accessories: Option<Vec<String>>,
    /// The employee's APPROVED request for an item: it becomes COMPLETED.
    pub request_id: Option<Uuid>,
}

/// The employee confirms the receipt.
#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct AcknowledgeInput {
    /// The undertaking he read and accepts (`GET /v1/custody/undertaking`): the one in force.
    pub undertaking_id: Option<Uuid>,
}

/// Record the return of an assignment.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct ReturnInput {
    /// On or after the assignment date, not after today.
    pub returned_on: CivilDate,
    /// LOST = not given back; DAMAGED = the asset goes to maintenance.
    pub condition: Condition,
    /// Up to 500 characters.
    pub note: Option<String>,
    /// Which of the accessories handed over did not come back.
    pub accessories_missing: Option<Vec<String>>,
}

/// The employee reports a problem with a hand-over instead of confirming it.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct CustodyDisputeInput {
    pub reason: CustodyDisputeReason,
    /// Up to 300 characters.
    pub note: Option<String>,
}

/// HR corrects a disputed hand-over and asks the employee to confirm again.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct CustodyCorrectionInput {
    /// The condition handed over (not LOST).
    pub condition: Condition,
    /// What was really handed over with the item.
    pub accessories: Vec<String>,
}

/// A new expected return of an item that is with the employee.
#[derive(Debug, Clone, Copy, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct CustodyExpectedReturnInput {
    /// Today or later; omit when no return is planned any more.
    pub expected_return_on: Option<CivilDate>,
}

/// Move an item to another employee in one step.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct CustodyTransferInput {
    pub to_employee_id: Uuid,
    /// On or after the assignment date, not after today.
    pub transferred_on: CivilDate,
    /// The condition now (not DAMAGED or LOST: record a return instead).
    pub condition: Condition,
    /// Accessories the first employee did not give back; the others go on with the item.
    pub accessories_missing: Option<Vec<String>>,
    /// On or after the transfer date; omit when no return is planned.
    pub expected_return_on: Option<CivilDate>,
    /// Up to 500 characters, kept on both sides.
    pub note: Option<String>,
}

/// Both sides of a transfer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct CustodyTransfer {
    /// The first employee's assignment, now RETURNED.
    pub returned: Assignment,
    /// The new employee's OPEN assignment, waiting for his confirmation.
    pub opened: Assignment,
}

/// The list filter.
#[derive(Debug, Clone, Copy, Default)]
pub struct AssignmentFilter {
    pub employee_id: Option<Uuid>,
    pub asset_id: Option<Uuid>,
    pub status: Option<AssignmentStatus>,
    pub stage: Option<CustodyStage>,
    pub type_id: Option<Uuid>,
    pub legal_entity_id: Option<Uuid>,
    /// OPEN and expected back on or before this day.
    pub expected_before: Option<CivilDate>,
    /// RETURNED damaged, lost or without all its accessories, and nobody opened a damage case yet.
    pub without_case: bool,
}

fn check_date(date: NaiveDate, today: NaiveDate, field: &str, problems: &mut Vec<FieldError>) {
    if date > today {
        problems.push(field_error(field, "IN_THE_FUTURE"));
    } else if (today - date).num_days() > MAX_BACKDATE_DAYS {
        problems.push(field_error(field, "TOO_FAR_BACK"));
    }
}

/// The accessories that did not come back: a part of what was handed over.
fn check_missing(
    missing: Option<&[String]>,
    handed_over: &[String],
    problems: &mut Vec<FieldError>,
) -> Vec<String> {
    let missing = clean_accessories(missing.unwrap_or_default(), "accessories_missing", problems);
    if missing.iter().any(|name| !handed_over.contains(name)) {
        problems.push(field_error("accessories_missing", "NOT_HANDED_OVER"));
    }
    missing
}

fn checked(problems: Vec<FieldError>) -> Result<(), AppError> {
    if problems.is_empty() {
        Ok(())
    } else {
        Err(AppError::validation(problems))
    }
}

// --- assign -------------------------------------------------------------------------------------

struct NewAssignment<'a> {
    asset_id: Uuid,
    employee: &'a EmployeeFacts,
    assigned_on: NaiveDate,
    condition: Condition,
    signed_form: bool,
    note: Option<&'a str>,
    expected_return_on: Option<NaiveDate>,
    accessories: &'a [String],
    request_id: Option<Uuid>,
}

/// The receiving employee's side of a hand-over (assign and transfer).
fn check_receiver(
    employee: &EmployeeFacts,
    employee_field: &str,
    on: NaiveDate,
    on_field: &str,
    expected_return_on: Option<NaiveDate>,
    problems: &mut Vec<FieldError>,
) {
    if !employee.active {
        problems.push(field_error(employee_field, "INACTIVE"));
    }
    if on < employee.hire_date {
        problems.push(field_error(on_field, "BEFORE_HIRE_DATE"));
    }
    if expected_return_on.is_some_and(|expected| expected < on) {
        problems.push(field_error("expected_return_on", "BEFORE_ASSIGNED_ON"));
    }
}

/// Writes the OPEN assignment, its audit row and the employee's notice.
async fn open(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    today: NaiveDate,
    new: NewAssignment<'_>,
) -> Result<Assignment, AppError> {
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO custody_assignments (tenant_id, asset_id, employee_id, assigned_on, condition_out, \
         acknowledged_at, acknowledged_via, note, expected_return_on, accessories, request_id) \
         VALUES ($1, $2, $3, $4, $5, CASE WHEN $6::boolean THEN now() END, \
                 CASE WHEN $6::boolean THEN $7::text END, $8, $9, $10, $11) RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(new.asset_id)
    .bind(new.employee.id)
    .bind(new.assigned_on)
    .bind(new.condition.db_value())
    .bind(new.signed_form)
    .bind(AcknowledgedVia::SignedForm.db_value())
    .bind(new.note)
    .bind(new.expected_return_on)
    .bind(new.accessories)
    .bind(new.request_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("insert assignment"))?;
    let created = load(tx, id, today).await?.ok_or_else(AppError::internal)?;
    audit::record(
        tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: ASSIGNMENT_CREATED,
            entity_type: "custody_assignment",
            entity_id: Some(id),
            before: None,
            after: Some(json!({
                "asset_id": new.asset_id, "employee_id": new.employee.id, "assigned_on": created.assigned_on,
                "condition_out": new.condition, "signed_form": new.signed_form,
                "expected_return_on": created.expected_return_on, "accessories": new.accessories.len(),
                "request_id": new.request_id,
            })),
        },
    )
    .await?;
    // CUSTODY_ASSIGNED to the employee's own user (T-0130).
    notices::to_employee(
        tx,
        NotificationKind::CustodyAssigned,
        id,
        new.employee.id,
        NotificationParams {
            due_date: Some(created.assigned_on),
            ..NotificationParams::default()
        },
        None,
    )
    .await?;
    Ok(created)
}

/// Needs `custody.assignment.manage` on the employee. 404 unknown asset; 409 NOT_AVAILABLE (assigned,
/// in maintenance, lost or retired) / `request_id` NOT_APPROVED; 400 inactive employee / bad dates /
/// OWN_CUSTODY.
/// The asset becomes ASSIGNED in the same transaction. Audited (no note text).
pub async fn assign(
    module: &Custody,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &AssignmentInput,
) -> Result<Assignment, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let employee =
        require_on_employee(&mut tx, caller, ASSIGNMENT_MANAGE, input.employee_id).await?;
    refuse_own(&mut tx, caller, employee.id, "employee_id").await?;
    let mut problems = Vec::new();
    let assigned_on = input.assigned_on.as_naive();
    let expected = input.expected_return_on.map(|d| d.as_naive());
    check_date(assigned_on, module.today(), "assigned_on", &mut problems);
    if input.condition == Condition::Lost {
        problems.push(field_error("condition", "INVALID_VALUE"));
    }
    let note = clean_text(input.note.as_deref(), "note", MAX_NOTE, &mut problems);
    let accessories = clean_accessories(
        input.accessories.as_deref().unwrap_or_default(),
        "accessories",
        &mut problems,
    );
    check_receiver(
        &employee,
        "employee_id",
        assigned_on,
        "assigned_on",
        expected,
        &mut problems,
    );
    checked(problems)?;
    types::ensure_seeded(&mut tx).await?;
    let asset = assets::lock(&mut tx, input.asset_id).await?;
    if asset.state != AssetState::Available {
        return Err(conflict(
            "The asset is not available (assigned, in maintenance, lost or retired).",
            "asset_id",
            "NOT_AVAILABLE",
        ));
    }
    // The asset before the request, as [`cancel`] locks them.
    if let Some(request) = input.request_id {
        requests::complete_issue(&mut tx, request, employee.id).await?;
    }
    let created = open(
        &mut tx,
        caller,
        meta,
        module.today(),
        NewAssignment {
            asset_id: asset.id,
            employee: &employee,
            assigned_on,
            condition: input.condition,
            signed_form: input.signed_form,
            note: note.as_deref(),
            expected_return_on: expected,
            accessories: &accessories,
            request_id: input.request_id,
        },
    )
    .await?;
    assets::set_state(&mut tx, asset.id, AssetState::Assigned).await?;
    tx.commit().await?;
    Ok(created)
}

// --- what the daily scan reads -------------------------------------------------------------------

/// An OPEN assignment nobody has acknowledged yet (daily alert scan, T-0130).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unacknowledged {
    pub assignment_id: Uuid,
    pub employee_id: Uuid,
    pub assigned_on: chrono::NaiveDate,
}

/// Every OPEN, unacknowledged assignment handed over on or before `assigned_on_or_before`, oldest
/// first (at most 1000). One the employee disputes is not listed: it waits for HR, not for him. In
/// the caller's transaction; no permission check (jobs).
pub async fn unacknowledged(
    tx: &mut db::TenantTx,
    assigned_on_or_before: chrono::NaiveDate,
) -> Result<Vec<Unacknowledged>, AppError> {
    let rows: Vec<(Uuid, Uuid, chrono::NaiveDate)> = sqlx::query_as(
        "SELECT id, employee_id, assigned_on FROM custody_assignments \
         WHERE tenant_id = $1 AND status = 'OPEN' AND acknowledged_at IS NULL AND assigned_on <= $2 \
           AND (disputed_at IS NULL OR dispute_resolved_at IS NOT NULL) \
         ORDER BY assigned_on, id LIMIT 1000",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(assigned_on_or_before)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list unacknowledged assignments"))?;
    Ok(rows
        .into_iter()
        .map(|(assignment_id, employee_id, assigned_on)| Unacknowledged {
            assignment_id,
            employee_id,
            assigned_on,
        })
        .collect())
}

/// An OPEN assignment whose expected return is near or past (daily alert scan, T-0154).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReturnExpected {
    pub assignment_id: Uuid,
    pub employee_id: Uuid,
    pub expected_return_on: NaiveDate,
}

/// Every OPEN assignment expected back within [`RETURN_DUE_DAYS`] of `today` or already late, oldest
/// first (at most 1000). In the caller's transaction; no permission check (jobs).
pub async fn expected_returns(
    tx: &mut TenantTx,
    today: NaiveDate,
) -> Result<Vec<ReturnExpected>, AppError> {
    let until = today
        .checked_add_days(Days::new(RETURN_DUE_DAYS))
        .unwrap_or(today);
    let rows: Vec<(Uuid, Uuid, NaiveDate)> = sqlx::query_as(
        "SELECT id, employee_id, expected_return_on FROM custody_assignments \
         WHERE tenant_id = $1 AND status = 'OPEN' AND expected_return_on <= $2 \
         ORDER BY expected_return_on, id LIMIT 1000",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(until)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list expected returns"))?;
    Ok(rows
        .into_iter()
        .map(
            |(assignment_id, employee_id, expected_return_on)| ReturnExpected {
                assignment_id,
                employee_id,
                expected_return_on,
            },
        )
        .collect())
}

// --- acknowledge / dispute ----------------------------------------------------------------------

/// The employee himself (needs `custody.assignment.read`, any scope) acknowledges in the app; anyone
/// else needs `custody.assignment.manage` on the employee and records the signed paper form. With
/// `undertaking_id` the accepted wording is kept on the assignment; it must be the one in force (409
/// STALE), and a type that requires the undertaking refuses the employee without it (400 REQUIRED).
/// 404 unknown; 409 ALREADY_ACKNOWLEDGED / DISPUTED / NOT_OPEN. Audited.
pub async fn acknowledge(
    module: &Custody,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &AcknowledgeInput,
) -> Result<Assignment, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, ASSIGNMENT_READ).await?;
    let today = module.today();
    let holder = holder_of(&mut tx, id).await?;
    let via = if own_employee(&mut tx, caller).await? == Some(holder) {
        AcknowledgedVia::Employee
    } else {
        require_on_record(&mut tx, caller, ASSIGNMENT_MANAGE, holder).await?;
        AcknowledgedVia::SignedForm
    };
    let current = lock(&mut tx, id, today).await?;
    require_receipt_open(&current)?;
    match input.undertaking_id {
        None if via == AcknowledgedVia::Employee && current.undertaking_required => {
            return Err(invalid("undertaking_id", "REQUIRED"));
        }
        None => {}
        Some(accepted) => {
            types::ensure_seeded(&mut tx).await?;
            if types::current_undertaking(&mut tx).await?.id != accepted {
                return Err(conflict(
                    "The undertaking changed: read the new text first.",
                    "undertaking_id",
                    "STALE",
                ));
            }
        }
    }
    sqlx::query(
        "UPDATE custody_assignments SET acknowledged_at = now(), acknowledged_via = $3, undertaking_id = $4 \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(via.db_value())
    .bind(input.undertaking_id)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("acknowledge assignment"))?;
    let after = load(&mut tx, id, today)
        .await?
        .ok_or_else(AppError::internal)?;
    record(
        &mut tx,
        caller,
        meta,
        ASSIGNMENT_ACKNOWLEDGED,
        id,
        Some(json!({ "acknowledged": false })),
        json!({
            "acknowledged": true, "acknowledged_via": via, "undertaking_id": input.undertaking_id,
        }),
    )
    .await?;
    publish(&mut tx, ASSIGNMENT_ACKNOWLEDGED_EVENT, &after).await?;
    tx.commit().await?;
    Ok(after)
}

/// The employee reports a problem with a hand-over to himself instead of confirming it: HR (the
/// holders of `custody.assignment.manage` over him) is told, CUSTODY_DISPUTED. 403 for anyone else;
/// 409 ALREADY_ACKNOWLEDGED / DISPUTED / NOT_OPEN. Audited (the reason code, never the note).
pub async fn dispute(
    module: &Custody,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &CustodyDisputeInput,
) -> Result<Assignment, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, ASSIGNMENT_READ).await?;
    let today = module.today();
    let holder = holder_of(&mut tx, id).await?;
    if own_employee(&mut tx, caller).await? != Some(holder) {
        // A reader learns that only the employee may; to anyone else the item does not exist.
        require_on_record(&mut tx, caller, ASSIGNMENT_READ, holder).await?;
        return Err(access::AccessDenied.into());
    }
    let current = lock(&mut tx, id, today).await?;
    require_receipt_open(&current)?;
    let mut problems = Vec::new();
    let note = clean_text(
        input.note.as_deref(),
        "note",
        MAX_DISPUTE_NOTE,
        &mut problems,
    );
    checked(problems)?;
    sqlx::query(
        "UPDATE custody_assignments SET disputed_at = now(), dispute_reason = $3, dispute_note = $4, \
         dispute_resolved_at = NULL WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(input.reason.db_value())
    .bind(&note)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("dispute assignment"))?;
    let after = load(&mut tx, id, today)
        .await?
        .ok_or_else(AppError::internal)?;
    record(
        &mut tx,
        caller,
        meta,
        ASSIGNMENT_DISPUTED,
        id,
        None,
        json!({ "reason": input.reason }),
    )
    .await?;
    notices::to_custody_officers(
        &mut tx,
        NotificationKind::CustodyDisputed,
        EntityType::CustodyAssignment,
        id,
        current.employee_id,
        NotificationParams {
            due_date: Some(current.assigned_on),
            ..NotificationParams::default()
        },
        Some(once_now(module)),
    )
    .await?;
    tx.commit().await?;
    Ok(after)
}

/// HR corrects the condition and the accessories of a disputed hand-over; the employee is asked to
/// confirm again (CUSTODY_ASSIGNED). Needs `custody.assignment.manage` on him. 409 NOT_DISPUTED.
/// Audited.
pub async fn correct(
    module: &Custody,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &CustodyCorrectionInput,
) -> Result<Assignment, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let today = module.today();
    let current = lock_disputed(&mut tx, caller, id, today).await?;
    let mut problems = Vec::new();
    if input.condition == Condition::Lost {
        problems.push(field_error("condition", "INVALID_VALUE"));
    }
    let accessories = clean_accessories(&input.accessories, "accessories", &mut problems);
    checked(problems)?;
    sqlx::query(
        "UPDATE custody_assignments SET condition_out = $3, accessories = $4, dispute_resolved_at = now() \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(input.condition.db_value())
    .bind(&accessories)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("correct assignment"))?;
    let after = load(&mut tx, id, today)
        .await?
        .ok_or_else(AppError::internal)?;
    record(
        &mut tx,
        caller,
        meta,
        ASSIGNMENT_CORRECTED,
        id,
        Some(json!({
            "condition_out": current.condition_out, "accessories": current.accessories.len(),
        })),
        json!({ "condition_out": after.condition_out, "accessories": after.accessories.len() }),
    )
    .await?;
    notices::to_employee(
        &mut tx,
        NotificationKind::CustodyAssigned,
        id,
        current.employee_id,
        NotificationParams {
            due_date: Some(current.assigned_on),
            ..NotificationParams::default()
        },
        Some(once_now(module)),
    )
    .await?;
    tx.commit().await?;
    Ok(after)
}

/// HR cancels a disputed hand-over that did not take place: the asset is AVAILABLE again, and the
/// request it answered waits for a hand-over again. Needs `custody.assignment.manage` on the
/// employee. 409 NOT_DISPUTED. Audited.
pub async fn cancel(
    module: &Custody,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
) -> Result<Assignment, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let today = module.today();
    let current = lock_disputed(&mut tx, caller, id, today).await?;
    assets::lock(&mut tx, current.asset_id).await?;
    sqlx::query(
        "UPDATE custody_assignments SET status = 'CANCELLED', dispute_resolved_at = now() \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("cancel assignment"))?;
    assets::set_state(&mut tx, current.asset_id, AssetState::Available).await?;
    requests::close_returns(&mut tx, id, CustodyRequestStatus::Cancelled).await?;
    if let Some(request) = current.request_id {
        requests::reopen_issue(&mut tx, request).await?;
    }
    let after = load(&mut tx, id, today)
        .await?
        .ok_or_else(AppError::internal)?;
    record(
        &mut tx,
        caller,
        meta,
        ASSIGNMENT_CANCELLED,
        id,
        Some(json!({ "status": current.status })),
        json!({ "status": after.status }),
    )
    .await?;
    tx.commit().await?;
    Ok(after)
}

/// HR moves the expected return of an item that is with the employee, who is told (CUSTODY_RETURN_DUE)
/// when there is a new day. Needs `custody.assignment.manage` on him. 409 NOT_OPEN; 400
/// `expected_return_on` IN_THE_PAST. Audited with the day before.
pub async fn set_expected_return(
    module: &Custody,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &CustodyExpectedReturnInput,
) -> Result<Assignment, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let today = module.today();
    let current = lock_managed(&mut tx, caller, id, today).await?;
    require_open(&current)?;
    let expected = input.expected_return_on.map(|d| d.as_naive());
    if expected.is_some_and(|day| day < today) {
        return Err(invalid("expected_return_on", "IN_THE_PAST"));
    }
    if input.expected_return_on == current.expected_return_on {
        return Ok(current);
    }
    sqlx::query(
        "UPDATE custody_assignments SET expected_return_on = $3 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(expected)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("move expected return"))?;
    let after = load(&mut tx, id, today)
        .await?
        .ok_or_else(AppError::internal)?;
    record(
        &mut tx,
        caller,
        meta,
        ASSIGNMENT_EXPECTED_RETURN,
        id,
        Some(json!({ "expected_return_on": current.expected_return_on })),
        json!({ "expected_return_on": after.expected_return_on }),
    )
    .await?;
    if after.expected_return_on.is_some() {
        notices::to_employee(
            &mut tx,
            NotificationKind::CustodyReturnDue,
            id,
            current.employee_id,
            NotificationParams {
                due_date: after.expected_return_on,
                ..NotificationParams::default()
            },
            Some(once_now(module)),
        )
        .await?;
    }
    tx.commit().await?;
    Ok(after)
}

/// The locked assignment an officer is about to close or change: `custody.assignment.manage` on its
/// employee, who is not himself (400 `employee_id` OWN_CUSTODY).
async fn lock_managed(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    id: Uuid,
    today: NaiveDate,
) -> Result<Assignment, AppError> {
    caller.grants(tx, ASSIGNMENT_MANAGE).await?;
    let holder = holder_of(tx, id).await?;
    require_on_record(tx, caller, ASSIGNMENT_MANAGE, holder).await?;
    refuse_own(tx, caller, holder, "employee_id").await?;
    lock(tx, id, today).await
}

/// The employee of an assignment (he never changes), without a lock: the reach is checked before the
/// row is held. 404 unknown.
pub(crate) async fn holder_of(tx: &mut TenantTx, id: Uuid) -> Result<Uuid, AppError> {
    sqlx::query_scalar(
        "SELECT employee_id FROM custody_assignments WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find holder"))?
    .ok_or_else(AppError::not_found)
}

async fn lock_disputed(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    id: Uuid,
    today: NaiveDate,
) -> Result<Assignment, AppError> {
    let current = lock_managed(tx, caller, id, today).await?;
    if current.stage != CustodyStage::Disputed {
        return Err(conflict(
            "The hand-over is not disputed.",
            "status",
            "NOT_DISPUTED",
        ));
    }
    Ok(current)
}

/// OPEN, not confirmed and not disputed: the receipt may be confirmed or disputed.
fn require_receipt_open(assignment: &Assignment) -> Result<(), AppError> {
    require_open(assignment)?;
    if assignment.acknowledged {
        return Err(conflict(
            "The receipt is already acknowledged.",
            "acknowledged",
            "ALREADY_ACKNOWLEDGED",
        ));
    }
    if assignment.stage == CustodyStage::Disputed {
        return Err(conflict(
            "The hand-over is disputed: HR corrects or cancels it first.",
            "status",
            "DISPUTED",
        ));
    }
    Ok(())
}

fn once_now(module: &Custody) -> String {
    module.clock.now().timestamp_micros().to_string()
}

async fn record(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    action: Action,
    id: Uuid,
    before: Option<Value>,
    after: Value,
) -> Result<(), AppError> {
    audit::record(
        tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action,
            entity_type: "custody_assignment",
            entity_id: Some(id),
            before,
            after: Some(after),
        },
    )
    .await?;
    Ok(())
}

// --- return / transfer --------------------------------------------------------------------------

struct Closing<'a> {
    on: NaiveDate,
    condition: Condition,
    missing: &'a [String],
    note: Option<&'a str>,
}

/// Closes a locked OPEN assignment as RETURNED, with its audit row, its event and any open request of
/// the employee to give it back. The asset's state is the caller's.
async fn close(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    today: NaiveDate,
    current: &Assignment,
    closing: Closing<'_>,
) -> Result<Assignment, AppError> {
    sqlx::query(
        "UPDATE custody_assignments SET status = 'RETURNED', returned_on = $3, condition_in = $4, return_note = $5, \
         accessories_missing = $6 WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(current.id)
    .bind(closing.on)
    .bind(closing.condition.db_value())
    .bind(closing.note)
    .bind(closing.missing)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("return assignment"))?;
    requests::close_returns(tx, current.id, CustodyRequestStatus::Completed).await?;
    let after = load(tx, current.id, today)
        .await?
        .ok_or_else(AppError::internal)?;
    record(
        tx,
        caller,
        meta,
        ASSIGNMENT_RETURNED,
        current.id,
        Some(json!({ "status": current.status })),
        json!({
            "status": after.status, "returned_on": after.returned_on, "condition_in": closing.condition,
            "accessories_missing": closing.missing.len(),
        }),
    )
    .await?;
    publish(tx, ASSIGNMENT_RETURNED_EVENT, &after).await?;
    Ok(after)
}

/// Needs `custody.assignment.manage` on the employee. 404 unknown; 409 NOT_OPEN; 400 bad date. In the
/// same transaction the asset becomes AVAILABLE, or LOST / MAINTENANCE when it came back LOST /
/// DAMAGED (T-0154). Audited.
pub async fn return_asset(
    module: &Custody,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &ReturnInput,
) -> Result<Assignment, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let today = module.today();
    let current = lock_managed(&mut tx, caller, id, today).await?;
    require_open(&current)?;
    let mut problems = Vec::new();
    let returned_on = input.returned_on.as_naive();
    check_date(returned_on, today, "returned_on", &mut problems);
    if returned_on < current.assigned_on.as_naive() {
        problems.push(field_error("returned_on", "BEFORE_ASSIGNED_ON"));
    }
    let note = clean_text(input.note.as_deref(), "note", MAX_NOTE, &mut problems);
    let missing = check_missing(
        input.accessories_missing.as_deref(),
        &current.accessories,
        &mut problems,
    );
    checked(problems)?;
    assets::lock(&mut tx, current.asset_id).await?;
    let after = close(
        &mut tx,
        caller,
        meta,
        today,
        &current,
        Closing {
            on: returned_on,
            condition: input.condition,
            missing: &missing,
            note: note.as_deref(),
        },
    )
    .await?;
    assets::set_state(
        &mut tx,
        current.asset_id,
        input.condition.state_after_return(),
    )
    .await?;
    tx.commit().await?;
    Ok(after)
}

/// Moves an item from its holder to another employee: the first assignment is RETURNED and a new one
/// is opened the same day, in one transaction. Needs `custody.assignment.manage` on both. 404
/// unknown; 409 NOT_OPEN; 400 `condition` RETURN_INSTEAD for DAMAGED / LOST. Both audited.
pub async fn transfer(
    module: &Custody,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &CustodyTransferInput,
) -> Result<CustodyTransfer, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let today = module.today();
    let current = lock_managed(&mut tx, caller, id, today).await?;
    let receiver =
        require_on_employee(&mut tx, caller, ASSIGNMENT_MANAGE, input.to_employee_id).await?;
    refuse_own(&mut tx, caller, receiver.id, "to_employee_id").await?;
    require_open(&current)?;
    let mut problems = Vec::new();
    let on = input.transferred_on.as_naive();
    let expected = input.expected_return_on.map(|d| d.as_naive());
    check_date(on, today, "transferred_on", &mut problems);
    if on < current.assigned_on.as_naive() {
        problems.push(field_error("transferred_on", "BEFORE_ASSIGNED_ON"));
    }
    if matches!(input.condition, Condition::Damaged | Condition::Lost) {
        problems.push(field_error("condition", "RETURN_INSTEAD"));
    }
    if receiver.id == current.employee_id {
        problems.push(field_error("to_employee_id", "SAME_EMPLOYEE"));
    }
    check_receiver(
        &receiver,
        "to_employee_id",
        on,
        "transferred_on",
        expected,
        &mut problems,
    );
    let note = clean_text(input.note.as_deref(), "note", MAX_NOTE, &mut problems);
    let missing = check_missing(
        input.accessories_missing.as_deref(),
        &current.accessories,
        &mut problems,
    );
    checked(problems)?;
    // The asset stays ASSIGNED; the lock keeps a catalog change out until the new row is there.
    assets::lock(&mut tx, current.asset_id).await?;
    let returned = close(
        &mut tx,
        caller,
        meta,
        today,
        &current,
        Closing {
            on,
            condition: input.condition,
            missing: &missing,
            note: note.as_deref(),
        },
    )
    .await?;
    let accessories: Vec<String> = current
        .accessories
        .iter()
        .filter(|name| !missing.contains(name))
        .cloned()
        .collect();
    let opened = open(
        &mut tx,
        caller,
        meta,
        today,
        NewAssignment {
            asset_id: current.asset_id,
            employee: &receiver,
            assigned_on: on,
            condition: input.condition,
            signed_form: false,
            note: note.as_deref(),
            expected_return_on: expected,
            accessories: &accessories,
            request_id: None,
        },
    )
    .await?;
    tx.commit().await?;
    Ok(CustodyTransfer { returned, opened })
}

fn require_open(assignment: &Assignment) -> Result<(), AppError> {
    if assignment.status == AssignmentStatus::Open {
        Ok(())
    } else {
        Err(conflict(
            "The assignment is already closed.",
            "status",
            "NOT_OPEN",
        ))
    }
}

async fn publish(
    tx: &mut TenantTx,
    event: jobs::EventType,
    assignment: &Assignment,
) -> Result<(), AppError> {
    notices::publish(
        tx,
        event,
        json!({
            "assignment_id": assignment.id, "asset_id": assignment.asset_id,
            "employee_id": assignment.employee_id, "request_id": assignment.request_id,
        }),
    )
    .await
}

// --- read ---------------------------------------------------------------------------------------

/// Needs `custody.assignment.read` on the assignment's employee. 404 unknown or out of reach.
pub async fn get(module: &Custody, caller: &Caller<'_>, id: Uuid) -> Result<Assignment, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let found = read(&mut tx, caller, id, module.today()).await?;
    tx.commit().await?;
    Ok(found)
}

/// [`get`] in the caller's transaction (the receipts).
pub(crate) async fn read(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    id: Uuid,
    today: NaiveDate,
) -> Result<Assignment, AppError> {
    caller.grants(tx, ASSIGNMENT_READ).await?;
    let found = load(tx, id, today).await?.ok_or_else(AppError::not_found)?;
    require_on_record(tx, caller, ASSIGNMENT_READ, found.employee_id).await?;
    Ok(found)
}

/// With `employee_id`: needs `custody.assignment.read` on that employee; without it: company-wide
/// read (scope ALL). Newest first.
pub async fn list(
    module: &Custody,
    caller: &Caller<'_>,
    filter: AssignmentFilter,
    page: &PageRequest,
) -> Result<AssignmentPage, AppError> {
    let after = page.cursor.as_deref().map(decode_cursor).transpose()?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    match filter.employee_id {
        Some(employee) => {
            require_on_employee(&mut tx, caller, ASSIGNMENT_READ, employee).await?;
        }
        None => caller.require(&mut tx, ASSIGNMENT_READ).await?,
    }
    let in_entity: Option<Vec<Uuid>> = match filter.legal_entity_id {
        Some(entity) => Some(
            people::directory::facts_of(&mut tx, None, Some(entity), None)
                .await?
                .into_keys()
                .collect(),
        ),
        None => None,
    };
    let (after_at, after_id) = after.unzip();
    let rows = sqlx::query(concat!(
        "SELECT * FROM (SELECT ",
        assignment_columns!(),
        " FROM custody_assignments s",
        asset_join!(),
        " WHERE s.tenant_id = $1 \
           AND ($3::uuid IS NULL OR s.employee_id = $3) AND ($4::uuid IS NULL OR s.asset_id = $4) \
           AND ($5::text IS NULL OR s.status = $5) \
           AND ($6::timestamptz IS NULL OR (s.created_at, s.id) < ($6, $7)) \
           AND ($9::uuid IS NULL OR t.id = $9) AND ($10::uuid[] IS NULL OR s.employee_id = ANY($10)) \
           AND ($11::date IS NULL OR (s.status = 'OPEN' AND s.expected_return_on <= $11)) \
           AND (NOT $13::boolean OR (s.status = 'RETURNED' AND dc.id IS NULL \
                AND (s.condition_in IN ('DAMAGED', 'LOST') OR cardinality(s.accessories_missing) > 0)))) AS q \
         WHERE ($12::text IS NULL OR q.stage = $12) \
         ORDER BY q.created_at DESC, q.id DESC LIMIT $8"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(module.today())
    .bind(filter.employee_id)
    .bind(filter.asset_id)
    .bind(filter.status.map(AssignmentStatus::db_value))
    .bind(after_at)
    .bind(after_id)
    .bind(i64::from(page.limit) + 1)
    .bind(filter.type_id)
    .bind(in_entity)
    .bind(filter.expected_before.map(|d| d.as_naive()))
    .bind(filter.stage.map(CustodyStage::db_value))
    .bind(filter.without_case)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list assignments"))?;
    let mut items = decode(&rows)?;
    tx.commit().await?;
    let limit = usize::try_from(page.limit).unwrap_or(usize::MAX);
    let page = if items.len() > limit {
        items.truncate(limit);
        match items.last() {
            Some(last) => cursor_after(last.created_at, last.id)?,
            None => PageInfo::last(),
        }
    } else {
        PageInfo::last()
    };
    Ok(AssignmentPage { items, page })
}

/// The page after the row created at `at` with id `id` (newest first).
pub(crate) fn cursor_after(at: Timestamp, id: Uuid) -> Result<PageInfo, AppError> {
    PageInfo::more(format!(
        "{}_{}",
        at.as_datetime().timestamp_micros(),
        id.simple()
    ))
    .map_err(|_| AppError::internal())
}

pub(crate) fn decode_cursor(cursor: &str) -> Result<(DateTime<Utc>, Uuid), AppError> {
    let bad = || invalid("cursor", "INVALID_VALUE");
    let (micros, id) = cursor.split_once('_').ok_or_else(bad)?;
    let at = DateTime::from_timestamp_micros(micros.parse().map_err(|_| bad())?).ok_or_else(bad)?;
    Ok((at, Uuid::try_parse(id).map_err(|_| bad())?))
}

/// What waits in the company's custody today.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct CustodySummary {
    /// Items with employees (OPEN assignments).
    pub open: i64,
    /// Hand-overs the employee has not confirmed.
    pub awaiting_receipt: i64,
    /// Hand-overs the employee disputes.
    pub disputed: i64,
    /// Items not back after their expected day.
    pub overdue: i64,
    /// Approved requests for an item that wait for the hand-over.
    pub requests_to_hand_over: i64,
    /// Requests to give an item back that wait for the collection.
    pub requests_to_collect: i64,
    /// Damage cases that wait for a decision.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub damage_undecided: i64,
    /// Objections to a charge that wait for an answer.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub objections_open: i64,
    /// Charges the employee was not told of yet: his time to object has not started.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub charges_not_told: i64,
    /// Items returned damaged, lost or incomplete without a damage case.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub returns_without_case: i64,
}

/// Needs `custody.assignment.read` company-wide.
pub async fn summary(module: &Custody, caller: &Caller<'_>) -> Result<CustodySummary, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, ASSIGNMENT_READ).await?;
    let (open, awaiting_receipt, disputed, overdue): (i64, i64, i64, i64) =
        sqlx::query_as(concat!(
            "SELECT count(*), count(*) FILTER (WHERE q.stage = 'AWAITING_RECEIPT'), \
                    count(*) FILTER (WHERE q.stage = 'DISPUTED'), count(*) FILTER (WHERE q.late) \
             FROM (SELECT coalesce(s.expected_return_on < $2::date, false) AS late, ",
            stage!(),
            " AS stage FROM custody_assignments s WHERE s.tenant_id = $1 AND s.status = 'OPEN') AS q"
        ))
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(module.today())
        .fetch_one(&mut *tx)
        .await
        .map_err(query_failed("summarise assignments"))?;
    let (requests_to_hand_over, requests_to_collect): (i64, i64) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE kind = 'ISSUE'), count(*) FILTER (WHERE kind = 'RETURN') \
         FROM custody_requests WHERE tenant_id = $1 AND status = 'APPROVED'",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("summarise custody requests"))?;
    let (damage_undecided, objections_open, charges_not_told): (i64, i64, i64) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE status = 'OPEN'), count(*) FILTER (WHERE objection_status = 'SUBMITTED'), \
                count(*) FILTER (WHERE status = 'CHARGED' AND told_on IS NULL) \
         FROM custody_damage_cases WHERE tenant_id = $1 AND status IN ('OPEN', 'CHARGED')",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("summarise damage cases"))?;
    let returns_without_case: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM custody_assignments s WHERE s.tenant_id = $1 AND s.status = 'RETURNED' \
         AND (s.condition_in IN ('DAMAGED', 'LOST') OR cardinality(s.accessories_missing) > 0) \
         AND NOT EXISTS (SELECT 1 FROM custody_damage_cases c WHERE c.tenant_id = s.tenant_id AND c.assignment_id = s.id)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .map_err(query_failed("count returns without a case"))?;
    tx.commit().await?;
    Ok(CustodySummary {
        open,
        awaiting_receipt,
        disputed,
        overdue,
        requests_to_hand_over,
        requests_to_collect,
        damage_undecided,
        objections_open,
        charges_not_told,
        returns_without_case,
    })
}

/// The assignments of `employee_id` in `statuses`, oldest first: OPEN = his outstanding custody,
/// RETURNED and SETTLED = what the printed clearance lists.
pub(crate) async fn all_of(
    tx: &mut TenantTx,
    employee_id: Uuid,
    statuses: &[AssignmentStatus],
    today: NaiveDate,
) -> Result<Vec<Assignment>, AppError> {
    let rows = sqlx::query(concat!(
        "SELECT ",
        assignment_columns!(),
        " FROM custody_assignments s",
        asset_join!(),
        " WHERE s.tenant_id = $1 AND s.employee_id = $3 \
           AND s.status = ANY($4::text[]) ORDER BY s.assigned_on, a.asset_code, s.created_at"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(today)
    .bind(employee_id)
    .bind(
        statuses
            .iter()
            .map(|status| status.db_value())
            .collect::<Vec<&str>>(),
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list assignments of an employee"))?;
    decode(&rows)
}

fn decode(rows: &[sqlx::postgres::PgRow]) -> Result<Vec<Assignment>, AppError> {
    rows.iter()
        .map(to_assignment)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode assignment"))
}

pub(crate) async fn load(
    tx: &mut TenantTx,
    id: Uuid,
    today: NaiveDate,
) -> Result<Option<Assignment>, AppError> {
    let row = sqlx::query(concat!(
        "SELECT ",
        assignment_columns!(),
        " FROM custody_assignments s",
        asset_join!(),
        " WHERE s.tenant_id = $1 AND s.id = $3"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(today)
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find assignment"))?;
    row.as_ref()
        .map(to_assignment)
        .transpose()
        .map_err(query_failed("decode assignment"))
}

/// The assignment, row-locked (404 unknown).
pub(crate) async fn lock(
    tx: &mut TenantTx,
    id: Uuid,
    today: NaiveDate,
) -> Result<Assignment, AppError> {
    sqlx::query("SELECT id FROM custody_assignments WHERE tenant_id = $1 AND id = $2 FOR UPDATE")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("lock assignment"))?;
    load(tx, id, today).await?.ok_or_else(AppError::not_found)
}

fn to_assignment(row: &sqlx::postgres::PgRow) -> Result<Assignment, sqlx::Error> {
    let unknown = |what: &'static str| sqlx::Error::Decode(what.into());
    let at = |column: &str| -> Result<Option<Timestamp>, sqlx::Error> {
        let value: Option<DateTime<Utc>> = row.try_get(column)?;
        Ok(value.map(Timestamp::from_datetime))
    };
    let day = |column: &str| -> Result<Option<CivilDate>, sqlx::Error> {
        let value: Option<NaiveDate> = row.try_get(column)?;
        Ok(value.map(CivilDate::from_naive))
    };
    let category: String = row.try_get("category")?;
    let condition_out: String = row.try_get("condition_out")?;
    let condition_in: Option<String> = row.try_get("condition_in")?;
    let status: String = row.try_get("status")?;
    let stage: String = row.try_get("stage")?;
    let via: Option<String> = row.try_get("acknowledged_via")?;
    let acknowledged_at = at("acknowledged_at")?;
    let created: DateTime<Utc> = row.try_get("created_at")?;
    let value: Option<i64> = row.try_get("value")?;
    let dispute_reason: Option<String> = row.try_get("dispute_reason")?;
    let settled_as: Option<String> = row.try_get("settled_as")?;
    let damage_status: Option<String> = row.try_get("damage_case_status")?;
    let damage_case = match (row.try_get("damage_case_id")?, damage_status) {
        (Some(id), Some(status)) => Some(CustodyDamageRef {
            id,
            status: CustodyDamageStatus::from_db(&status)
                .ok_or_else(|| unknown("unknown damage status"))?,
        }),
        _ => None,
    };
    let dispute = match (dispute_reason, at("disputed_at")?) {
        (Some(reason), Some(disputed_at)) => Some(CustodyDispute {
            reason: CustodyDisputeReason::from_db(&reason)
                .ok_or_else(|| unknown("unknown dispute reason"))?,
            note: row.try_get("dispute_note")?,
            disputed_at,
            resolved_at: at("dispute_resolved_at")?,
        }),
        _ => None,
    };
    Ok(Assignment {
        id: row.try_get("id")?,
        asset_id: row.try_get("asset_id")?,
        asset_code: row.try_get("asset_code")?,
        asset_name: row.try_get("asset_name")?,
        category: AssetCategory::from_db(&category).ok_or_else(|| unknown("unknown category"))?,
        custody_type: assets::type_ref(row)?,
        serial_number: row.try_get("serial_number")?,
        value: value.map(Money::from_halalas),
        employee_id: row.try_get("employee_id")?,
        assigned_on: day("assigned_on")?.ok_or_else(|| unknown("no assignment date"))?,
        condition_out: Condition::from_db(&condition_out)
            .ok_or_else(|| unknown("unknown condition"))?,
        acknowledged: acknowledged_at.is_some(),
        acknowledged_at,
        acknowledged_via: via.as_deref().and_then(AcknowledgedVia::from_db),
        status: match status.as_str() {
            "OPEN" => AssignmentStatus::Open,
            "RETURNED" => AssignmentStatus::Returned,
            "CANCELLED" => AssignmentStatus::Cancelled,
            "SETTLED" => AssignmentStatus::Settled,
            _ => return Err(unknown("unknown status")),
        },
        stage: CustodyStage::from_db(&stage).ok_or_else(|| unknown("unknown stage"))?,
        expected_return_on: day("expected_return_on")?,
        overdue: row.try_get("overdue")?,
        accessories: row.try_get("accessories")?,
        accessories_missing: row.try_get("accessories_missing")?,
        undertaking_required: row.try_get("undertaking_required")?,
        undertaking_id: row.try_get("undertaking_id")?,
        request_id: row.try_get("request_id")?,
        dispute,
        settled_as: match settled_as.as_deref() {
            None => None,
            Some("CHARGED") => Some(CustodySettledAs::Charged),
            Some("WAIVED") => Some(CustodySettledAs::Waived),
            Some(_) => return Err(unknown("unknown settlement")),
        },
        settled_on: day("settled_on")?,
        damage_case,
        returned_on: day("returned_on")?,
        condition_in: condition_in.as_deref().and_then(Condition::from_db),
        note: row.try_get("note")?,
        return_note: row.try_get("return_note")?,
        created_at: Timestamp::from_datetime(created),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    #[test]
    fn dates_are_bounded() {
        let today = day(2026, 12, 12);
        let mut problems = Vec::new();
        check_date(today, today, "d", &mut problems);
        check_date(day(2025, 12, 12), today, "d", &mut problems);
        assert!(problems.is_empty());
        check_date(day(2026, 12, 13), today, "d", &mut problems);
        check_date(day(2025, 12, 10), today, "d", &mut problems);
        let codes: Vec<_> = problems.into_iter().map(|p| p.code).collect();
        assert_eq!(codes, vec!["IN_THE_FUTURE", "TOO_FAR_BACK"]);
    }

    #[test]
    fn missing_accessories_are_part_of_what_was_handed_over() {
        let handed = ["شاحن".to_owned(), "حقيبة".to_owned()];
        let mut problems = Vec::new();
        assert_eq!(
            check_missing(Some(&handed[..1]), &handed, &mut problems),
            handed[..1]
        );
        assert!(check_missing(None, &handed, &mut problems).is_empty());
        assert!(problems.is_empty());
        check_missing(Some(&handed), &handed[..1], &mut problems);
        assert_eq!(problems[0].code, "NOT_HANDED_OVER");
    }

    #[test]
    fn a_return_decides_where_the_asset_goes() {
        assert_eq!(Condition::Lost.state_after_return(), AssetState::Lost);
        assert_eq!(
            Condition::Damaged.state_after_return(),
            AssetState::Maintenance
        );
        assert_eq!(Condition::Poor.state_after_return(), AssetState::Available);
    }

    #[test]
    fn stages_and_reasons_round_trip() {
        for stage in CustodyStage::ALL {
            assert_eq!(CustodyStage::from_db(stage.db_value()), Some(stage));
            assert_eq!(
                serde_json::to_value(stage).unwrap(),
                json!(stage.db_value())
            );
        }
        for reason in CustodyDisputeReason::ALL {
            assert_eq!(
                CustodyDisputeReason::from_db(reason.db_value()),
                Some(reason)
            );
        }
    }

    #[test]
    fn conditions_round_trip() {
        for condition in [
            Condition::New,
            Condition::Good,
            Condition::Fair,
            Condition::Poor,
            Condition::Damaged,
            Condition::Lost,
        ] {
            assert_eq!(Condition::from_db(condition.db_value()), Some(condition));
        }
    }
}
