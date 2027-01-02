//! [`attendance::PayrollLocks`] (card T-0144 D4): a schedule change never reaches a day inside a
//! LOCKED payroll run of the employee's legal entity. Read in the caller's tenant transaction.

use std::collections::HashMap;

use attendance::sheet::{
    DifferenceHolder, LeaveTaken, PaidWithout, SheetOf, SheetPayRunState, SheetPlaces, SwitchesOf,
};
use attendance::{CalendarFuture, PayrollLocks};
use chrono::{Datelike, NaiveDate};
use db::TenantTx;
use kernel::{AppError, CivilDate};
use leave::cancel::{LeaveDays, LeavePayRun, LeavePayRunStatus, PayRuns, PayRunsFuture};
use people::service_dates::{DatesFuture, ServiceDates, ServiceDaysChanged};
use tenancy::settings::SheetAttendanceSource;
use uuid::Uuid;

use crate::{conflict, query_failed};

/// The runs of one legal entity and month (`$3` = a day of it).
const RUNS_OF_MONTH: &str = "SELECT status FROM payroll_runs WHERE tenant_id = $1 AND legal_entity_id = $2 \
     AND period_start <= $3 AND period_end >= $3";
/// The same, held until the transaction ends.
const HOLD_RUNS_OF_MONTH: &str = "SELECT status FROM payroll_runs WHERE tenant_id = $1 AND legal_entity_id = $2 \
     AND period_start <= $3 AND period_end >= $3 FOR SHARE NOWAIT";

/// The runs that read the sheet of the pay group `$4`, or (NULL) the one of the legal entity `$2`, for the month of the day `$3`.
macro_rules! runs_of_sheet {
    ($hold:literal) => {
        concat!(
            "SELECT status FROM payroll_runs WHERE tenant_id = $1 AND legal_entity_id = $2 \
             AND period_start <= $3 AND period_end >= $3 \
             AND CASE WHEN $4::uuid IS NULL THEN window_to IS NULL ELSE pay_group_id = $4 END",
            $hold
        )
    };
}
const RUNS_OF_SHEET: &str = runs_of_sheet!("");
/// The same, held until the transaction ends.
pub(crate) const HOLD_RUNS_OF_SHEET: &str = runs_of_sheet!(" FOR SHARE NOWAIT");

/// The payroll module's locked months.
#[derive(Debug, Clone, Copy, Default)]
pub struct LockedMonths;

