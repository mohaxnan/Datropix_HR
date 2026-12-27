//! The live sections of the Today board (card T-0119). Every service needs `today.board.read` and
//! shows only employees in the caller's scope; "this week" is the company week (setting
//! `work.week_start`) that contains today (Saudi time). Lists are capped at
//! `people::insights::MAX_ROWS` rows.

use std::collections::{BTreeMap, BTreeSet};

use access::Caller;
use chrono::{Days, NaiveDate};
use db::TenantTx;
use kernel::{AppError, CivilDate};
use leave::absences::Absence;
use people::documents::{DocumentType, ExpiringDocument};
use people::insights::{ContractDate, ContractDateKind, EmployeeRef, EmployeeScope, PersonDate};
use serde::Serialize;
use uuid::Uuid;

use crate::{Today, invalid, week_of};

/// Default and largest window of the document and contract lists.
pub const DEFAULT_WINDOW_DAYS: u32 = 90;
pub const MAX_WINDOW_DAYS: u32 = 365;
/// The probation window of the summary.
pub const PROBATION_WINDOW_DAYS: i32 = 30;

/// Documents per type (expired + expiring within 90 days).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct DocumentTypeCount {
    pub document_type: DocumentType,
    pub count: i64,
}

/// Expiring identity documents by window. The windows are cumulative and exclude expired ones.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct DocumentCounts {
    pub expired: i64,
    pub within_30_days: i64,
    pub within_60_days: i64,
    pub within_90_days: i64,
    pub by_type: Vec<DocumentTypeCount>,
}

/// Requests waiting for the caller (his approvals inbox) and how many are overdue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ApprovalCounts {
    pub pending_for_me: i64,
    pub overdue_for_me: i64,
}

/// The board's counters.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TodaySummary {
    pub as_of: CivilDate,
    pub week_start: CivilDate,
    pub week_end: CivilDate,
    pub documents: DocumentCounts,
    /// Fixed-term contracts (latest contract) ending within 90 days.
    pub contracts_ending_90_days: i64,
    /// Probation periods ending within 30 days.
    pub probation_ending_30_days: i64,
    pub approvals: ApprovalCounts,
    /// Employees on approved leave today.
    pub on_leave_today: i64,
    /// Employees on approved leave on at least one day of this week.
    pub on_leave_this_week: i64,
    pub new_hires_this_week: i64,
    /// Null when the company has not enabled birthdays (setting `today.show_birthdays`).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub birthdays_this_week: Option<i64>,
    /// The caller's unread notifications: the bell's number (T-0140).
    pub unread_alerts: i64,
    /// ACTIVE employees in scope.
    pub headcount: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ExpiringDocumentList {
    pub items: Vec<ExpiringDocument>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ContractDateList {
    pub items: Vec<ContractDate>,
}

/// An employee on approved leave.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AbsenceItem {
    pub employee: EmployeeRef,
    pub leave_request_id: Uuid,
    pub leave_type_code: String,
    pub start_date: CivilDate,
    pub end_date: CivilDate,
}

/// Who is away today and this week.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Absences {
    pub as_of: CivilDate,
    pub week_start: CivilDate,
    pub week_end: CivilDate,
    /// Leave that covers today.
    pub today: Vec<AbsenceItem>,
    /// Leave that covers at least one day of this week (today's included).
    pub this_week: Vec<AbsenceItem>,
}

/// New hires and birthdays of this week.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PeopleEvents {
    pub week_start: CivilDate,
    pub week_end: CivilDate,
    /// Employees whose hire date is in this week.
    pub new_hires: Vec<PersonDate>,
    /// Whether the company shows birthdays (setting `today.show_birthdays`).
    pub birthdays_enabled: bool,
    /// Birthdays this week (date = this year's birthday); empty when not enabled.
    pub birthdays: Vec<PersonDate>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LegalEntityHeadcount {
    pub legal_entity_id: Uuid,
    pub name_ar: String,
    pub name_en: String,
    pub count: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct OrgUnitHeadcount {
    /// Null: employees without an org unit.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub org_unit_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub name_ar: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub name_en: Option<String>,
    pub count: i64,
}

/// ACTIVE employees in scope, largest groups first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Headcount {
    pub total: i64,
    pub by_legal_entity: Vec<LegalEntityHeadcount>,
    pub by_org_unit: Vec<OrgUnitHeadcount>,
}

