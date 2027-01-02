//! Which pay group pays an employee in each month, and in which run he is (T-0280): the search by employee on the page of all
//! months.
//!
//! A month with a payslip is that of the run that holds it, whatever his placement says today; any other month follows the
//! placements, by the rule of [`crate::pay_groups::groups_of_people`]. Nothing is calculated.

use std::collections::{BTreeMap, HashMap};

use access::Caller;
use chrono::{Datelike, NaiveDate};
use db::TenantTx;
use kernel::{AppError, EmployeeRef};
use serde::Serialize;
use uuid::Uuid;

use crate::group_rights::{GroupRight, groups_with};
use crate::pay_group_members::{NextMonths, knows_leavers};
use crate::pay_groups::{PayGroup, month_of};
use crate::runs::RunStatus;
use crate::{Payroll, invalid, query_failed};

/// The most months of one answer.
pub const MAX_MONTHS: i32 = 24;

/// One month of an employee.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayrollEmployeeMonth {
    /// `YYYY-MM`.
    pub month: String,
    pub pay_group_id: Uuid,
    pub legal_entity_id: Uuid,
    pub name_ar: String,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub name_en: Option<String>,
    pub is_default: bool,
    /// The run of the group in this month; null when there is none.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub run_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub run_status: Option<RunStatus>,
    /// That run is a trial run.
    pub is_trial: bool,
    /// He has a payslip in that run. False also before its first calculation, and when he came after it. A payslip alone does not
    /// say that he is paid: see `left_out`.
    pub has_payslip: bool,
    /// The last calculation of that run left him out (`/v1/payroll/runs/{run_id}/exclusions`): he has a payslip there, and the run
    /// pays him nothing. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub left_out: bool,
}

/// The months of an employee.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PayrollEmployeeMonths {
    pub employee: EmployeeRef,
    /// The months of the range in which somebody pays him, oldest first. Who may not know of leavers is told nothing after the month
    /// the group runs next, as in the overview of a month.
    pub items: Vec<PayrollEmployeeMonth>,
}

/// A run in the range.
struct Run {
    id: Uuid,
    group: Uuid,
    month: NaiveDate,
    status: RunStatus,
    trial: bool,
    /// The employee has a payslip in it.
    his: bool,
    /// It pays him nothing ([`crate::exclusions`]).
    left_out: bool,
}

/// Needs `payroll.run.read` for the whole company; a payroll manager of a group sees the months that his groups pay, and 404 when
/// there are none. `from` and `to`: `YYYY-MM`, both included; 400 INVALID_FORMAT, `to` BEFORE_FROM, TOO_LONG (more than
/// [`MAX_MONTHS`]). 404 unknown employee, also of another company.
pub async fn of_employee(
    module: &Payroll,
    caller: &Caller<'_>,
    employee_id: Uuid,
    (from, to): (&str, &str),
) -> Result<PayrollEmployeeMonths, AppError> {
    let (from, to) = range(from, to)?;
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let seen = groups_with(&mut tx, caller, GroupRight::View).await?;
    let employee = people::insights::employee_refs(&mut tx, &[employee_id])
        .await?
        .pop()
        .ok_or_else(AppError::not_found)?;
    let groups = crate::pay_groups::all(&mut tx, None).await?;
    let employed = people::payroll::months_employed(&mut tx, employee_id, from, to).await?;
    let placed = placements(&mut tx, employee_id, to).await?;
    let runs = runs_between(&mut tx, employee_id, from, to).await?;
    let group_ids: Vec<Uuid> = groups.iter().map(|group| group.id).collect();
    let told_to = if knows_leavers(&mut tx, caller).await? {
        None
    } else {
        Some(NextMonths::of(&mut tx, &group_ids, module.today()).await?)
    };
    // A default group may have been made just now.
    tx.commit().await?;

    let by_id: HashMap<Uuid, &PayGroup> = groups.iter().map(|group| (group.id, group)).collect();
    let items: Vec<PayrollEmployeeMonth> = paid_by(&groups, &employed, &placed, &runs)
        .into_iter()
        .filter(|(_, group)| seen.as_ref().is_none_or(|seen| seen.contains(group)))
        .filter(|(month, group)| {
            told_to
                .as_ref()
                .is_none_or(|next| *month <= next.month(*group))
        })
        .filter_map(|(month, group)| {
            let group = by_id.get(&group)?;
            let run = runs
                .iter()
                .find(|run| run.group == group.id && run.month == month);
            Some(PayrollEmployeeMonth {
                month: month_of(month),
                pay_group_id: group.id,
                legal_entity_id: group.legal_entity_id,
                name_ar: group.name_ar.clone(),
                name_en: group.name_en.clone(),
                is_default: group.is_default,
                run_id: run.map(|run| run.id),
                run_status: run.map(|run| run.status),
                is_trial: run.is_some_and(|run| run.trial),
                has_payslip: run.is_some_and(|run| run.his),
                left_out: run.is_some_and(|run| run.left_out),
            })
        })
        .collect();
    if items.is_empty() && seen.is_some() {
        return Err(AppError::not_found());
    }
    Ok(PayrollEmployeeMonths { employee, items })
}