impl PayrollLocks for LockedMonths {
    fn locked<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        legal_entities: &'a [Uuid],
        from: NaiveDate,
        to: NaiveDate,
    ) -> CalendarFuture<'a, bool> {
        Box::pin(async move {
            if legal_entities.is_empty() || to < from {
                return Ok(false);
            }
            sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM payroll_runs WHERE tenant_id = $1 AND status = 'LOCKED' \
                 AND legal_entity_id = ANY($2) AND COALESCE(counted_from, window_from, period_start) <= $4 \
                 AND COALESCE(window_to, period_end) >= $3)",
            )
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(legal_entities)
            .bind(from)
            .bind(to)
            .fetch_one(&mut **tx)
            .await
            .map_err(query_failed("read locked payroll months"))
        })
    }

    /// T-0288: two groups of one legal entity can count a day in two months, so only the run of his own group closes it for him.
    fn locked_of<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        employees: &'a [Uuid],
        _legal_entities: &'a [Uuid],
        from: NaiveDate,
        to: NaiveDate,
    ) -> CalendarFuture<'a, bool> {
        Box::pin(async move {
            if employees.is_empty() || to < from {
                return Ok(false);
            }
            sqlx::query_scalar(concat!(
                "SELECT EXISTS (SELECT 1 FROM payroll_runs r JOIN employees e ON e.tenant_id = r.tenant_id AND e.id = ANY($2) \
                 WHERE r.tenant_id = $1 AND r.status = 'LOCKED' \
                   AND COALESCE(r.counted_from, r.window_from, r.period_start) <= $4 \
                   AND COALESCE(r.window_to, r.period_end) >= $3 \
                   AND (EXISTS (SELECT 1 FROM payroll_payslips p WHERE p.tenant_id = r.tenant_id AND p.run_id = r.id \
                                AND p.employee_id = e.id) \
                        OR (e.legal_entity_id = r.legal_entity_id AND",
                crate::pay_groups::run_pays!("r", "e.id"),
                ")))"
            ))
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(employees)
            .bind(from)
            .bind(to)
            .fetch_one(&mut **tx)
            .await
            .map_err(query_failed("read the locked payroll months of people"))
        })
    }

    /// T-0149: a held run cannot move until the sheet's transaction ends, as for a loan change below.
    fn run_state<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        legal_entity: Uuid,
        month: NaiveDate,
        hold: bool,
    ) -> CalendarFuture<'a, SheetPayRunState> {
        Box::pin(async move {
            let read = if hold {
                sqlx::query_scalar(HOLD_RUNS_OF_MONTH)
            } else {
                sqlx::query_scalar(RUNS_OF_MONTH)
            };
            let statuses: Vec<String> = read
                .bind(tx.tenant().tenant_id.as_uuid())
                .bind(legal_entity)
                .bind(month)
                .fetch_all(&mut **tx)
                .await
                .map_err(|error| {
                    if is_lock_not_available(&error) {
                        busy()
                    } else {
                        query_failed("read the payroll run of a month")(error)
                    }
                })?;
            Ok(statuses
                .iter()
                .map(|status| sheet_state(status))
                .max()
                .unwrap_or_default())
        })
    }

    /// T-0288 S2. Groups whose run counts other days have their own sheet: their runs do not read the one of the legal entity.
    fn sheet_run_state<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        of: SheetOf,
        month: NaiveDate,
        hold: bool,
    ) -> CalendarFuture<'a, SheetPayRunState> {
        Box::pin(async move {
            let read = if hold {
                sqlx::query_scalar(HOLD_RUNS_OF_SHEET)
            } else {
                sqlx::query_scalar(RUNS_OF_SHEET)
            };
            let statuses: Vec<String> = read
                .bind(tx.tenant().tenant_id.as_uuid())
                .bind(of.entity)
                .bind(month)
                .bind(of.group)
                .fetch_all(&mut **tx)
                .await
                .map_err(|error| {
                    if is_lock_not_available(&error) {
                        busy()
                    } else {
                        query_failed("read the payroll run of a sheet")(error)
                    }
                })?;
            let states = statuses.iter().map(|status| sheet_state(status));
            Ok(states.max().unwrap_or_default())
        })
    }

    /// T-0288 S2.
    fn sheet_places<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        month: NaiveDate,
    ) -> CalendarFuture<'a, SheetPlaces> {
        Box::pin(crate::sheet_places::of_month(tx, month))
    }

    /// T-0288 S2d.
    fn paid_without<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        of: SheetOf,
        month: NaiveDate,
    ) -> CalendarFuture<'a, PaidWithout> {
        Box::pin(crate::unconfirmed::paid_without(tx, of, month))
    }

    /// T-0293.
    fn leave_taken<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        of: SheetOf,
        month: NaiveDate,
        employees: &'a [Uuid],
        hold: bool,
    ) -> CalendarFuture<'a, HashMap<Uuid, LeaveTaken>> {
        Box::pin(crate::unconfirmed::leave_taken(
            tx,
            (of, month),
            employees,
            hold,
        ))
    }

    /// T-0288 S2b.
    fn reviewed_by<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        member: Uuid,
    ) -> CalendarFuture<'a, Vec<SheetOf>> {
        Box::pin(crate::pay_group_people::sheets_reviewed_by(tx, member))
    }

    /// T-0288 S2b.
    fn reviewer_of<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        group: Uuid,
    ) -> CalendarFuture<'a, Option<Uuid>> {
        Box::pin(crate::pay_group_people::active_reviewer_of(tx, group))
    }

    /// T-0280 S1: what the pay group of `employee` chose for that month, else the company.
    fn attendance_source<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        legal_entity: Uuid,
        month: NaiveDate,
        employee: Uuid,
    ) -> CalendarFuture<'a, Option<SheetAttendanceSource>> {
        Box::pin(async move {
            let group =
                crate::pay_groups::employee_group_at(tx, employee, legal_entity, month).await?;
            Ok(Some(
                crate::attendance_month::source_of_month(tx, group, month).await?,
            ))
        })
    }

    /// T-0280 S3i: what the pay group that pays each of them in that month states.
    fn sheet_switches<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        month: NaiveDate,
        employees: &'a [Uuid],
    ) -> CalendarFuture<'a, Option<SwitchesOf>> {
        Box::pin(async move {
            crate::item_switches::of_people(tx, month, employees)
                .await
                .map(Some)
        })
    }

    /// T-0231 slice 2. A run takes an ADDED difference only in its own month or later (`attendance_difference::due`),
    /// and only while it is calculated, which holds the run `FOR UPDATE`: holding every run from `from` on that is not
    /// locked keeps them all from taking it until the move is stored. A locked run never changes its payslips.
    fn difference_holder<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        legal_entity: Uuid,
        from: NaiveDate,
        employee: Uuid,
        difference: Uuid,
    ) -> CalendarFuture<'a, DifferenceHolder> {
        Box::pin(async move {
            let tenant = *tx.tenant().tenant_id.as_uuid();
            hold_runs_from(tx, legal_entity, from).await?;
            if !crate::settlement_differences::claimed_among(tx, &[difference])
                .await?
                .is_empty()
            {
                return Ok(DifferenceHolder::InSettlement);
            }
            let statuses: Vec<String> = sqlx::query_scalar(HOLDERS_OF_DIFFERENCE)
                .bind(tenant)
                .bind(employee)
                .bind(difference.to_string())
                .fetch_all(&mut **tx)
                .await
                .map_err(query_failed("find the payslip that holds a difference"))?;
            Ok(holder_of(&statuses))
        })
    }

    fn in_settlement<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        differences: &'a [Uuid],
    ) -> CalendarFuture<'a, Vec<Uuid>> {
        Box::pin(crate::settlement_differences::claimed_among(
            tx,
            differences,
        ))
    }

    /// T-0284. Never waits and never fails a statement: a batch goes on with the next employee. The trial runs with his payslip
    /// too, unless somebody works on one right now: nothing is paid from it.
    fn attendance_changed<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        employee: Uuid,
        from: NaiveDate,
        to: Option<NaiveDate>,
    ) -> CalendarFuture<'a, ()> {
        Box::pin(mark_recalculation(tx, employee, from, to))
    }
}

