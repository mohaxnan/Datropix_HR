//! The schedule book: every pattern (with its versions), assignment and special case of the company,
//! loaded once per request, and the resolution of one person's schedule on one date (spec 07 D1):
//! published TEMPORARY of the employee › published STANDING of the employee › org unit (nearest unit
//! first) › company default › none. Drafts never count unless a caller asks for the "as if
//! published" view (publish preview, roster draft cells).
//!
//! Past days never change silently (D4): a pattern edited from date D keeps its old version for the
//! days before D (frozen copy), a deactivated pattern still applies before its deactivation date, and
//! the company default has a dated history.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use kernel::AppError;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::compute::{DayPlan, iso_weekday};
use crate::patterns::{PatternRecord, load_records};
use crate::query_failed;

/// Where a day's schedule comes from (precedence order).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ScheduleSource {
    Temporary,
    Standing,
    OrgUnit,
    CompanyDefault,
    None,
}

/// STANDING = from a date, no end needed; TEMPORARY = a dated range that wins over the standing one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "openapi", schema(as = ShiftAssignmentKind))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AssignmentKind {
    Standing,
    Temporary,
}

impl AssignmentKind {
    pub const fn db_value(self) -> &'static str {
        match self {
            AssignmentKind::Standing => "STANDING",
            AssignmentKind::Temporary => "TEMPORARY",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        match value {
            "STANDING" => Some(AssignmentKind::Standing),
            "TEMPORARY" => Some(AssignmentKind::Temporary),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "openapi", schema(as = ShiftAssignmentStatus))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AssignmentStatus {
    Draft,
    Published,
}

impl AssignmentStatus {
    pub const fn db_value(self) -> &'static str {
        match self {
            AssignmentStatus::Draft => "DRAFT",
            AssignmentStatus::Published => "PUBLISHED",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        match value {
            "DRAFT" => Some(AssignmentStatus::Draft),
            "PUBLISHED" => Some(AssignmentStatus::Published),
            _ => None,
        }
    }
}

/// One assignment row as the book needs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssignmentRow {
    pub id: Uuid,
    pub shift_id: Option<Uuid>,
    pub employee_id: Option<Uuid>,
    pub org_unit_id: Option<Uuid>,
    pub from: NaiveDate,
    pub to: Option<NaiveDate>,
    pub kind: AssignmentKind,
    pub status: AssignmentStatus,
    pub weekdays: Option<Vec<u8>>,
    pub rest_day: bool,
    pub note: Option<String>,
    pub published_at: Option<DateTime<Utc>>,
}

impl AssignmentRow {
    pub fn covers(&self, date: NaiveDate) -> bool {
        self.from <= date
            && self.to.is_none_or(|to| date <= to)
            && self
                .weekdays
                .as_ref()
                .is_none_or(|days| days.contains(&iso_weekday(date)))
    }

    /// Overlaps `from..=to` (weekdays ignored).
    pub fn overlaps(&self, from: NaiveDate, to: NaiveDate) -> bool {
        self.from <= to && self.to.is_none_or(|end| end >= from)
    }

    fn is_draft(&self) -> bool {
        self.status == AssignmentStatus::Draft
    }

    /// Precedence key among rows of one level: newer start, then drafts (when counted) over
    /// published, then the latest publish.
    fn standing_key(&self) -> (NaiveDate, bool, Option<DateTime<Utc>>) {
        (self.from, self.is_draft(), self.published_at)
    }

    /// Among temporaries the most recently published wins (a draft counted "as if published" is
    /// newest).
    fn temporary_key(&self) -> (bool, Option<DateTime<Utc>>, NaiveDate) {
        (self.is_draft(), self.published_at, self.from)
    }
}

/// A special case of one employee.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuleSpan {
    pub punch_exempt: bool,
    /// Attendance deducts nothing on his days (T-0284).
    pub deduction_exempt: bool,
    pub ramadan_reduced: bool,
    pub from: NaiveDate,
    pub to: Option<NaiveDate>,
}

