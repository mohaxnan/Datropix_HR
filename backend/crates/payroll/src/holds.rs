//! A salary held on a court order (card T-0244 slice 7, migration 0098). HR holds the salary of one employee from a
//! month on; the system never does it by itself. Withholding a wage without a court instrument is a listed violation
//! (claude-orch decision 2026-12-27 on claude-research D15), so the one ground is [`SalaryHoldReasonCode::CourtOrder`]
//! with the reference of the court document; the database refuses any other ground.
//!
//! - While the hold is open, every run of that month or later that is calculated leaves him out with SALARY_HELD
//!   ([`crate::exclusions`]). His payslip is still calculated, so insurance, limits and every total stay right and the
//!   amount is known: it is the money that is kept back, nothing is lost.
//! - A held salary of a locked run is not paid: recording a payment or putting it with the next salary is refused
//!   (409 SALARY_HELD), and the bank file leaves him out (SALARY_HELD).
//! - Releasing the hold: an open run of a held month is marked for a new calculation (it pays him again); the held
//!   salary of every LOCKED month goes with the next salary, as a carried salary of its own month
//!   ([`crate::carry::carry_released`]): a separate amount per month beside the net pay of the next run, in none of its
//!   totals. When the next runs were all sent already, it stays due in its own month and HR pays it alone.
//!   A held month whose run was sent and is not locked yet stops the release (409 HELD_RUN_SENT): lock it first.
//! - Rights: `payroll.run.manage` (as for every payment step), and nobody holds or releases his own salary. Every hold
//!   and release is audited with ids, months and counts only: no reason text, no amount.

use access::{Caller, Permission};
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, Days, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, EmployeeRef, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::corrections::refuse_own;
use crate::payments::{month_of, require_tracked};
use crate::runs::{RunStatus, lock_later_open, lock_status, mark_stale};
use crate::{Payroll, RUN_MANAGE, RUN_READ, conflict, invalid, query_failed};

/// Holding and releasing a salary is a payment step: the same right.
pub(crate) const SALARY_HOLD: Permission = RUN_MANAGE;

pub const SALARY_HELD: Action = Action::new("payroll.salary.hold");
pub const SALARY_RELEASED: Action = Action::new("payroll.salary.release");

/// Characters of a reason.
const REASON: std::ops::RangeInclusive<usize> = 10..=300;

/// The lawful ground of a hold. There is one: a wage is never held by the company's own choice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SalaryHoldReasonCode {
    /// A court ordered it; `document_reference` names the court document.
    CourtOrder,
}

impl SalaryHoldReasonCode {
    pub const fn code(self) -> &'static str {
        match self {
            SalaryHoldReasonCode::CourtOrder => "COURT_ORDER",
        }
    }

    fn from_db(value: &str) -> Option<Self> {
        (value == "COURT_ORDER").then_some(SalaryHoldReasonCode::CourtOrder)
    }
}

/// A salary held by HR on a court order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SalaryHold {
    pub id: Uuid,
    pub employee_id: Uuid,
    /// `YYYY-MM`: the first month that is held.
    pub from_month: String,
    pub reason_code: SalaryHoldReasonCode,
    /// The number of the court document. For payroll staff only: in no notice and no audit row.
    pub document_reference: String,
    /// Why, as HR wrote it. For payroll staff only: in no notice and no audit row.
    pub reason: String,
    pub created_at: Timestamp,
    /// Null for a user without an employee record.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub created_by: Option<EmployeeRef>,
    /// Null while the salary is held.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub released_at: Option<Timestamp>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub released_by: Option<EmployeeRef>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub release_reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SalaryHoldList {
    /// The newest first; at most one is open.
    pub items: Vec<SalaryHold>,
}

/// Hold the salary of one employee from a month on, on a court order.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct SalaryHoldInput {
    /// `YYYY-MM` (INVALID_FORMAT): the first month that is held. Its run, and every later run of his legal entity, may
    /// not be sent for approval yet (409 MONTH_SENT).
    pub from_month: String,
    /// The lawful ground: COURT_ORDER only (any other value is refused as a bad request).
    pub reason_code: SalaryHoldReasonCode,
    /// The number of the court document, 1–120 characters (REQUIRED, TOO_LONG).
    pub document_reference: String,
    /// 10–300 characters (LENGTH).
    pub reason: String,
}

#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct SalaryHoldReleaseInput {
    /// 10–300 characters (LENGTH). Also the reason of each held salary that goes with the next one.
    pub reason: String,
}

/// A held month and its run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SalaryHoldMonth {
    pub run_id: Uuid,
    /// `YYYY-MM`.
    pub month: String,
}

