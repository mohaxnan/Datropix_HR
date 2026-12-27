//! Who is still due over all months, in one list (card T-0231). The payments of one run are in
//! [`crate::payments`]; this reads the same rows of every locked run that is tracked and writes nothing.
//!
//! A row is here while its payslip has no open place in `payroll_salary_places` (nobody recorded a payment), or the
//! employee says that nothing arrived. A place in any other state is not due. A salary that HR put with a later one
//! (CARRIED, T-0150 slice 3) is a row of its own with the month of that later salary, and never in the sum `due`.

use std::collections::{HashMap, HashSet};

use access::Caller;
use attendance::compute::local_date;
use chrono::{DateTime, NaiveDate, Utc};
use kernel::{AppError, Money, PageInfo, PageRequest, Timestamp};
use serde::{Deserialize, Serialize};
use sqlx::Row;
use uuid::Uuid;

use crate::open_differences::{month_filter, month_text};
use crate::payslips::PayslipEmployee;
use crate::{Payroll, RUN_READ, invalid, query_failed};

/// The most characters somebody may search for.
const MAX_SEARCH: usize = 100;
/// The state of a salary place that the employee says did not arrive.
const NOT_RECEIVED: &str = "NOT_RECEIVED";

/// Why a salary is in the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OpenSalaryStatus {
    /// Not paid yet.
    Due,
    /// Recorded as paid, but the employee says that nothing arrived.
    NotReceived,
    /// HR put it with a later salary (T-0150 slice 3): not paid yet, and not in the sum `due`.
    Carried,
}

/// The net pay of one locked payslip that the employee does not have yet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct OpenSalary {
    pub payslip_id: Uuid,
    /// The payment is recorded on the payments page of this run.
    pub run_id: Uuid,
    pub legal_entity_id: Uuid,
    /// `YYYY-MM`.
    pub month: String,
    pub employee: PayslipEmployee,
    /// The whole net pay.
    pub amount: Money,
    pub status: OpenSalaryStatus,
    /// CARRIED only: `YYYY-MM`, it goes with the salary of this month: the run it was tied to when that run was sent,
    /// else the next run of the employee's pay group that was not sent yet. Null otherwise, and when no such run exists yet.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub with_month: Option<String>,
    /// DUE: since the lock, or since the last payment was undone. NOT_RECEIVED: since he said so. CARRIED: since the
    /// last step of its payment history.
    pub since: Timestamp,
    /// Whole days from `since` to today in Saudi Arabia.
    pub days_waiting: i64,
    /// The caller's own salary: somebody else records it.
    pub is_own: bool,
}

/// Salaries and their sum. Somebody who is due for two months counts twice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct OpenSalarySum {
    pub salaries: i64,
    pub amount: Money,
}

impl OpenSalarySum {
    fn of(rows: &[Due], status: OpenSalaryStatus) -> Self {
        let amounts = rows.iter().filter(|row| row.status == status);
        let (salaries, amount) = amounts.fold((0, 0), |(n, sum), row| (n + 1, sum + row.amount));
        OpenSalarySum {
            salaries,
            amount: Money::from_halalas(amount),
        }
    }
}

/// A page of the salaries that are still due. The sums are of everything that matches the filter, on every page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct OpenSalaryPage {
    pub due: OpenSalarySum,
    pub not_received: OpenSalarySum,
    /// Salaries that go with a later one; never counted in `due`.
    pub carried: OpenSalarySum,
    /// Different employees.
    pub people: i64,
    /// The oldest month first, then by employee code.
    pub items: Vec<OpenSalary>,
    pub page: PageInfo,
}

/// Which salaries to list.
#[derive(Debug, Clone, Default)]
pub struct OpenSalaryFilter {
    pub legal_entity_id: Option<Uuid>,
    /// `YYYY-MM`.
    pub month: Option<String>,
    pub status: Option<OpenSalaryStatus>,
    /// Waiting at least this many days.
    pub min_days: Option<u32>,
    /// A part of the name or of the employee number.
    pub q: Option<String>,
}

/// A row before its person is known.
struct Due {
    /// The order of the list, and the cursor.
    key: String,
    payslip_id: Uuid,
    run_id: Uuid,
    entity: Uuid,
    month: NaiveDate,
    employee: Uuid,
    amount: i64,
    status: OpenSalaryStatus,
    with_month: Option<NaiveDate>,
    since: DateTime<Utc>,
    days: i64,
}

