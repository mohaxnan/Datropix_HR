//! Exempting an employee from an approved penalty (T-0299). Who may: `discipline.violation.exempt` over him, never the
//! employee himself. What it does to the money depends on where the money is at that moment, and is decided under the lock of
//! the violation:
//!
//! - what no locked run took is given up with [`payroll::waive`]: no run takes it any more;
//! - a run that was only calculated lets go of what it holds and asks to be calculated again; a run that was sent keeps its
//!   amounts, so the exemption is refused (409 `item` IN_RUN) until the run is taken back or locked;
//! - what locked runs took stays taken or is paid back: whoever exempts has to say which (409 `taken_money` REQUIRED). The
//!   amount to pay back is fixed here, WITHOUT what a decided objection already gives back, and goes through the next run
//!   like the refund of an objection ([`payroll::hold_for_run`]).
//!
//! An open objection is answered, not passed over (409 `objection_id` OBJECTION_OPEN). The exempted penalty no longer
//! counts as an earlier one. Payroll comes in through the port [`PenaltyRuns`], because it depends on this crate.

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Utc};
use db::TenantTx;
use kernel::{AppError, EmployeeRef, Money, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::objections::ObjectionStatus;
use crate::violations::{Violation, ViolationStatus, load};
use crate::{
    Discipline, VIOLATION_EXEMPT, conflict, field_error, invalid, payroll, query_failed,
    require_on_employee,
};

pub const VIOLATION_EXEMPTED: Action = Action::new("discipline.violation.exempt");
/// Detail code (field `violation_id`, 403): nobody exempts himself.
pub const OWN_VIOLATION_EXEMPTION: &str = "OWN_VIOLATION_EXEMPTION";

pub type RunsFuture<'a, T> =
    std::pin::Pin<Box<dyn Future<Output = Result<T, AppError>> + Send + 'a>>;

/// The payroll run that holds a penalty, as an exemption needs it.
pub trait PenaltyRuns: Send + Sync {
    /// Locks the run that holds `violation` now and returns it; 409 `item` IN_RUN when it was sent. Asked before the
    /// violation is locked: a calculation locks in that order too.
    fn lock_holder<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        violation: Uuid,
    ) -> RunsFuture<'a, Option<Uuid>>;
    /// `run`, locked before, no longer holds what it was calculated with.
    fn let_go<'a>(&'a self, tx: &'a mut TenantTx, run: Uuid) -> RunsFuture<'a, ()>;
}

/// Without payroll, as in unit tests: a penalty that a run holds is not exempted.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoRuns;

impl PenaltyRuns for NoRuns {
    fn lock_holder<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        violation: Uuid,
    ) -> RunsFuture<'a, Option<Uuid>> {
        Box::pin(async move {
            match payroll::holder_of(tx, violation).await? {
                None => Ok(None),
                Some(_) => Err(busy()),
            }
        })
    }

    fn let_go<'a>(&'a self, _: &'a mut TenantTx, _: Uuid) -> RunsFuture<'a, ()> {
        Box::pin(async { Ok(()) })
    }
}

/// What becomes of the money payroll took before the exemption.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TakenMoney {
    Keep,
    Refund,
}

impl TakenMoney {
    pub const fn db_value(self) -> &'static str {
        match self {
            TakenMoney::Keep => "KEEP",
            TakenMoney::Refund => "REFUND",
        }
    }

    fn from_db(value: &str) -> Option<Self> {
        [TakenMoney::Keep, TakenMoney::Refund]
            .into_iter()
            .find(|one| one.db_value() == value)
    }
}

/// Exempt an employee from a penalty.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct ViolationExemptionInput {
    /// 10–300 characters.
    pub reason: String,
    /// Needed when money was taken already, not allowed otherwise.
    pub taken_money: Option<TakenMoney>,
}