impl RuleSpan {
    fn covers(&self, date: NaiveDate) -> bool {
        self.from <= date && self.to.is_none_or(|to| date <= to)
    }
}

/// One person's resolved schedule of one date.
#[derive(Debug, Clone, Copy)]
pub struct Resolved<'a> {
    pub source: ScheduleSource,
    /// The employee's own assignment that applies.
    pub assignment: Option<&'a AssignmentRow>,
    /// The pattern id as the user knows it (never a frozen version's id).
    pub shift_id: Option<Uuid>,
    /// The version that applies on the date.
    pub pattern: Option<&'a PatternRecord>,
    pub rest_day: bool,
}

impl Resolved<'_> {
    const NONE: Resolved<'static> = Resolved {
        source: ScheduleSource::None,
        assignment: None,
        shift_id: None,
        pattern: None,
        rest_day: false,
    };
}

/// Every pattern, assignment and special case of the company.
#[derive(Debug, Clone, Default)]
pub struct ShiftBook {
    pub(crate) patterns: HashMap<Uuid, PatternRecord>,
    /// Live pattern → its frozen versions.
    versions: HashMap<Uuid, Vec<Uuid>>,
    by_employee: HashMap<Uuid, Vec<AssignmentRow>>,
    by_unit: HashMap<Uuid, Vec<AssignmentRow>>,
    rules: HashMap<Uuid, Vec<RuleSpan>>,
    /// The company's Ramadan dates (inclusive).
    ramadan: Vec<(NaiveDate, NaiveDate)>,
}

impl ShiftBook {
    pub fn pattern(&self, id: Uuid) -> Option<&PatternRecord> {
        self.patterns.get(&id)
    }

    /// The version of pattern `id` that applies on `date`; `None` when it does not apply (inactive).
    pub fn version_on(&self, id: Uuid, date: NaiveDate) -> Option<&PatternRecord> {
        let live = self.patterns.get(&id)?;
        let usable = live.active || live.deactivated_on.is_some_and(|off| date < off);
        if !usable {
            return None;
        }
        if live.applies_from.is_some_and(|from| date < from) {
            let frozen = self
                .versions
                .get(&id)
                .into_iter()
                .flatten()
                .filter_map(|v| self.patterns.get(v))
                .filter(|v| v.version_until.is_some_and(|until| until >= date))
                .min_by_key(|v| v.version_until);
            if let Some(frozen) = frozen {
                return Some(frozen);
            }
        }
        Some(live)
    }

    /// The company default pattern on `date` (dated history).
    pub fn default_on(&self, date: NaiveDate) -> Option<Uuid> {
        let current = self
            .patterns
            .values()
            .find(|p| p.is_default && p.default_from.is_none_or(|from| from <= date));
        if let Some(current) = current {
            return Some(current.id);
        }
        self.patterns
            .values()
            .filter(|p| {
                !p.is_default
                    && p.default_until.is_some_and(|until| until >= date)
                    && p.default_from.is_none_or(|from| from <= date)
            })
            .min_by_key(|p| p.default_until)
            .map(|p| p.id)
    }

    fn usable(&self, row: &AssignmentRow, date: NaiveDate) -> bool {
        row.covers(date)
            && (row.rest_day
                || row
                    .shift_id
                    .is_some_and(|id| self.version_on(id, date).is_some()))
    }

    fn counted(row: &AssignmentRow, with_drafts: bool) -> bool {
        row.status == AssignmentStatus::Published || with_drafts
    }