/// T-0291. As a change of attendance, over every open month the facts apply to.
impl people::payroll_details::OpenPayRuns for LockedMonths {
    fn insurance_changed<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        employee: Uuid,
        from: Option<NaiveDate>,
    ) -> people::payroll_details::OpenPayRunsFuture<'a> {
        let always = NaiveDate::from_ymd_opt(1900, 1, 1).unwrap_or_default();
        Box::pin(mark_recalculation(
            tx,
            employee,
            from.unwrap_or(always),
            None,
        ))
    }

    fn locked_months<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        employee: Uuid,
        from: Option<NaiveDate>,
    ) -> people::payroll_details::LockedMonthsFuture<'a> {
        Box::pin(async move {
            let months: Vec<(Uuid, NaiveDate)> = sqlx::query_as(
                "SELECT r.id, r.period_start FROM payroll_payslips p \
                 JOIN payroll_runs r ON r.tenant_id = p.tenant_id AND r.id = p.run_id \
                 WHERE p.tenant_id = $1 AND p.employee_id = $2 AND r.status = 'LOCKED' AND NOT r.is_trial \
                   AND ($3::date IS NULL OR r.period_start >= $3) ORDER BY r.period_start, r.id",
            )
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(employee)
            .bind(from)
            .fetch_all(&mut **tx)
            .await
            .map_err(query_failed("read the locked months of a person"))?;
            let named = months.into_iter().map(|(run_id, start)| {
                people::payroll_details::GosiLockedMonth {
                    run_id,
                    month: start.format("%Y-%m").to_string(),
                }
            });
            Ok(named.collect())
        })
    }
}