/// An exemption from a penalty and what it did to the money.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ViolationExemption {
    pub violation_id: Uuid,
    /// Null for the employee himself.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub reason: Option<String>,
    pub exempted_at: Timestamp,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub exempted_by: Option<EmployeeRef>,
    pub given_up_amount: Money,
    pub taken_amount: Money,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub taken_money: Option<TakenMoney>,
    pub refund_due: Money,
    pub refunded_amount: Money,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub run_to_recalculate_id: Option<Uuid>,
    /// Who did it (a membership); internal, for the timeline.
    #[serde(skip)]
    pub(crate) by: Uuid,
}

fn busy() -> AppError {
    conflict(
        "A payroll run took or gave back this penalty just now. Try again.",
        "item",
        "PAYROLL_BUSY",
    )
}

/// The money locked runs took of `violation` and no objection gives back: what an exemption has to decide about.
pub(crate) fn taken_of(violation: &Violation) -> i64 {
    violation
        .deducted_amount
        .halalas()
        .min(violation.effective_amount.halalas())
}

/// Why `violation` cannot be exempted now, whoever asks.
fn refusal(violation: &Violation) -> Option<AppError> {
    if violation.status != ViolationStatus::Approved {
        return Some(conflict(
            "Only an approved penalty can be exempted from.",
            "status",
            "NOT_APPROVED",
        ));
    }
    if violation.exempted_at.is_some()
        || violation.objection_status == Some(ObjectionStatus::Accepted)
    {
        return Some(conflict(
            "The employee already bears no penalty for this violation.",
            "status",
            "ALREADY_EXEMPTED",
        ));
    }
    if violation.objection_status == Some(ObjectionStatus::Submitted) {
        return Some(conflict(
            "The employee's objection waits for an answer.",
            "objection_id",
            "OBJECTION_OPEN",
        ));
    }
    None
}

/// May `caller` exempt from `violation` now?
pub(crate) async fn may_exempt(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    violation: &Violation,
) -> Result<bool, AppError> {
    if refusal(violation).is_some() {
        return Ok(false);
    }
    let own = people::directory::employee_of_membership(tx, caller.principal.membership_id).await?;
    Ok(own != Some(violation.employee_id)
        && crate::holds_on(tx, caller, VIOLATION_EXEMPT, violation.employee_id).await?)
}