/// What the release did with every month the hold kept back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SalaryHoldRelease {
    pub hold: SalaryHold,
    /// Locked months whose salary now goes with the next salary (`/v1/payroll/runs/{run_id}/carried-salaries` of the
    /// next open run).
    pub carried: Vec<SalaryHoldMonth>,
    /// Locked months whose salary is due in its own month again: the next runs were all sent. Pay them on their own.
    pub due_now: Vec<SalaryHoldMonth>,
    /// Open runs that must be calculated again; then they pay him.
    pub recalculate: Vec<SalaryHoldMonth>,
}

/// Characters of a court document reference.
const MAX_REFERENCE: usize = 120;

fn checked_reference(reference: &str) -> Result<String, AppError> {
    let reference = reference.trim();
    if reference.is_empty() {
        Err(invalid("document_reference", "REQUIRED"))
    } else if reference.chars().count() > MAX_REFERENCE {
        Err(invalid("document_reference", "TOO_LONG"))
    } else {
        Ok(reference.to_owned())
    }
}

fn checked_reason(reason: &str, field: &str) -> Result<String, AppError> {
    let reason = reason.trim();
    if REASON.contains(&reason.chars().count()) {
        Ok(reason.to_owned())
    } else {
        Err(invalid(field, "LENGTH"))
    }
}

/// The employees of `run_id` whose salary is held by a hold that is still open.
pub(crate) async fn held_in(tx: &mut TenantTx, run_id: Uuid) -> Result<Vec<Uuid>, AppError> {
    sqlx::query_scalar(
        "SELECT x.employee_id FROM payroll_run_exclusions x \
         JOIN payroll_salary_holds h ON h.tenant_id = x.tenant_id AND h.id = x.hold_id \
         WHERE x.tenant_id = $1 AND x.run_id = $2 AND h.released_at IS NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(run_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the held salaries of a run"))
}

async fn holds_of(
    module: &Payroll,
    tx: &mut TenantTx,
    employee_id: Uuid,
    only: Option<Uuid>,
) -> Result<Vec<SalaryHold>, AppError> {
    type Row = (
        Uuid,
        NaiveDate,
        String,
        String,
        String,
        DateTime<Utc>,
        Uuid,
        Option<DateTime<Utc>>,
        Option<Uuid>,
        Option<String>,
    );
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT id, from_month, reason_code, document_reference, reason, created_at, created_by_membership_id, \
                released_at, released_by_membership_id, release_reason FROM payroll_salary_holds \
         WHERE tenant_id = $1 AND employee_id = $2 AND ($3::uuid IS NULL OR id = $3) ORDER BY created_at DESC, id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(only)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list salary holds"))?;
    let mut people: Vec<Uuid> = rows.iter().map(|row| row.6).collect();
    people.extend(rows.iter().filter_map(|row| row.8));
    let org = module.attendance.approvals.org.clone();
    let names = org.names(tx, &people).await?;
    rows.into_iter()
        .map(
            |(
                id,
                from,
                code,
                document_reference,
                reason,
                created_at,
                by,
                released_at,
                released_by,
                release_reason,
            )| {
                Ok(SalaryHold {
                    id,
                    employee_id,
                    from_month: month_of(from),
                    reason_code: SalaryHoldReasonCode::from_db(&code)
                        .ok_or_else(AppError::internal)?,
                    document_reference,
                    reason,
                    created_at: Timestamp::from_datetime(created_at),
                    created_by: names.get(&by).cloned(),
                    released_at: released_at.map(Timestamp::from_datetime),
                    released_by: released_by.and_then(|by| names.get(&by).cloned()),
                    release_reason,
                })
            },
        )
        .collect()
}

async fn one_hold(
    module: &Payroll,
    tx: &mut TenantTx,
    employee_id: Uuid,
    id: Uuid,
) -> Result<SalaryHold, AppError> {
    holds_of(module, tx, employee_id, Some(id))
        .await?
        .into_iter()
        .next()
        .ok_or_else(AppError::not_found)
}

/// The legal entity of an employee of this company; 404 otherwise.
async fn legal_entity_of(tx: &mut TenantTx, employee_id: Uuid) -> Result<Uuid, AppError> {
    people::directory::employee_facts(tx, employee_id)
        .await?
        .map(|facts| facts.legal_entity_id)
        .ok_or_else(AppError::not_found)
}