/// What follows from a changed record of an employee (T-0291, q1064-10): the sheets follow the dates of his service, the open runs
/// his nationality and his birth date.
#[derive(Clone)]
pub struct RecordFollows {
    pub dates: attendance::sheet::SheetDates,
}

impl ServiceDates for RecordFollows {
    fn before_change<'a>(&'a self, tx: &'a mut TenantTx) -> DatesFuture<'a> {
        self.dates.before_change(tx)
    }

    fn changed<'a>(&'a self, tx: &'a mut TenantTx, days: ServiceDaysChanged) -> DatesFuture<'a> {
        self.dates.changed(tx, days)
    }

    fn insurance_changed<'a>(&'a self, tx: &'a mut TenantTx, employee: Uuid) -> DatesFuture<'a> {
        people::payroll_details::OpenPayRuns::insurance_changed(&LockedMonths, tx, employee, None)
    }
}

/// Marks the calculated open runs that pay `employee` in the months from that of `from` to that of `to`, and the trial runs
/// with his payslip that nobody works on. Holds his open runs until the transaction ends; 409 PAYROLL_BUSY, never waits.
pub(crate) async fn mark_recalculation(
    tx: &mut TenantTx,
    employee: Uuid,
    from: NaiveDate,
    to: Option<NaiveDate>,
) -> Result<(), AppError> {
    let month = from.with_day(1).unwrap_or(from);
    let open: Vec<Uuid> = runs_of_person(tx, false, employee, month, &[])
        .await?
        .into_iter()
        .filter(|(.., status, _, _, first, last)| {
            to.is_none_or(|to| *first <= to)
                && *last >= from
                && matches!(status.as_str(), "DRAFT" | "CALCULATED")
        })
        .map(|(id, ..)| id)
        .collect();
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let held: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM payroll_runs WHERE tenant_id = $1 AND id = ANY($2) ORDER BY id FOR UPDATE SKIP LOCKED",
    )
    .bind(tenant)
    .bind(&open)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("hold the payroll runs of a changed day"))?;
    if held.len() < open.len() {
        return Err(busy());
    }
    sqlx::query(
        "UPDATE payroll_runs SET needs_recalculation = true \
         WHERE tenant_id = $1 AND status = 'CALCULATED' AND NOT needs_recalculation \
           AND (id = ANY($2) OR id IN ( \
                SELECT r.id FROM payroll_runs r WHERE r.tenant_id = $1 AND r.is_trial \
                  AND COALESCE(r.window_to, r.period_end) >= $4 \
                  AND ($5::date IS NULL OR COALESCE(r.counted_from, r.window_from, r.period_start) <= $5) \
                  AND EXISTS (SELECT 1 FROM payroll_payslips p WHERE p.tenant_id = r.tenant_id \
                              AND p.run_id = r.id AND p.employee_id = $3) \
                FOR UPDATE OF r SKIP LOCKED))",
    )
    .bind(tenant)
    .bind(&held)
    .bind(employee)
    .bind(from)
    .bind(to)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("mark the runs of a changed day"))?;
    Ok(())
}