    /// The schedule of `employee` (org unit chain nearest first) on `date`.
    pub fn resolve(
        &self,
        employee: Uuid,
        units: &[Uuid],
        date: NaiveDate,
        with_drafts: bool,
    ) -> Resolved<'_> {
        let own = self
            .by_employee
            .get(&employee)
            .map_or(&[][..], Vec::as_slice);
        let candidates = || {
            own.iter()
                .filter(move |r| Self::counted(r, with_drafts) && self.usable(r, date))
        };
        let temporary = candidates()
            .filter(|r| r.kind == AssignmentKind::Temporary)
            .max_by_key(|r| r.temporary_key());
        if let Some(row) = temporary {
            return self.resolved_from(row, date, ScheduleSource::Temporary);
        }
        let standing = candidates()
            .filter(|r| r.kind == AssignmentKind::Standing)
            .max_by_key(|r| r.standing_key());
        if let Some(row) = standing {
            return self.resolved_from(row, date, ScheduleSource::Standing);
        }
        for unit in units {
            let row = self
                .by_unit
                .get(unit)
                .into_iter()
                .flatten()
                .filter(|r| Self::counted(r, with_drafts) && self.usable(r, date))
                .max_by_key(|r| r.standing_key());
            if let Some(row) = row {
                let mut resolved = self.resolved_from(row, date, ScheduleSource::OrgUnit);
                resolved.assignment = None;
                return resolved;
            }
        }
        if let Some(id) = self.default_on(date)
            && let Some(pattern) = self.version_on(id, date)
        {
            return Resolved {
                source: ScheduleSource::CompanyDefault,
                assignment: None,
                shift_id: Some(id),
                pattern: Some(pattern),
                rest_day: false,
            };
        }
        Resolved::NONE
    }

    fn resolved_from<'a>(
        &'a self,
        row: &'a AssignmentRow,
        date: NaiveDate,
        source: ScheduleSource,
    ) -> Resolved<'a> {
        Resolved {
            source,
            assignment: Some(row),
            shift_id: row.shift_id,
            pattern: row.shift_id.and_then(|id| self.version_on(id, date)),
            rest_day: row.rest_day,
        }
    }

    /// Work days in a week of `employee` as of `date`: each weekday is looked up in his own standing
    /// pattern, else the nearest org unit's, else the company default. Temporary changes do not
    /// count: one week of another pattern is not a new working week. `None` = no pattern at all, or
    /// one without a work day.
    pub fn work_days_per_week(
        &self,
        employee: Uuid,
        units: &[Uuid],
        date: NaiveDate,
    ) -> Option<i64> {
        let default = self
            .default_on(date)
            .and_then(|id| self.version_on(id, date));
        // His own rows, then those of his units, nearest first.
        let levels: Vec<&Vec<AssignmentRow>> = self
            .by_employee
            .get(&employee)
            .into_iter()
            .chain(units.iter().filter_map(|unit| self.by_unit.get(unit)))
            .collect();
        let works = |weekday: u8| {
            let in_force = |row: &&AssignmentRow| {
                row.kind == AssignmentKind::Standing
                    && row.status == AssignmentStatus::Published
                    && row.overlaps(date, date)
                    && row.weekdays.as_ref().is_none_or(|d| d.contains(&weekday))
            };
            let pattern = levels
                .iter()
                .find_map(|rows| {
                    rows.iter()
                        .filter(in_force)
                        .filter_map(|row| Some((row, self.version_on(row.shift_id?, date)?)))
                        .max_by_key(|(row, _)| row.standing_key())
                        .map(|(_, pattern)| pattern)
                })
                .or(default);
            pattern.is_some_and(|p| p.rule.work_days.contains(&weekday))
        };
        let days = (1..=7).filter(|weekday| works(*weekday)).count();
        i64::try_from(days).ok().filter(|days| *days > 0)
    }

    /// The T-0120 entry point: the published pattern of an employee on `date`, with its id.
    pub fn shift_for(
        &self,
        employee: Uuid,
        units: &[Uuid],
        date: NaiveDate,
    ) -> Option<(Uuid, &crate::compute::ShiftRule)> {
        let resolved = self.resolve(employee, units, date, false);
        Some((resolved.shift_id?, &resolved.pattern?.rule))
    }

    /// The newest DRAFT change of `employee` covering `date`.
    pub fn draft_on(&self, employee: Uuid, date: NaiveDate) -> Option<&AssignmentRow> {
        self.by_employee
            .get(&employee)?
            .iter()
            .filter(|r| r.is_draft() && r.covers(date))
            .max_by_key(|r| (r.kind == AssignmentKind::Temporary, r.from))
    }

    /// The same book with only the DRAFT rows in `kept` (and every published row): a schedule
    /// "as if published" for one publish, where drafts outside it stay drafts (T-0262 q730-2).
    pub fn with_drafts_only(&self, kept: &HashSet<Uuid>) -> ShiftBook {
        let keep = |rows: &Vec<AssignmentRow>| -> Vec<AssignmentRow> {
            rows.iter()
                .filter(|r| !r.is_draft() || kept.contains(&r.id))
                .cloned()
                .collect()
        };
        ShiftBook {
            by_employee: self
                .by_employee
                .iter()
                .map(|(id, rows)| (*id, keep(rows)))
                .collect(),
            by_unit: self
                .by_unit
                .iter()
                .map(|(id, rows)| (*id, keep(rows)))
                .collect(),
            ..self.clone()
        }
    }

    /// Every assignment row of an employee.
    pub fn rows_of(&self, employee: Uuid) -> &[AssignmentRow] {
        self.by_employee.get(&employee).map_or(&[], Vec::as_slice)
    }

    /// Every org-unit assignment row.
    pub fn unit_rows(&self) -> impl Iterator<Item = &AssignmentRow> {
        self.by_unit.values().flatten()
    }

    pub fn exempt(&self, employee: Uuid, date: NaiveDate) -> bool {
        self.rules
            .get(&employee)
            .into_iter()
            .flatten()
            .any(|r| r.punch_exempt && r.covers(date))
    }

    /// His day is judged as every day, and attendance deducts nothing for it (T-0284). Never together with [`Self::exempt`]:
    /// such a day is not judged at all.
    pub fn deduction_exempt(&self, employee: Uuid, date: NaiveDate) -> bool {
        !self.exempt(employee, date)
            && self
                .rules
                .get(&employee)
                .into_iter()
                .flatten()
                .any(|r| r.deduction_exempt && r.covers(date))
    }

    /// Ramadan reduced hours apply: the employee is flagged and the date is inside the company's
    /// Ramadan dates (R-WH-02, no religion field).
    pub fn ramadan(&self, employee: Uuid, date: NaiveDate) -> bool {
        self.ramadan
            .iter()
            .any(|(from, to)| *from <= date && date <= *to)
            && self
                .rules
                .get(&employee)
                .into_iter()
                .flatten()
                .any(|r| r.ramadan_reduced && r.covers(date))
    }

    /// The day plan of a resolved schedule.
    pub fn plan(&self, resolved: &Resolved<'_>, date: NaiveDate, ramadan: bool) -> Option<DayPlan> {
        if resolved.rest_day {
            return Some(DayPlan::rest());
        }
        let pattern = resolved.pattern?;
        Some(
            pattern
                .rule
                .plan(date, ramadan && pattern.has_ramadan_times),
        )
    }

    #[cfg(test)]
    pub(crate) fn for_test(
        patterns: Vec<PatternRecord>,
        rows: Vec<AssignmentRow>,
        rules: Vec<(Uuid, RuleSpan)>,
        ramadan: Vec<(NaiveDate, NaiveDate)>,
    ) -> Self {
        let mut book = ShiftBook {
            ramadan,
            ..ShiftBook::default()
        };
        for pattern in patterns {
            book.insert_pattern(pattern);
        }
        for row in rows {
            book.insert_row(row);
        }
        for (employee, rule) in rules {
            book.rules.entry(employee).or_default().push(rule);
        }
        book
    }

    fn insert_pattern(&mut self, pattern: PatternRecord) {
        if let Some(live) = pattern.version_of {
            self.versions.entry(live).or_default().push(pattern.id);
        }
        self.patterns.insert(pattern.id, pattern);
    }

    fn insert_row(&mut self, row: AssignmentRow) {
        match (row.employee_id, row.org_unit_id) {
            (Some(employee), _) => self.by_employee.entry(employee).or_default().push(row),
            (None, Some(unit)) => self.by_unit.entry(unit).or_default().push(row),
            (None, None) => {}
        }
    }
}