/// Needs `payroll.run.read`. 404 unknown employee (another company's too).
pub async fn list(
    module: &Payroll,
    caller: &Caller<'_>,
    employee_id: Uuid,
) -> Result<SalaryHoldList, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RUN_READ).await?;
    legal_entity_of(&mut tx, employee_id).await?;
    let items = holds_of(module, &mut tx, employee_id, None).await?;
    tx.commit().await?;
    Ok(SalaryHoldList { items })
}

/// Needs `payroll.run.manage`. 400 `from_month` INVALID_FORMAT, `document_reference` REQUIRED / TOO_LONG, `reason`
/// LENGTH; 404 unknown employee; 403
/// `employee_id` OWN_PAYSLIP; 409 `employee_id` ALREADY_HELD (release that one first), `from_month` MONTH_SENT (the run
/// of that month or of a later one was sent for approval or locked). Open runs of those months are marked for a new
/// calculation. Audited without the reason.
pub async fn hold(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
    input: &SalaryHoldInput,
) -> Result<SalaryHold, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, SALARY_HOLD).await?;
    let (from, _) = attendance::report::parse_month(&input.from_month)
        .ok_or_else(|| invalid("from_month", "INVALID_FORMAT"))?;
    let reference = checked_reference(&input.document_reference)?;
    let reason = checked_reason(&input.reason, "reason")?;
    let legal_entity = legal_entity_of(&mut tx, employee_id).await?;
    refuse_own(&mut tx, caller, employee_id).await?;
    // Held until the end: none of these runs is sent meanwhile, and each is calculated again before it is sent.
    let before = from
        .checked_sub_days(Days::new(1))
        .ok_or_else(AppError::internal)?;
    for run in lock_later_open(&mut tx, before).await? {
        if run.legal_entity_id == legal_entity {
            mark_stale(&mut tx, &run).await?;
        }
    }
    let sent: Option<NaiveDate> = sqlx::query_scalar(
        "SELECT period_start FROM payroll_runs WHERE tenant_id = $1 AND legal_entity_id = $2 AND period_start >= $3 \
         AND status NOT IN ('DRAFT', 'CALCULATED') ORDER BY period_start LIMIT 1",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(legal_entity)
    .bind(from)
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("find a sent run after a month"))?;
    if let Some(sent) = sent {
        return Err(conflict(
            &format!(
                "The payroll run of {} was sent for approval already: hold the salary from a later month.",
                month_of(sent)
            ),
            "from_month",
            "MONTH_SENT",
        ));
    }
    let id: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO payroll_salary_holds (tenant_id, employee_id, from_month, reason_code, document_reference, reason, \
         created_by_membership_id) VALUES ($1, $2, $3, $4, $5, $6, $7) ON CONFLICT DO NOTHING RETURNING id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee_id)
    .bind(from)
    .bind(input.reason_code.code())
    .bind(&reference)
    .bind(&reason)
    .bind(caller.principal.membership_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("hold a salary"))?;
    let Some(id) = id else {
        return Err(conflict(
            "This employee's salary is held already. Release that hold first.",
            "employee_id",
            "ALREADY_HELD",
        ));
    };
    let created = one_hold(module, &mut tx, employee_id, id).await?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: SALARY_HELD,
            entity_type: "payroll_salary_hold",
            entity_id: Some(id),
            before: None,
            after: Some(json!({
                "employee_id": employee_id, "from_month": created.from_month, "held": true,
                "reason_code": created.reason_code,
            })),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(created)
}

/// One month the hold kept back.
struct HeldPayslip {
    payslip_id: Uuid,
    run_id: Uuid,
    net: i64,
    /// A place is open already (it cannot be while the hold is open; kept for safety).
    placed: bool,
}