/// Holds every run of `legal_entity` from the month of `from` on that is not locked, until the transaction ends: none of them is calculated
/// or locked meanwhile. 409 `PAYROLL_BUSY` (field `month`) while one is being processed.
pub(crate) async fn hold_runs_from(
    tx: &mut TenantTx,
    legal_entity: Uuid,
    from: NaiveDate,
) -> Result<(), AppError> {
    sqlx::query(
        "SELECT id FROM payroll_runs WHERE tenant_id = $1 AND legal_entity_id = $2 AND period_end >= $3 \
         AND status <> 'LOCKED' FOR SHARE NOWAIT",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(legal_entity)
    .bind(from)
    .fetch_all(&mut **tx)
    .await
    .map(|_| ())
    .map_err(|error| {
        if is_lock_not_available(&error) {
            busy()
        } else {
            query_failed("hold the payroll runs of a difference")(error)
        }
    })
}

/// The status of every run whose payslip of `$2` settles the difference `$3`, or holds it back (T-0229) while the run
/// is not locked. A locked run that held it back did not take it: it waits for the next one.
const HOLDERS_OF_DIFFERENCE: &str = "SELECT r.status FROM payroll_payslips p \
     JOIN payroll_runs r ON r.tenant_id = p.tenant_id AND r.id = p.run_id \
     WHERE p.tenant_id = $1 AND p.employee_id = $2 \
       AND (EXISTS (SELECT 1 FROM jsonb_array_elements(p.facts->'attendance'->'differences') AS kept(settled) \
                    WHERE kept.settled->'difference_ids' ? $3) \
            OR (r.status <> 'LOCKED' \
                AND EXISTS (SELECT 1 FROM jsonb_array_elements(p.facts->'attendance'->'waiting') AS kept(waiting) \
                            WHERE kept.waiting->'difference'->'difference_ids' ? $3)))";

/// A locked payslip wins: then it was paid or taken.
fn holder_of(statuses: &[String]) -> DifferenceHolder {
    if statuses.iter().any(|status| status == "LOCKED") {
        DifferenceHolder::Paid
    } else if statuses.is_empty() {
        DifferenceHolder::Free
    } else {
        DifferenceHolder::InRun
    }
}

/// A run as the attendance sheet sees it. REVIEWED = sent to the approver.
fn sheet_state(status: &str) -> SheetPayRunState {
    match status {
        "DRAFT" => SheetPayRunState::Draft,
        "CALCULATED" => SheetPayRunState::Calculated,
        "REVIEWED" => SheetPayRunState::Sent,
        "APPROVED" => SheetPayRunState::Approved,
        // A status this code does not know never opens a sheet.
        _ => SheetPayRunState::Locked,
    }
}

/// [`loans::PayrollMonths`] (card T-0154; T-0164): the runs a change of a loan must respect.
///
/// T-0164 (s394-1): held `FOR UPDATE NOWAIT`. Every payroll transition (calculate, review, the approval job, lock) holds
/// its run `FOR UPDATE` for its whole transaction, so a loan change and a transition never pass each other: while the
/// change runs, the transition waits and then sees the change (it then refuses with `INPUTS_CHANGED`); while a transition
/// runs, the change is refused at once (409 `PAYROLL_BUSY`, try again). The change never waits: it may already hold the
/// loan's installment rows, which a calculation or a lock needs next, so waiting could deadlock.
impl loans::PayrollMonths for LockedMonths {
    fn hold_runs<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        employee: Uuid,
        from: NaiveDate,
        holders: &'a [Uuid],
    ) -> loans::MonthsFuture<'a, Vec<loans::PayRun>> {
        Box::pin(runs_of_loan(tx, true, employee, from, holders))
    }

    fn read_runs<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        employee: Uuid,
        from: NaiveDate,
        holders: &'a [Uuid],
    ) -> loans::MonthsFuture<'a, Vec<loans::PayRun>> {
        Box::pin(runs_of_loan(tx, false, employee, from, holders))
    }

    /// The trial runs with his payslip too, unless somebody works on one right now: nothing is paid from it.
    fn recalculate<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        employee: Uuid,
        from: NaiveDate,
        runs: &'a [loans::PayRun],
    ) -> loans::MonthsFuture<'a, ()> {
        Box::pin(async move {
            let held: Vec<Uuid> = runs.iter().map(|run| run.id).collect();
            sqlx::query(
                "UPDATE payroll_runs SET needs_recalculation = true \
                 WHERE tenant_id = $1 AND status = 'CALCULATED' AND period_start >= $3 \
                   AND (id = ANY($4) OR id IN ( \
                        SELECT r.id FROM payroll_runs r WHERE r.tenant_id = $1 AND r.is_trial AND r.period_start >= $3 \
                          AND EXISTS (SELECT 1 FROM payroll_payslips p WHERE p.tenant_id = r.tenant_id \
                                      AND p.run_id = r.id AND p.employee_id = $2) \
                        FOR UPDATE OF r SKIP LOCKED))",
            )
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(employee)
            .bind(from)
            .bind(&held)
            .execute(&mut **tx)
            .await
            .map_err(query_failed("mark the runs of a changed loan"))?;
            Ok(())
        })
    }
}