macro_rules! assignment_select {
    () => {
        "SELECT id, shift_id, employee_id, org_unit_id, effective_from, effective_to, kind, status, weekdays, \
         rest_day, note, published_at FROM time_shift_assignments WHERE tenant_id = $1"
    };
}

type AssignmentTuple = (
    Uuid,
    Option<Uuid>,
    Option<Uuid>,
    Option<Uuid>,
    NaiveDate,
    Option<NaiveDate>,
    String,
    String,
    Option<Vec<i16>>,
    bool,
    Option<String>,
    Option<DateTime<Utc>>,
);

fn to_row(t: AssignmentTuple) -> Result<AssignmentRow, AppError> {
    let (
        id,
        shift_id,
        employee_id,
        org_unit_id,
        from,
        to,
        kind,
        status,
        weekdays,
        rest_day,
        note,
        at,
    ) = t;
    Ok(AssignmentRow {
        id,
        shift_id,
        employee_id,
        org_unit_id,
        from,
        to,
        kind: AssignmentKind::from_db(&kind).ok_or_else(AppError::internal)?,
        status: AssignmentStatus::from_db(&status).ok_or_else(AppError::internal)?,
        weekdays: weekdays.map(|days| {
            days.into_iter()
                .filter_map(|d| u8::try_from(d).ok())
                .collect()
        }),
        rest_day,
        note,
        published_at: at,
    })
}