/// Needs `discipline.violation.exempt` on the employee, never for oneself (403 [`OWN_VIOLATION_EXEMPTION`]). See the module
/// docs for the money. Audited without the reason; the employee is told VIOLATION_DECIDED with `EXEMPTED`.
pub async fn exempt(
    module: &Discipline,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    input: &ViolationExemptionInput,
) -> Result<ViolationExemption, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, VIOLATION_EXEMPT).await?;
    let found = load(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    crate::violations::forbid_untold(&mut tx, caller, &found).await?;
    require_on_employee(&mut tx, caller, VIOLATION_EXEMPT, found.employee_id).await?;
    let me = caller.principal.membership_id;
    if people::directory::employee_of_membership(&mut tx, me).await? == Some(found.employee_id) {
        return Err(AppError {
            code: kernel::ErrorCode::Forbidden,
            message: "Nobody exempts himself from a penalty.".to_owned(),
            details: vec![field_error("violation_id", OWN_VIOLATION_EXEMPTION)],
        });
    }
    let reason = input.reason.trim();
    if !(10..=300).contains(&reason.chars().count()) {
        return Err(invalid("reason", "OUT_OF_RANGE"));
    }
    let run = module.penalty_runs.lock_holder(&mut tx, id).await?;
    let held = payroll::lock_for_outside(&mut tx, id)
        .await?
        .ok_or_else(AppError::not_found)?;
    let violation = load(&mut tx, id).await?.ok_or_else(AppError::internal)?;
    if let Some(refused) = refusal(&violation) {
        return Err(refused);
    }
    // A locked run stays named on a penalty it took whole; it holds nothing any more.
    if held.open && held.held_by != run {
        return Err(busy());
    }
    let taken = taken_of(&violation);
    match (taken > 0, input.taken_money) {
        (true, None) => {
            return Err(conflict(
                "Payroll already took money for this penalty; say whether it is kept or paid back.",
                "taken_money",
                "REQUIRED",
            ));
        }
        (false, Some(_)) => return Err(invalid("taken_money", "NOT_ALLOWED")),
        _ => {}
    }
    let given_up = if held.open { held.remaining.max(0) } else { 0 };
    if given_up > 0 {
        payroll::waive(&mut tx, id, reason).await?;
    }
    sqlx::query(
        "INSERT INTO discipline_exemptions (tenant_id, violation_id, employee_id, reason, exempted_by_membership_id, \
         given_up_amount, taken_amount, taken_money) VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .bind(violation.employee_id)
    .bind(reason)
    .bind(me)
    .bind(given_up)
    .bind(taken)
    .bind(input.taken_money.map(TakenMoney::db_value))
    .execute(&mut *tx)
    .await
    .map_err(query_failed("insert exemption"))?;
    if let Some(run) = run {
        module.penalty_runs.let_go(&mut tx, run).await?;
    }
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: VIOLATION_EXEMPTED,
            entity_type: "discipline_violation",
            entity_id: Some(id),
            before: Some(json!({ "deducted_amount": violation.deducted_amount })),
            after: Some(json!({
                "given_up_amount": given_up, "taken_amount": taken, "taken_money": input.taken_money,
                "run_to_recalculate_id": run,
            })),
        },
    )
    .await?;
    crate::decision::notify_employee(&mut tx, id, violation.employee_id, "EXEMPTED").await?;
    let mut exemption = of_violation(&mut tx, id)
        .await?
        .ok_or_else(AppError::internal)?;
    exemption.run_to_recalculate_id = run;
    tx.commit().await?;
    Ok(exemption)
}

/// The exemption from violation `id`, if any (no permission check).
pub(crate) async fn of_violation(
    tx: &mut TenantTx,
    id: Uuid,
) -> Result<Option<ViolationExemption>, AppError> {
    type Row = (String, Uuid, DateTime<Utc>, i64, i64, Option<String>, i64);
    let row: Option<Row> = sqlx::query_as(
        "SELECT reason, exempted_by_membership_id, exempted_at, given_up_amount, taken_amount, taken_money, refunded_total \
         FROM discipline_exemptions WHERE tenant_id = $1 AND violation_id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find exemption"))?;
    let Some((reason, by, at, given_up, taken, taken_money, refunded)) = row else {
        return Ok(None);
    };
    let taken_money = taken_money
        .as_deref()
        .map(|text| TakenMoney::from_db(text).ok_or_else(AppError::internal))
        .transpose()?;
    let back = if taken_money == Some(TakenMoney::Refund) {
        taken
    } else {
        0
    };
    let exempted_by = people::insights::refs_by_employee_or_membership(tx, &[by])
        .await?
        .remove(&by);
    Ok(Some(ViolationExemption {
        violation_id: id,
        reason: Some(reason),
        exempted_at: Timestamp::from_datetime(at),
        exempted_by,
        given_up_amount: Money::from_halalas(given_up),
        taken_amount: Money::from_halalas(taken),
        taken_money,
        refund_due: Money::from_halalas(back - refunded),
        refunded_amount: Money::from_halalas(refunded),
        run_to_recalculate_id: None,
        by,
    }))
}

/// 409 when an objection to `violation` has nothing left to change: he was exempted and no money stays taken.
pub(crate) async fn forbid_objection(tx: &mut TenantTx, violation: Uuid) -> Result<(), AppError> {
    match of_violation(tx, violation).await? {
        Some(exemption) if exemption.taken_money != Some(TakenMoney::Keep) => Err(conflict(
            "He was exempted from this penalty.",
            "status",
            "ALREADY_EXEMPTED",
        )),
        _ => Ok(()),
    }
}