/// The runs `$4`, and the runs from the month `$3` on that pay the employee `$2`: of his legal entity and of his pay
/// group in that month, or with his payslip. Trial runs only when they are in `$4`.
macro_rules! runs_of_person {
    () => {
        concat!(
            "SELECT r.id, r.period_start, r.status, r.is_trial, r.wps_exported_at IS NOT NULL, \
               COALESCE(r.counted_from, r.window_from, r.period_start), COALESCE(r.window_to, r.period_end) FROM payroll_runs r \
               WHERE r.tenant_id = $1 \
               AND (r.id = ANY($4) OR (r.period_start >= $3 AND NOT r.is_trial AND ( \
                    EXISTS (SELECT 1 FROM payroll_payslips p WHERE p.tenant_id = r.tenant_id AND p.run_id = r.id \
                            AND p.employee_id = $2) \
                    OR (EXISTS (SELECT 1 FROM employees e WHERE e.tenant_id = r.tenant_id AND e.id = $2 \
                                AND e.legal_entity_id = r.legal_entity_id) AND",
            crate::pay_groups::run_pays!("r", "$2"),
            ")))) ORDER BY r.id"
        )
    };
}

const RUNS_OF_PERSON: &str = runs_of_person!();
/// The same, held until the transaction ends.
const HOLD_RUNS_OF_PERSON: &str = concat!(runs_of_person!(), " FOR UPDATE OF r NOWAIT");

/// A run that pays a person: (id, first day of its month, status).
pub(crate) type PersonRun = (Uuid, NaiveDate, String);

/// The runs that pay `employee` in the month starting `from` and later, never a trial run; with `hold` locked until the
/// transaction ends, as a loan change holds them (409 `month` PAYROLL_BUSY, never waits). T-0278.
pub(crate) async fn runs_paying(
    tx: &mut TenantTx,
    employee: Uuid,
    from: NaiveDate,
    hold: bool,
) -> Result<Vec<PersonRun>, AppError> {
    let rows = runs_of_person(tx, hold, employee, from, &[]).await?;
    Ok(rows
        .into_iter()
        .map(|(id, month, status, ..)| (id, month, status))
        .collect())
}

async fn runs_of_loan(
    tx: &mut TenantTx,
    hold: bool,
    employee: Uuid,
    from: NaiveDate,
    holders: &[Uuid],
) -> Result<Vec<loans::PayRun>, AppError> {
    let rows = runs_of_person(tx, hold, employee, from, holders).await?;
    Ok(rows
        .into_iter()
        .map(|(id, month, status, trial, bank_file, ..)| {
            loan_run(id, month, &status, (trial, bank_file))
        })
        .collect())
}

