//! A changed hire date or end of service on a confirmed month (T-0149, q415-3): implements the port
//! of the people module, in the transaction that changes the date.

use std::sync::Arc;

use chrono::NaiveDate;
use db::TenantTx;
use people::service_dates::{DatesFuture, ServiceDates, ServiceDaysChanged};

use super::reconcile::{self, FactDays, fact_changed};
use super::{SheetDifferenceCause, last_day};
use crate::{AbsenceCalendar, PayrollLocks, query_failed};

/// The confirmed sheets follow the dates of service.
#[derive(Clone)]
pub struct SheetDates {
    pub calendar: Arc<dyn AbsenceCalendar>,
    pub payroll_locks: Arc<dyn PayrollLocks>,
}

impl ServiceDates for SheetDates {
    fn before_change<'a>(&'a self, tx: &'a mut TenantTx) -> DatesFuture<'a> {
        Box::pin(reconcile::share_company(tx))
    }

    fn changed<'a>(&'a self, tx: &'a mut TenantTx, days: ServiceDaysChanged) -> DatesFuture<'a> {
        Box::pin(async move {
            // Only confirmed months can have a day to judge again.
            let (first, last): (Option<NaiveDate>, Option<NaiveDate>) = sqlx::query_as(
                "SELECT min(month), max(month) FROM time_sheets \
                 WHERE tenant_id = $1 AND current_version_id IS NOT NULL",
            )
            .bind(tx.tenant().tenant_id.as_uuid())
            .fetch_one(&mut **tx)
            .await
            .map_err(query_failed("find the confirmed months"))?;
            let (Some(first), Some(last)) = (first, last.map(last_day)) else {
                return Ok(());
            };
            let fact = FactDays {
                employee_id: days.employee_id,
                from: days.from.max(first),
                to: days.to.map_or(last, |to| to.min(last)),
            };
            let ports = (self.calendar.as_ref(), self.payroll_locks.as_ref());
            fact_changed(ports, tx, &[fact], SheetDifferenceCause::Employment).await
        })
    }
}