fn to_due(row: &sqlx::postgres::PgRow, today: NaiveDate) -> Result<Due, sqlx::Error> {
    let month: NaiveDate = row.try_get("period_start")?;
    let code: String = row.try_get("employee_code")?;
    let payslip_id: Uuid = row.try_get("id")?;
    let state: Option<String> = row.try_get("state")?;
    let since: DateTime<Utc> = row.try_get("since")?;
    Ok(Due {
        key: key_of(month, &code, payslip_id),
        payslip_id,
        run_id: row.try_get("run_id")?,
        entity: row.try_get("legal_entity_id")?,
        month,
        employee: row.try_get("employee_id")?,
        amount: row.try_get("net_amount")?,
        status: match state.as_deref() {
            None => OpenSalaryStatus::Due,
            Some(NOT_RECEIVED) => OpenSalaryStatus::NotReceived,
            // The query reads no other state.
            Some(_) => OpenSalaryStatus::Carried,
        },
        with_month: row.try_get("with_month")?,
        since,
        days: (today - local_date(since)).num_days().max(0),
    })
}

/// Month, then employee code, then payslip. A code may hold any letter and a cursor may not, so its bytes are
/// written in hex; `-` sorts before every digit, so E1 comes before E10.
fn key_of(month: NaiveDate, code: &str, payslip: Uuid) -> String {
    let code: Vec<String> = code.bytes().map(|byte| format!("{byte:02x}")).collect();
    format!("{month}-{}-{payslip}", code.concat())
}

/// Needs `payroll.run.read`, like the payments of one run. Months locked before payments were recorded are not in it.
pub async fn list(
    module: &Payroll,
    caller: &Caller<'_>,
    filter: &OpenSalaryFilter,
    page: &PageRequest,
) -> Result<OpenSalaryPage, AppError> {
    let month = month_filter("month", filter.month.as_deref())?;
    let needle = needle(filter.q.as_deref())?;
    let after = page.cursor.as_deref();
    let starts_with_a_day = |key: &str| {
        key.get(..10)
            .is_some_and(|day| day.parse::<NaiveDate>().is_ok())
    };
    if after.is_some_and(|key| !starts_with_a_day(key)) {
        return Err(invalid("cursor", "INVALID_VALUE"));
    }
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RUN_READ).await?;
    // A carried salary goes with the run it was tied to, else with the next run that pays the employee (the run of his
    // own pay group, q852-1) and was not sent (`carry::going_with`); none of either: no month yet.
    let rows = sqlx::query(concat!(
        "SELECT p.id, p.run_id, r.legal_entity_id, r.period_start, p.employee_id, p.employee_code, p.net_amount, \
                s.state, \
                CASE WHEN s.state = 'CARRIED' THEN COALESCE(h.period_start, \
                    (SELECT min(m.period_start) FROM payroll_runs m WHERE m.tenant_id = r.tenant_id \
                       AND m.legal_entity_id = r.legal_entity_id AND m.period_start > r.period_start \
                       AND m.status IN ('DRAFT', 'CALCULATED') AND",
        crate::pay_groups::run_pays!("m", "p.employee_id"),
        ")) END AS with_month, \
                COALESCE((SELECT max(e.at) FROM payroll_payment_events e \
                           WHERE e.tenant_id = p.tenant_id AND e.run_id = p.run_id AND e.employee_id = p.employee_id \
                             AND (s.id IS NULL OR s.state = 'CARRIED' OR e.kind = 'NOT_RECEIVED')), r.locked_at) AS since \
         FROM payroll_runs r \
         JOIN payroll_payslips p ON p.tenant_id = r.tenant_id AND p.run_id = r.id \
         LEFT JOIN payroll_salary_places s ON s.tenant_id = p.tenant_id AND s.run_id = p.run_id \
                AND s.employee_id = p.employee_id AND s.closed_at IS NULL \
         LEFT JOIN payroll_runs h ON h.tenant_id = s.tenant_id AND h.id = s.home_run_id \
         WHERE r.tenant_id = $1 AND r.status = 'LOCKED' AND r.payments_tracked AND p.net_amount > 0 \
           AND (s.id IS NULL OR s.state IN ('NOT_RECEIVED', 'CARRIED')) \
           AND ($2::uuid IS NULL OR r.legal_entity_id = $2) AND ($3::date IS NULL OR r.period_start = $3)"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(filter.legal_entity_id)
    .bind(month)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list salaries that are still due"))?;
    let today = module.today();
    let mut rows = rows
        .iter()
        .map(|row| to_due(row, today))
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode salaries that are still due"))?;
    rows.retain(|row| {
        filter.status.is_none_or(|status| row.status == status)
            && filter
                .min_days
                .is_none_or(|days| row.days >= i64::from(days))
    });
    rows.sort_by(|a, b| a.key.cmp(&b.key));

    let people: HashSet<Uuid> = rows.iter().map(|row| row.employee).collect();
    let people: Vec<Uuid> = people.into_iter().collect();
    let mut facts: HashMap<Uuid, PayslipEmployee> = people::payroll::row_facts(&mut tx, &people)
        .await?
        .into_iter()
        .map(|facts| (facts.employee_id, PayslipEmployee::from(facts)))
        .collect();
    let me = caller.principal.membership_id;
    let own = people::directory::employee_of_membership(&mut tx, me).await?;
    tx.commit().await?;

    facts.retain(|_, him| {
        matches(
            needle.as_deref(),
            [&him.employee_code, &him.full_name_ar, &him.full_name_en],
        )
    });
    rows.retain(|row| facts.contains_key(&row.employee));
    let due = OpenSalarySum::of(&rows, OpenSalaryStatus::Due);
    let not_received = OpenSalarySum::of(&rows, OpenSalaryStatus::NotReceived);
    let carried = OpenSalarySum::of(&rows, OpenSalaryStatus::Carried);
    if let Some(after) = after {
        rows.retain(|row| row.key.as_str() > after);
    }
    let limit = usize::try_from(page.limit).unwrap_or(usize::MAX);
    let more = rows.len() > limit;
    rows.truncate(limit);
    let page = match (more, rows.last()) {
        (true, Some(last)) => PageInfo::more(last.key.clone()).map_err(|_| AppError::internal())?,
        _ => PageInfo::last(),
    };
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let employee = facts.get(&row.employee).cloned();
        items.push(OpenSalary {
            payslip_id: row.payslip_id,
            run_id: row.run_id,
            legal_entity_id: row.entity,
            month: month_text(row.month),
            employee: employee.ok_or_else(AppError::internal)?,
            amount: Money::from_halalas(row.amount),
            status: row.status,
            with_month: row.with_month.map(month_text),
            since: Timestamp::from_datetime(row.since),
            days_waiting: row.days,
            is_own: own == Some(row.employee),
        });
    }
    Ok(OpenSalaryPage {
        due,
        not_received,
        carried,
        people: i64::try_from(facts.len()).unwrap_or(i64::MAX),
        items,
        page,
    })
}