/// Needs `today.board.read`.
pub async fn summary(today: &Today, caller: &Caller<'_>) -> Result<TodaySummary, AppError> {
    let now = today.now();
    let day = today.today();
    let (mut tx, scope) = today.open(caller).await?;
    let settings = tenancy::current_settings(&mut tx).await?;
    let (week_start, week_end) = week_of(day, settings.week_start);

    let documents = people::insights::expiring_documents(
        &mut tx,
        &scope,
        day,
        i32::try_from(DEFAULT_WINDOW_DAYS).unwrap_or(90),
        None,
    )
    .await?;
    let within = |days: i32| {
        i64::try_from(
            documents
                .iter()
                .filter(|d| (0..=days).contains(&d.days_left))
                .count(),
        )
        .unwrap_or(i64::MAX)
    };
    let mut by_type: BTreeMap<&'static str, (DocumentType, i64)> = BTreeMap::new();
    for document in &documents {
        by_type
            .entry(document.document_type.db_value())
            .or_insert((document.document_type, 0))
            .1 += 1;
    }
    let document_counts = DocumentCounts {
        expired: count(documents.iter().filter(|d| d.days_left < 0)),
        within_30_days: within(30),
        within_60_days: within(60),
        within_90_days: within(90),
        by_type: by_type
            .into_values()
            .map(|(document_type, count)| DocumentTypeCount {
                document_type,
                count,
            })
            .collect(),
    };

    let contracts =
        people::insights::contract_dates(&mut tx, &scope, day, day, add_days(day, 90)).await?;
    let contracts_ending = count(
        contracts
            .iter()
            .filter(|c| c.kind == ContractDateKind::ContractEnd),
    );
    let probation_ending = count(contracts.iter().filter(|c| {
        c.kind == ContractDateKind::ProbationEnd && c.days_left <= PROBATION_WINDOW_DAYS
    }));

    let waiting =
        approvals::requests::waiting_counts(&mut tx, caller.principal.membership_id, now).await?;
    let absences = leave::absences::overlapping(&mut tx, scope.ids(), week_start, week_end).await?;
    let on_leave_today = distinct_employees(absences.iter().filter(|a| covers(a, day)));
    let on_leave_this_week = distinct_employees(absences.iter());
    let new_hires = people::insights::new_hires(&mut tx, &scope, week_start, week_end).await?;
    let birthdays = if settings.show_birthdays {
        Some(count(
            people::insights::birthdays(&mut tx, &scope, week_start, week_end)
                .await?
                .iter(),
        ))
    } else {
        None
    };
    // T-0140 (UAT L8): the bell is the one source of alerts; the board shows its number.
    let unread_alerts = alerts::inbox::unread_of(&mut tx, caller.principal.membership_id).await?;
    let headcount = people::insights::headcount(&mut tx, &scope).await?.total;
    tx.commit().await?;

    Ok(TodaySummary {
        as_of: CivilDate::from_naive(day),
        week_start: CivilDate::from_naive(week_start),
        week_end: CivilDate::from_naive(week_end),
        documents: document_counts,
        contracts_ending_90_days: contracts_ending,
        probation_ending_30_days: probation_ending,
        approvals: ApprovalCounts {
            pending_for_me: waiting.pending,
            overdue_for_me: waiting.overdue,
        },
        on_leave_today,
        on_leave_this_week,
        new_hires_this_week: count(new_hires.iter()),
        birthdays_this_week: birthdays,
        unread_alerts,
        headcount,
    })
}

/// Needs `today.board.read`. Documents expiring within `within_days` (1–365, default 90) and
/// already expired ones, soonest first, optionally of one type.
pub async fn documents(
    today: &Today,
    caller: &Caller<'_>,
    within_days: Option<u32>,
    document_type: Option<DocumentType>,
) -> Result<ExpiringDocumentList, AppError> {
    let within_days = window(within_days)?;
    let day = today.today();
    let (mut tx, scope) = today.open(caller).await?;
    let items =
        people::insights::expiring_documents(&mut tx, &scope, day, within_days, document_type)
            .await?;
    tx.commit().await?;
    Ok(ExpiringDocumentList { items })
}

/// Needs `today.board.read`. Contract ends and probation ends from today to today + `within_days`
/// (1–365, default 90), soonest first.
pub async fn contracts(
    today: &Today,
    caller: &Caller<'_>,
    within_days: Option<u32>,
) -> Result<ContractDateList, AppError> {
    let within_days = window(within_days)?;
    let day = today.today();
    let (mut tx, scope) = today.open(caller).await?;
    let to = add_days(day, u64::try_from(within_days).unwrap_or(90));
    let items = people::insights::contract_dates(&mut tx, &scope, day, day, to).await?;
    tx.commit().await?;
    Ok(ContractDateList { items })
}

/// Needs `today.board.read`. Approved leave covering today and this week.
pub async fn absences(today: &Today, caller: &Caller<'_>) -> Result<Absences, AppError> {
    let day = today.today();
    let (mut tx, scope) = today.open(caller).await?;
    let settings = tenancy::current_settings(&mut tx).await?;
    let (week_start, week_end) = week_of(day, settings.week_start);
    let rows = leave::absences::overlapping(&mut tx, scope.ids(), week_start, week_end).await?;
    let this_week = with_employees(&mut tx, &scope, rows).await?;
    tx.commit().await?;
    let today_items = this_week
        .iter()
        .filter(|item| item.start_date.as_naive() <= day && item.end_date.as_naive() >= day)
        .cloned()
        .collect();
    Ok(Absences {
        as_of: CivilDate::from_naive(day),
        week_start: CivilDate::from_naive(week_start),
        week_end: CivilDate::from_naive(week_end),
        today: today_items,
        this_week,
    })
}

