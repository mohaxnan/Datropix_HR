//! [`attendance::PayrollLocks`] (card T-0144 D4): a schedule change never reaches a day inside a
//! LOCKED payroll run of the employee's legal entity. Read in the caller's tenant transaction.

use attendance::{CalendarFuture, PayrollLocks};
use chrono::NaiveDate;
use db::TenantTx;
use kernel::AppError;
use uuid::Uuid;

use crate::{conflict, query_failed};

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
                 AND legal_entity_id = ANY($2) AND period_start <= $4 AND period_end >= $3)",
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
}

/// [`loans::PayrollMonths`] (card T-0154; T-0164): a loan schedule change never puts an installment
/// into a CLOSED payroll month of the employee's legal entity: its run is APPROVED or LOCKED.
///
/// T-0164 (s394-1): the run rows of that month are read `FOR SHARE NOWAIT`. Every payroll
/// transition (calculate, review, the approval job, lock) holds its run `FOR UPDATE` for its whole
/// transaction, so a loan change and a transition never pass each other: while the change runs,
/// the transition waits and then sees the change (a lock then refuses with `LOANS_CHANGED`); while
/// a transition runs, the change is refused at once (409 `PAYROLL_BUSY`, try again). The change
/// never waits: it already holds the loan's installment rows, which a calculation or a lock needs
/// next, so waiting could deadlock.
impl loans::PayrollMonths for LockedMonths {
    fn locked<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        legal_entity_id: Uuid,
        month: NaiveDate,
    ) -> loans::MonthsFuture<'a> {
        Box::pin(async move {
            let statuses: Vec<String> = sqlx::query_scalar(
                "SELECT status FROM payroll_runs WHERE tenant_id = $1 \
                 AND legal_entity_id = $2 AND period_start <= $3 AND period_end >= $3 FOR SHARE NOWAIT",
            )
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(legal_entity_id)
            .bind(month)
            .fetch_all(&mut **tx)
            .await
            .map_err(|error| {
                if is_lock_not_available(&error) {
                    busy()
                } else {
                    query_failed("read closed payroll month")(error)
                }
            })?;
            Ok(statuses.iter().any(|status| closed(status)))
        })
    }
}

/// SQLSTATE 55P03 `lock_not_available`: a `NOWAIT` lock met a concurrent holder.
fn is_lock_not_available(error: &sqlx::Error) -> bool {
    error
        .as_database_error()
        .and_then(|db| db.code())
        .is_some_and(|code| code == "55P03")
}

/// An APPROVED run counts as closed for loan changes, like a LOCKED one (T-0164).
fn closed(status: &str) -> bool {
    matches!(status, "APPROVED" | "LOCKED")
}

/// 409 `PAYROLL_BUSY` (field `month`): a payroll run of that month is being processed right now.
fn busy() -> AppError {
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
    fn approved_and_locked_runs_close_the_month() {
        assert!(closed("APPROVED"));
        assert!(closed("LOCKED"));
        for open in ["DRAFT", "CALCULATED", "REVIEWED"] {
            assert!(!closed(open), "{open}");
        }
        let error = busy();
        assert_eq!(error.code, kernel::ErrorCode::Conflict);
        assert_eq!(error.details[0].code, "PAYROLL_BUSY");
    }
}