/// The first days of the first and the last month.
fn range(from: &str, to: &str) -> Result<(NaiveDate, NaiveDate), AppError> {
    let first = |field: &str, month: &str| {
        attendance::report::parse_month(month)
            .map(|(first, _)| first)
            .ok_or_else(|| invalid(field, "INVALID_FORMAT"))
    };
    let (from, to) = (first("from", from)?, first("to", to)?);
    if to < from {
        return Err(invalid("to", "BEFORE_FROM"));
    }
    let number = |day: NaiveDate| day.year() * 12 + day.month0() as i32;
    if number(to) - number(from) >= MAX_MONTHS {
        return Err(invalid("to", "TOO_LONG"));
    }
    Ok((from, to))
}

/// The group of each month, oldest first: that of his payslip, a live run before a trial, else the one that pays him then.
fn paid_by(
    groups: &[PayGroup],
    employed: &[(NaiveDate, Uuid)],
    placed: &[(NaiveDate, Uuid, Uuid)],
    runs: &[Run],
) -> BTreeMap<NaiveDate, Uuid> {
    let mut of: BTreeMap<NaiveDate, Uuid> = BTreeMap::new();
    for (month, entity) in employed {
        let last = placed.iter().rfind(|(from, _, _)| from <= month);
        let group = match last {
            Some((_, of, group)) if of == entity => Some(*group),
            _ => groups
                .iter()
                .find(|group| group.is_default && group.legal_entity_id == *entity)
                .map(|group| group.id),
        };
        of.extend(group.map(|group| (*month, group)));
    }
    let mut his: Vec<&Run> = runs.iter().filter(|run| run.his).collect();
    // The last one stays.
    his.sort_by_key(|run| !run.trial);
    of.extend(his.into_iter().map(|run| (run.month, run.group)));
    of
}

/// (from month, legal entity, group) of his placements up to `to`, oldest first.
async fn placements(
    tx: &mut TenantTx,
    employee: Uuid,
    to: NaiveDate,
) -> Result<Vec<(NaiveDate, Uuid, Uuid)>, AppError> {
    sqlx::query_as(
        "SELECT from_month, legal_entity_id, pay_group_id FROM payroll_pay_group_members \
         WHERE tenant_id = $1 AND employee_id = $2 AND from_month <= $3 ORDER BY from_month",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee)
    .bind(to)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the placements of an employee"))
}

/// Every run of the company whose month starts in the range.
async fn runs_between(
    tx: &mut TenantTx,
    employee: Uuid,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<Run>, AppError> {
    let rows: Vec<(Uuid, Uuid, NaiveDate, String, bool, bool, bool)> = sqlx::query_as(
        "SELECT r.id, r.pay_group_id, r.period_start, r.status, r.is_trial, \
                EXISTS (SELECT 1 FROM payroll_payslips p WHERE p.tenant_id = r.tenant_id AND p.run_id = r.id \
                          AND p.employee_id = $2), \
                EXISTS (SELECT 1 FROM payroll_run_exclusions x WHERE x.tenant_id = r.tenant_id AND x.run_id = r.id \
                          AND x.employee_id = $2) \
         FROM payroll_runs r WHERE r.tenant_id = $1 AND r.period_start BETWEEN $3 AND $4",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee)
    .bind(from)
    .bind(to)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read the runs of some months"))?;
    rows.into_iter()
        .map(|(id, group, month, status, trial, his, left_out)| {
            Ok(Run {
                id,
                group,
                month,
                status: RunStatus::from_db(&status).ok_or_else(AppError::internal)?,
                trial,
                his,
                left_out,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn month(number: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2027, number, 1).unwrap()
    }

    #[test]
    fn a_range_has_at_most_two_years() {
        assert_eq!(
            range("2026-01", "2027-12").unwrap().1,
            NaiveDate::from_ymd_opt(2027, 12, 1).unwrap()
        );
        for (from, to, field, code) in [
            ("2026-01", "2028-01", "to", "TOO_LONG"),
            ("2026-02", "2026-01", "to", "BEFORE_FROM"),
            ("2026-13", "2026-01", "from", "INVALID_FORMAT"),
            ("2026-01", "x", "to", "INVALID_FORMAT"),
        ] {
            let error = range(from, to).unwrap_err();
            let detail = &error.details[0];
            assert_eq!((detail.field.as_str(), detail.code.as_str()), (field, code));
        }
    }

    #[test]
    fn a_payslip_says_more_than_a_placement_and_a_live_run_more_than_a_trial() {
        let (branch, live, trial) = (Uuid::from_u128(1), Uuid::from_u128(2), Uuid::from_u128(3));
        let entity = Uuid::from_u128(9);
        let run = |group, number, trial| Run {
            id: Uuid::nil(),
            group,
            month: month(number),
            status: RunStatus::Locked,
            trial,
            his: true,
            left_out: false,
        };
        let employed: Vec<(NaiveDate, Uuid)> = (1..=3).map(|n| (month(n), entity)).collect();
        // Placed in another legal entity from March on: he is in the default group of his own, and there is none here.
        let placed = [
            (month(1), entity, branch),
            (month(3), Uuid::from_u128(8), trial),
        ];
        let runs = [run(live, 2, false), run(trial, 2, true)];
        let found = paid_by(&[], &employed, &placed, &runs);
        assert_eq!(
            found.into_iter().collect::<Vec<_>>(),
            [(month(1), branch), (month(2), live)]
        );
    }
}