/// (id, first day of the month, status, trial, bank file exported, first and last day whose attendance it counts) of
/// [`RUNS_OF_PERSON`].
type RunOfPerson = (Uuid, NaiveDate, String, bool, bool, NaiveDate, NaiveDate);

async fn runs_of_person(
    tx: &mut TenantTx,
    hold: bool,
    employee: Uuid,
    from: NaiveDate,
    holders: &[Uuid],
) -> Result<Vec<RunOfPerson>, AppError> {
    let read = if hold {
        sqlx::query_as(HOLD_RUNS_OF_PERSON)
    } else {
        sqlx::query_as(RUNS_OF_PERSON)
    };
    read.bind(tx.tenant().tenant_id.as_uuid())
        .bind(employee)
        .bind(from)
        .bind(holders)
        .fetch_all(&mut **tx)
        .await
        .map_err(|error| {
            if is_lock_not_available(&error) {
                busy()
            } else {
                query_failed("read the payroll runs of a person")(error)
            }
        })
}

/// A run as a loan sees it. A status this code does not know closes the month.
fn loan_run(
    id: Uuid,
    month: NaiveDate,
    status: &str,
    (trial, bank_file): (bool, bool),
) -> loans::PayRun {
    loans::PayRun {
        id,
        month,
        open: matches!(status, "DRAFT" | "CALCULATED"),
        sent: matches!(status, "REVIEWED" | "APPROVED"),
        trial,
        bank_file,
    }
}

/// The runs that count a day of somebody's leave (T-0288: from one cut-off day to the next), with their month: those that hold a payslip of his, and those of his
/// pay group in the legal entities ($3) he belonged to on these days, also before they are calculated.
macro_rules! runs_of_leave {
    () => {
        concat!(
        "SELECT r.id, r.legal_entity_id, r.period_start, r.period_end, r.status, COALESCE(r.locked_at > now(), false) \
         FROM payroll_runs r WHERE r.tenant_id = $1 AND COALESCE(r.counted_from, r.window_from, r.period_start) <= $5 \
           AND COALESCE(r.window_to, r.period_end) >= $4 \
           AND (EXISTS (SELECT 1 FROM payroll_payslips p \
                WHERE p.tenant_id = r.tenant_id AND p.run_id = r.id AND p.employee_id = $2) \
                OR (r.legal_entity_id = ANY($3) AND",
            crate::pay_groups::run_pays!("r", "$2"),
            ")) ORDER BY r.period_start, r.id"
        )
    };
}

const RUNS_OF_LEAVE: &str = runs_of_leave!();
/// The same, held until the transaction ends.
const HOLD_RUNS_OF_LEAVE: &str = concat!(runs_of_leave!(), " FOR SHARE OF r NOWAIT");

/// [`leave::cancel::PayRuns`] (T-0221). Held with `FOR SHARE NOWAIT`, as for a loan change above: a
/// lock of the run and the cancelling of a leave in it never pass each other. A held run that was locked after this transaction
/// began is `PAYROLL_BUSY` too (q1176-1): what the transaction writes carries the time of its start, so it would look older than the
/// lock and the lists of what became known after a lock would not show it.
impl PayRuns for LockedMonths {
    fn with_days_of<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        days: LeaveDays<'a>,
        hold: bool,
    ) -> PayRunsFuture<'a> {
        type Row = (Uuid, Uuid, NaiveDate, NaiveDate, String, bool);
        Box::pin(async move {
            let read = if hold {
                sqlx::query_as(HOLD_RUNS_OF_LEAVE)
            } else {
                sqlx::query_as(RUNS_OF_LEAVE)
            };
            let rows: Vec<Row> = read
                .bind(tx.tenant().tenant_id.as_uuid())
                .bind(days.employee_id)
                .bind(days.legal_entities)
                .bind(days.from)
                .bind(days.to)
                .fetch_all(&mut **tx)
                .await
                .map_err(|error| {
                    if is_lock_not_available(&error) {
                        busy()
                    } else {
                        query_failed("read the payroll runs of a leave")(error)
                    }
                })?;
            if hold && rows.iter().any(|(.., locked_since)| *locked_since) {
                return Err(busy());
            }
            Ok(rows
                .into_iter()
                .map(
                    |(run_id, legal_entity_id, start, end, status, _)| LeavePayRun {
                        run_id,
                        legal_entity_id,
                        period_start: CivilDate::from_naive(start),
                        period_end: CivilDate::from_naive(end),
                        status: leave_state(&status),
                    },
                )
                .collect())
        })
    }
}