/// One assignment row (any status).
pub async fn assignment_row(
    tx: &mut TenantTx,
    id: Uuid,
) -> Result<Option<AssignmentRow>, AppError> {
    let row: Option<AssignmentTuple> =
        sqlx::query_as(concat!(assignment_select!(), " AND id = $2"))
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(query_failed("read shift assignment"))?;
    row.map(to_row).transpose()
}

/// Loads the [`ShiftBook`] in the caller's transaction.
pub async fn load_book(tx: &mut TenantTx) -> Result<ShiftBook, AppError> {
    let tenant = *tx.tenant().tenant_id.as_uuid();
    let ramadan = tenancy::current_settings(tx).await?.ramadan_ranges;
    let mut book = ShiftBook {
        ramadan,
        ..ShiftBook::default()
    };
    for pattern in load_records(tx, None).await? {
        book.insert_pattern(pattern);
    }
    let rows: Vec<AssignmentTuple> = sqlx::query_as(assignment_select!())
        .bind(tenant)
        .fetch_all(&mut **tx)
        .await
        .map_err(query_failed("load shift assignments"))?;
    for row in rows {
        book.insert_row(to_row(row)?);
    }
    type RuleRow = (Uuid, bool, bool, bool, NaiveDate, Option<NaiveDate>);
    let rules: Vec<RuleRow> = sqlx::query_as(
        "SELECT employee_id, punch_exempt, deduction_exempt, ramadan_reduced, effective_from, effective_to \
         FROM time_employee_rules WHERE tenant_id = $1",
    )
    .bind(tenant)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("load employee rules"))?;
    for (employee, punch_exempt, deduction_exempt, ramadan_reduced, from, to) in rules {
        book.rules.entry(employee).or_default().push(RuleSpan {
            punch_exempt,
            deduction_exempt,
            ramadan_reduced,
            from,
            to,
        });
    }
    // On the days of an approved business trip no punch is asked for (T-0270).
    for (employee, from, to) in crate::trips::all(tx).await? {
        book.rules.entry(employee).or_default().push(RuleSpan {
            punch_exempt: true,
            deduction_exempt: false,
            ramadan_reduced: false,
            from,
            to: Some(to),
        });
    }
    Ok(book)
}

/// The org-unit chain (nearest first) of each employee that has a unit.
pub async fn unit_chains(
    tx: &mut TenantTx,
    employees: &[people::directory::EmployeeFacts],
) -> Result<HashMap<Uuid, Vec<Uuid>>, AppError> {
    // T-0156: one batched read instead of subject_of_employee per employee (same unit chains).
    let ids: Vec<Uuid> = employees
        .iter()
        .filter(|e| e.org_unit_id.is_some())
        .map(|e| e.id)
        .collect();
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    Ok(people::directory::subjects_of(tx, &ids)
        .await?
        .into_iter()
        .map(|(id, subject)| (id, subject.org_units))
        .collect())
}