/// Needs `payroll.run.manage`. 400 `reason` LENGTH; 404 unknown hold of this employee (another company's too); 403
/// `employee_id` OWN_PAYSLIP; 409 `status` ALREADY_RELEASED, HELD_RUN_SENT (a held month was sent for approval and is
/// not locked yet: lock it first). See the module for what happens to each held month. Audited without the reason.
pub async fn release(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
    hold_id: Uuid,
    input: &SalaryHoldReleaseInput,
) -> Result<SalaryHoldRelease, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, SALARY_HOLD).await?;
    let reason = checked_reason(&input.reason, "reason")?;
    let released: Option<Option<DateTime<Utc>>> = sqlx::query_scalar(
        "SELECT released_at FROM payroll_salary_holds WHERE tenant_id = $1 AND id = $2 AND employee_id = $3 \
         FOR UPDATE",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(hold_id)
    .bind(employee_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(query_failed("find a salary hold"))?;
    let released = released.ok_or_else(AppError::not_found)?;
    refuse_own(&mut tx, caller, employee_id).await?;
    if released.is_some() {
        return Err(conflict(
            "This hold was released already.",
            "status",
            "ALREADY_RELEASED",
        ));
    }
    let before = one_hold(module, &mut tx, employee_id, hold_id).await?;

    // The months it kept back, oldest first: their runs are locked in the order of the months, then the later open
    // runs, as a carry does.
    type Row = (Uuid, Uuid, NaiveDate, i64, bool);
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT p.id, p.run_id, r.period_start, p.net_amount, \
                EXISTS (SELECT 1 FROM payroll_salary_places s WHERE s.tenant_id = p.tenant_id AND s.run_id = p.run_id \
                          AND s.employee_id = p.employee_id AND s.closed_at IS NULL) \
         FROM payroll_run_exclusions x \
         JOIN payroll_payslips p ON p.tenant_id = x.tenant_id AND p.run_id = x.run_id AND p.employee_id = x.employee_id \
         JOIN payroll_runs r ON r.tenant_id = x.tenant_id AND r.id = x.run_id \
         WHERE x.tenant_id = $1 AND x.hold_id = $2 ORDER BY r.period_start, r.id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(hold_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("read the months of a salary hold"))?;
    let held: Vec<HeldPayslip> = rows
        .into_iter()
        .map(|(payslip_id, run_id, _, net, placed)| HeldPayslip {
            payslip_id,
            run_id,
            net,
            placed,
        })
        .collect();
    let mut runs = Vec::with_capacity(held.len());
    for one in &held {
        runs.push(lock_status(&mut tx, one.run_id).await?);
    }
    if let Some(sent) = runs
        .iter()
        .find(|run| matches!(run.status, RunStatus::Reviewed | RunStatus::Approved))
    {
        return Err(conflict(
            &format!(
                "The payroll run of {} was sent for approval and is not locked yet. Lock it first.",
                sent.month
            ),
            "status",
            "HELD_RUN_SENT",
        ));
    }
    let first_locked = runs
        .iter()
        .filter(|run| run.status == RunStatus::Locked)
        .map(|run| run.period_start.as_naive())
        .min();
    let open = match first_locked {
        Some(start) => lock_later_open(&mut tx, start).await?,
        None => Vec::new(),
    };

    let (mut carried, mut due_now, mut recalculate) = (Vec::new(), Vec::new(), Vec::new());
    let mut to_carry = Vec::new();
    for (one, run) in held.iter().zip(&runs) {
        let month = SalaryHoldMonth {
            run_id: run.id,
            month: run.month.clone(),
        };
        if run.status.is_open() {
            mark_stale(&mut tx, run).await?;
            recalculate.push(month);
            continue;
        }
        // Locked. Nothing kept back, or already placed, or not tracked: nothing to move.
        if one.net <= 0 || one.placed || require_tracked(run).is_err() {
            continue;
        }
        let start = run.period_start.as_naive();
        let next_open = open.iter().any(|later| {
            later.legal_entity_id == run.legal_entity_id && later.period_start.as_naive() > start
        });
        let follows: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM payroll_runs WHERE tenant_id = $1 AND legal_entity_id = $2 AND period_start > $3)",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(run.legal_entity_id)
        .bind(start)
        .fetch_one(&mut *tx)
        .await
        .map_err(query_failed("look for a later run"))?;
        if next_open || !follows {
            to_carry.push(one.payslip_id);
            carried.push(month);
        } else {
            due_now.push(month);
        }
    }
    let by = caller.principal.membership_id;
    crate::carry::carry_released(&mut tx, &to_carry, &reason, by).await?;
    sqlx::query(
        "UPDATE payroll_salary_holds SET released_at = now(), released_by_membership_id = $3, release_reason = $4 \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(hold_id)
    .bind(by)
    .bind(&reason)
    .execute(&mut *tx)
    .await
    .map_err(query_failed("release a salary hold"))?;
    let hold = one_hold(module, &mut tx, employee_id, hold_id).await?;
    let months =
        |list: &[SalaryHoldMonth]| list.iter().map(|m| m.month.clone()).collect::<Vec<_>>();
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: SALARY_RELEASED,
            entity_type: "payroll_salary_hold",
            entity_id: Some(hold_id),
            before: Some(json!({
                "employee_id": employee_id, "from_month": before.from_month, "held": true,
            })),
            after: Some(json!({
                "employee_id": employee_id, "from_month": hold.from_month, "held": false,
                "carried_months": months(&carried), "due_now_months": months(&due_now),
                "recalculate_months": months(&recalculate),
            })),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(SalaryHoldRelease {
        hold,
        carried,
        due_now,
        recalculate,
    })
}