/// A search text as [`matches`] wants it; None when nothing is searched.
pub(crate) fn needle(q: Option<&str>) -> Result<Option<String>, AppError> {
    let text = q.map(str::trim).filter(|text| !text.is_empty());
    if text.is_some_and(|text| text.chars().count() > MAX_SEARCH) {
        return Err(invalid("q", "TOO_LONG"));
    }
    Ok(text.map(str::to_lowercase))
}

/// One of `texts` contains `needle`, in any case.
pub(crate) fn matches(needle: Option<&str>, texts: [&str; 3]) -> bool {
    needle.is_none_or(|needle| {
        texts
            .iter()
            .any(|text| text.to_lowercase().contains(needle))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_orders_by_month_and_code_and_is_a_cursor() {
        let day = |month| NaiveDate::from_ymd_opt(2026, month, 1).unwrap();
        let id = Uuid::from_u128(9);
        let keys = [
            key_of(day(9), "E9", id),
            key_of(day(10), "E1", id),
            key_of(day(10), "E10", id),
            key_of(day(10), "ر-2/ب", id),
        ];
        assert!(keys.is_sorted(), "{keys:?}");
        for key in keys {
            assert!(PageInfo::more(key).is_ok());
        }
    }

    #[test]
    fn a_search_finds_parts_in_any_case() {
        let found = |q| {
            let texts = ["EMP-0018", "سارة", "Sara"];
            matches(needle(Some(q)).unwrap().as_deref(), texts)
        };
        assert!(found("0018") && found(" sar ") && found("سار") && found("  "));
        assert!(!found("0019"));
        assert!(needle(Some(&"س".repeat(MAX_SEARCH))).is_ok());
        assert!(needle(Some(&"س".repeat(MAX_SEARCH + 1))).is_err());
    }
}