/// Needs `today.board.read`. New hires and (when enabled) birthdays of this week.
pub async fn people_events(today: &Today, caller: &Caller<'_>) -> Result<PeopleEvents, AppError> {
    let day = today.today();
    let (mut tx, scope) = today.open(caller).await?;
    let settings = tenancy::current_settings(&mut tx).await?;
    let (week_start, week_end) = week_of(day, settings.week_start);
    let new_hires = people::insights::new_hires(&mut tx, &scope, week_start, week_end).await?;
    let birthdays = if settings.show_birthdays {
        people::insights::birthdays(&mut tx, &scope, week_start, week_end).await?
    } else {
        Vec::new()
    };
    tx.commit().await?;
    Ok(PeopleEvents {
        week_start: CivilDate::from_naive(week_start),
        week_end: CivilDate::from_naive(week_end),
        new_hires,
        birthdays_enabled: settings.show_birthdays,
        birthdays,
    })
}

/// Needs `today.board.read`. ACTIVE employees in scope per legal entity and org unit.
pub async fn headcount(today: &Today, caller: &Caller<'_>) -> Result<Headcount, AppError> {
    let (mut tx, scope) = today.open(caller).await?;
    let rows = people::insights::headcount(&mut tx, &scope).await?;
    let names: BTreeMap<Uuid, (String, String)> = tenancy::legal_entities::names(&mut tx)
        .await?
        .into_iter()
        .map(|(id, ar, en)| (id, (ar, en)))
        .collect();
    tx.commit().await?;
    Ok(Headcount {
        total: rows.total,
        by_legal_entity: rows
            .by_legal_entity
            .into_iter()
            .map(|(id, count)| {
                let (name_ar, name_en) = names.get(&id).cloned().unwrap_or_default();
                LegalEntityHeadcount {
                    legal_entity_id: id,
                    name_ar,
                    name_en,
                    count,
                }
            })
            .collect(),
        by_org_unit: rows
            .by_org_unit
            .into_iter()
            .map(|(org_unit_id, name_ar, name_en, count)| OrgUnitHeadcount {
                org_unit_id,
                name_ar,
                name_en,
                count,
            })
            .collect(),
    })
}

async fn with_employees(
    tx: &mut TenantTx,
    scope: &EmployeeScope,
    rows: Vec<Absence>,
) -> Result<Vec<AbsenceItem>, AppError> {
    let ids: Vec<Uuid> = rows.iter().map(|row| row.employee_id).collect();
    let employees: BTreeMap<Uuid, EmployeeRef> = people::insights::employee_refs(tx, &ids)
        .await?
        .into_iter()
        .map(|employee| (employee.id, employee))
        .collect();
    Ok(rows
        .into_iter()
        .filter(|row| scope.covers(row.employee_id))
        .filter_map(|row| {
            employees.get(&row.employee_id).map(|employee| AbsenceItem {
                employee: employee.clone(),
                leave_request_id: row.leave_request_id,
                leave_type_code: row.leave_type_code,
                start_date: row.start_date,
                end_date: row.end_date,
            })
        })
        .collect())
}

fn window(within_days: Option<u32>) -> Result<i32, AppError> {
    let days = within_days.unwrap_or(DEFAULT_WINDOW_DAYS);
    if !(1..=MAX_WINDOW_DAYS).contains(&days) {
        return Err(invalid("within_days", "OUT_OF_RANGE"));
    }
    i32::try_from(days).map_err(|_| invalid("within_days", "OUT_OF_RANGE"))
}

fn add_days(day: NaiveDate, days: u64) -> NaiveDate {
    day.checked_add_days(Days::new(days)).unwrap_or(day)
}

fn covers(absence: &Absence, day: NaiveDate) -> bool {
    absence.start_date.as_naive() <= day && absence.end_date.as_naive() >= day
}

fn distinct_employees<'a>(absences: impl Iterator<Item = &'a Absence>) -> i64 {
    count(
        absences
            .map(|absence| absence.employee_id)
            .collect::<BTreeSet<_>>()
            .iter(),
    )
}

fn count<T>(items: impl Iterator<Item = T>) -> i64 {
    i64::try_from(items.count()).unwrap_or(i64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows() {
        assert_eq!(window(None).unwrap(), 90);
        assert_eq!(window(Some(1)).unwrap(), 1);
        assert_eq!(window(Some(365)).unwrap(), 365);
        assert!(window(Some(0)).is_err());
        assert!(window(Some(366)).is_err());
    }

    #[test]
    fn absence_coverage() {
        let absence = Absence {
            leave_request_id: Uuid::now_v7(),
            employee_id: Uuid::now_v7(),
            leave_type_code: "annual".into(),
            start_date: CivilDate::from_ymd(2026, 12, 10).unwrap(),
            end_date: CivilDate::from_ymd(2026, 12, 12).unwrap(),
            day_part: None,
        };
        let day = |d| NaiveDate::from_ymd_opt(2026, 12, d).unwrap();
        assert!(!covers(&absence, day(9)));
        assert!(covers(&absence, day(10)) && covers(&absence, day(12)));
        assert!(!covers(&absence, day(13)));
        let twice = [absence.clone(), absence];
        assert_eq!(distinct_employees(twice.iter()), 1);
    }
}