fn leave_state(status: &str) -> LeavePayRunStatus {
    match status {
        "DRAFT" => LeavePayRunStatus::Draft,
        "CALCULATED" => LeavePayRunStatus::Calculated,
        "REVIEWED" => LeavePayRunStatus::Reviewed,
        "APPROVED" => LeavePayRunStatus::Approved,
        // A status this code does not know never lets a paid month change.
        _ => LeavePayRunStatus::Locked,
    }
}

/// SQLSTATE 55P03 `lock_not_available`: a `NOWAIT` lock met a concurrent holder.
pub(crate) fn is_lock_not_available(error: &sqlx::Error) -> bool {
    error
        .as_database_error()
        .and_then(|db| db.code())
        .is_some_and(|code| code == "55P03")
}

/// 409 `PAYROLL_BUSY` (field `month`): a payroll run of that month is being processed right now.
pub(crate) fn busy() -> AppError {
    conflict(
        "A payroll run of this month is being processed right now; try again in a moment.",
        "month",
        loans::PAYROLL_BUSY,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sheet_is_closed_once_the_run_was_sent() {
        for (status, closed) in [
            ("DRAFT", false),
            ("CALCULATED", false),
            ("REVIEWED", true),
            ("APPROVED", true),
            ("LOCKED", true),
            ("SOMETHING_NEW", true),
        ] {
            assert_eq!(sheet_state(status).closed(), closed, "{status}");
        }
    }

    #[test]
    fn a_locked_payslip_wins_over_an_open_one() {
        let of = |statuses: &[&str]| {
            let owned: Vec<String> = statuses.iter().map(|s| (*s).to_owned()).collect();
            holder_of(&owned)
        };
        assert_eq!(of(&[]), DifferenceHolder::Free);
        assert_eq!(of(&["CALCULATED"]), DifferenceHolder::InRun);
        assert_eq!(of(&["REVIEWED", "APPROVED"]), DifferenceHolder::InRun);
        assert_eq!(of(&["CALCULATED", "LOCKED"]), DifferenceHolder::Paid);
    }

    #[test]
    fn a_leave_sees_an_unknown_run_state_as_locked() {
        for status in ["LOCKED", "SOMETHING_NEW"] {
            assert_eq!(leave_state(status), LeavePayRunStatus::Locked, "{status}");
        }
        assert_eq!(leave_state("APPROVED"), LeavePayRunStatus::Approved);
    }

    #[test]
    fn only_a_run_that_was_never_sent_is_open_for_a_loan() {
        for (status, open, sent) in [
            ("DRAFT", true, false),
            ("CALCULATED", true, false),
            ("REVIEWED", false, true),
            ("APPROVED", false, true),
            ("LOCKED", false, false),
            ("SKIPPED", false, false),
            ("SOMETHING_NEW", false, false),
        ] {
            let run = loan_run(Uuid::nil(), NaiveDate::MIN, status, (false, false));
            assert_eq!((run.open, run.sent), (open, sent), "{status}");
        }
        let error = busy();
        assert_eq!(error.code, kernel::ErrorCode::Conflict);
        assert_eq!(error.details[0].code, "PAYROLL_BUSY");
    }
}