/// Work days in a week of every employee from his pattern ([`ShiftBook::work_days_per_week`]) on
/// `date`, or on his last day when he leaves before it. An employee without a pattern is left out.
pub async fn work_days_per_week(
    tx: &mut TenantTx,
    employees: &[people::directory::EmployeeFacts],
    date: NaiveDate,
) -> Result<HashMap<Uuid, i64>, AppError> {
    let book = load_book(tx).await?;
    let units = unit_chains(tx, employees).await?;
    Ok(employees
        .iter()
        .filter_map(|e| {
            let chain = units.get(&e.id).map_or(&[][..], Vec::as_slice);
            let on = e.end_date.map_or(date, |end| end.min(date));
            Some((e.id, book.work_days_per_week(e.id, chain, on)?))
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::patterns::tests::record;

    fn date(m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, m, d).unwrap()
    }

    fn row(
        shift: Option<Uuid>,
        employee: Option<Uuid>,
        unit: Option<Uuid>,
        kind: AssignmentKind,
        status: AssignmentStatus,
        from: NaiveDate,
        to: Option<NaiveDate>,
    ) -> AssignmentRow {
        AssignmentRow {
            id: Uuid::now_v7(),
            shift_id: shift,
            employee_id: employee,
            org_unit_id: unit,
            from,
            to,
            kind,
            status,
            weekdays: None,
            rest_day: shift.is_none(),
            note: None,
            published_at: (status == AssignmentStatus::Published).then(Utc::now),
        }
    }

    /// T-0218: payroll divides by the days of the employee's own week.
    #[test]
    fn the_working_week_comes_from_the_lasting_pattern() {
        use AssignmentKind::{Standing, Temporary};
        use AssignmentStatus::{Draft, Published};
        let with_days = |days: &[u8], is_default| {
            let mut pattern = record(8, is_default);
            pattern.rule.work_days = days.to_vec();
            pattern
        };
        // Company: Sunday to Thursday. The unit works 6 days, one employee 4 days from October on.
        let default = with_days(&[7, 1, 2, 3, 4], true);
        let six = with_days(&[6, 7, 1, 2, 3, 4], false);
        let four = with_days(&[7, 1, 2, 3], false);
        let (own, member, other, unit) = (
            Uuid::now_v7(),
            Uuid::now_v7(),
            Uuid::now_v7(),
            Uuid::now_v7(),
        );
        let standing = |shift, employee, unit, status, from| {
            row(Some(shift), employee, unit, Standing, status, from, None)
        };
        let rows = vec![
            standing(six.id, None, Some(unit), Published, date(1, 1)),
            standing(four.id, Some(own), None, Published, date(10, 1)),
            // A draft and a temporary week change nothing.
            standing(six.id, Some(own), None, Draft, date(11, 1)),
            row(
                Some(six.id),
                Some(own),
                None,
                Temporary,
                Published,
                date(11, 24),
                Some(date(11, 30)),
            ),
        ];
        let book = ShiftBook::for_test(
            vec![default, six.clone(), four.clone()],
            rows,
            vec![],
            vec![],
        );
        let end = date(11, 30);
        assert_eq!(book.work_days_per_week(own, &[unit], end), Some(4));
        assert_eq!(
            book.work_days_per_week(own, &[unit], date(9, 30)),
            Some(6),
            "before his own pattern began"
        );
        assert_eq!(book.work_days_per_week(member, &[unit], end), Some(6));
        assert_eq!(book.work_days_per_week(other, &[], end), Some(5));
        assert_eq!(
            ShiftBook::default().work_days_per_week(other, &[], end),
            None
        );

        // Two lasting patterns share the week: Saturday from one, the other days from the other.
        let mut saturday = standing(six.id, Some(own), None, Published, date(1, 1));
        saturday.weekdays = Some(vec![6]);
        let mut rest = standing(four.id, Some(own), None, Published, date(1, 1));
        rest.weekdays = Some(vec![7, 1, 2, 3, 4, 5]);
        let book = ShiftBook::for_test(vec![six, four], vec![saturday, rest], vec![], vec![]);
        assert_eq!(book.work_days_per_week(own, &[], end), Some(5));
    }

    #[test]
    fn precedence_temporary_standing_unit_default() {
        use AssignmentKind::{Standing, Temporary};
        use AssignmentStatus::{Draft, Published};
        let (default, early, late, temp, drafted) = (
            record(8, true),
            record(6, false),
            record(12, false),
            record(7, false),
            record(9, false),
        );
        let (employee, unit, parent) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
        let ids = (default.id, early.id, late.id, temp.id, drafted.id);
        let rows = vec![
            row(
                Some(ids.1),
                None,
                Some(parent),
                Standing,
                Published,
                date(1, 1),
                None,
            ),
            row(
                Some(ids.2),
                Some(employee),
                None,
                Standing,
                Published,
                date(11, 1),
                None,
            ),
            // Spec §11.3: a temporary 17–19 Dec wins on those dates only.
            row(
                Some(ids.3),
                Some(employee),
                None,
                Temporary,
                Published,
                date(12, 17),
                Some(date(12, 19)),
            ),
            row(
                Some(ids.4),
                Some(employee),
                None,
                Temporary,
                Draft,
                date(12, 20),
                Some(date(12, 21)),
            ),
        ];
        let book = ShiftBook::for_test(
            vec![default, early, late, temp, drafted],
            rows,
            vec![],
            vec![],
        );
        let units = [unit, parent];
        let at = |d: NaiveDate| book.resolve(employee, &units, d, false);
        assert_eq!(at(date(10, 31)).shift_id, Some(ids.1));
        assert_eq!(at(date(10, 31)).source, ScheduleSource::OrgUnit);
        assert_eq!(at(date(11, 10)).shift_id, Some(ids.2));
        assert_eq!(at(date(12, 16)).shift_id, Some(ids.2));
        assert_eq!(at(date(12, 17)).shift_id, Some(ids.3));
        assert_eq!(at(date(12, 17)).source, ScheduleSource::Temporary);
        assert_eq!(at(date(12, 19)).shift_id, Some(ids.3));
        assert_eq!(
            at(date(12, 20)).shift_id,
            Some(ids.2),
            "the standing one returns, the draft does not count"
        );
        assert_eq!(
            book.resolve(employee, &units, date(12, 20), true).shift_id,
            Some(ids.4),
            "as if published"
        );
        assert_eq!(
            book.draft_on(employee, date(12, 21)).map(|r| r.shift_id),
            Some(Some(ids.4))
        );
        let stranger = Uuid::now_v7();
        assert_eq!(
            book.resolve(stranger, &[], date(12, 17), false).shift_id,
            Some(ids.0)
        );
        assert_eq!(
            book.resolve(stranger, &[], date(12, 17), false).source,
            ScheduleSource::CompanyDefault
        );
    }

    #[test]
    fn weekdays_subset_rest_days_and_newest_temporary() {
        use AssignmentKind::{Standing, Temporary};
        use AssignmentStatus::Published;
        let (base, thursday) = (record(8, false), record(10, false));
        let employee = Uuid::now_v7();
        let mut only_thursdays = row(
            Some(thursday.id),
            Some(employee),
            None,
            Temporary,
            Published,
            date(12, 1),
            Some(date(12, 31)),
        );
        only_thursdays.weekdays = Some(vec![4]);
        let mut rest = row(
            None,
            Some(employee),
            None,
            Temporary,
            Published,
            date(12, 10),
            Some(date(12, 10)),
        );
        rest.published_at = Some(Utc::now() + chrono::Duration::seconds(5));
        let ids = (base.id, thursday.id);
        let rows = vec![
            row(
                Some(ids.0),
                Some(employee),
                None,
                Standing,
                Published,
                date(1, 1),
                None,
            ),
            only_thursdays,
            rest,
        ];
        let book = ShiftBook::for_test(vec![base, thursday], rows, vec![], vec![]);
        // 2026-12-03 is a Thursday, 12-02 a Wednesday.
        assert_eq!(
            book.resolve(employee, &[], date(12, 3), false).shift_id,
            Some(ids.1)
        );
        assert_eq!(
            book.resolve(employee, &[], date(12, 2), false).shift_id,
            Some(ids.0)
        );
        // 12-10 is a Thursday: the newer rest day wins over the older temporary.
        let resolved = book.resolve(employee, &[], date(12, 10), false);
        assert!(resolved.rest_day);
        let plan = book.plan(&resolved, date(12, 10), false).unwrap();
        assert!(!plan.work_day);
    }

    #[test]
    fn versions_deactivation_and_default_history() {
        use AssignmentKind::Standing;
        use AssignmentStatus::Published;
        let mut live = record(8, false);
        live.applies_from = Some(date(12, 15));
        let mut frozen = record(9, false);
        frozen.is_adhoc = true;
        frozen.version_of = Some(live.id);
        frozen.version_until = Some(date(12, 14));
        let mut old_default = record(7, false);
        old_default.default_until = Some(date(12, 9));
        let mut new_default = record(10, true);
        new_default.default_from = Some(date(12, 10));
        let mut gone = record(11, false);
        gone.active = false;
        gone.deactivated_on = Some(date(12, 5));
        let employee = Uuid::now_v7();
        let other = Uuid::now_v7();
        let ids = (live.id, frozen.id, old_default.id, new_default.id, gone.id);
        let rows = vec![
            row(
                Some(ids.0),
                Some(employee),
                None,
                Standing,
                Published,
                date(1, 1),
                None,
            ),
            row(
                Some(ids.4),
                Some(other),
                None,
                Standing,
                Published,
                date(1, 1),
                None,
            ),
        ];
        let book = ShiftBook::for_test(
            vec![live, frozen, old_default, new_default, gone],
            rows,
            vec![],
            vec![],
        );
        let r = book.resolve(employee, &[], date(12, 14), false);
        assert_eq!(r.shift_id, Some(ids.0), "the user sees the pattern id");
        assert_eq!(
            r.pattern.map(|p| p.id),
            Some(ids.1),
            "the old version applies"
        );
        assert_eq!(
            book.resolve(employee, &[], date(12, 15), false)
                .pattern
                .map(|p| p.id),
            Some(ids.0)
        );
        // Deactivated from 12-05: still applies before.
        assert_eq!(
            book.resolve(other, &[], date(12, 4), false).shift_id,
            Some(ids.4)
        );
        assert_eq!(
            book.resolve(other, &[], date(12, 5), false).shift_id,
            Some(ids.2),
            "falls back to the default of that date (the former one until 12-09)"
        );
        let nobody = Uuid::now_v7();
        assert_eq!(
            book.resolve(nobody, &[], date(12, 9), false).shift_id,
            Some(ids.2)
        );
        assert_eq!(
            book.resolve(nobody, &[], date(12, 10), false).shift_id,
            Some(ids.3)
        );
    }

    #[test]
    fn exemptions_and_ramadan_need_the_dates() {
        let employee = Uuid::now_v7();
        let span = RuleSpan {
            punch_exempt: true,
            deduction_exempt: false,
            ramadan_reduced: true,
            from: date(3, 1),
            to: Some(date(3, 31)),
        };
        let book = ShiftBook::for_test(
            vec![],
            vec![],
            vec![(employee, span)],
            vec![(date(2, 18), date(3, 19))],
        );
        assert!(book.exempt(employee, date(3, 5)));
        assert!(!book.exempt(employee, date(4, 1)));
        assert!(book.ramadan(employee, date(3, 10)));
        assert!(
            !book.ramadan(employee, date(3, 25)),
            "outside the Ramadan dates"
        );
        assert!(!book.ramadan(Uuid::now_v7(), date(3, 10)), "not flagged");
    }
}
