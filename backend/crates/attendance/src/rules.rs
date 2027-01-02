//! Special cases of one employee (spec 07 §6, card T-0144): exempt from punching (days not judged,
//! R-WH-10), exempt from attendance deductions alone (judged, overtime counts, nothing is deducted; T-0284) and Ramadan reduced hours (the pattern's Ramadan times inside the company's Ramadan
//! dates, R-WH-02 — no religion field, pdpl-checklist §7.1). Permission `time.exemption.manage` on the
//! employee; a change that touches a day before today also needs `time.roster.change_past` and is
//! refused inside a locked payroll month (D4). Audited (the free-text reason never is).

use std::collections::{BTreeSet, HashMap, HashSet};

use access::Caller;
use audit::{Action, RequestMeta};
use chrono::{Duration, NaiveDate};
use db::TenantTx;
use kernel::{AppError, CivilDate, ErrorCode, PageInfo, PageRequest};
use people::directory::EmployeeFacts;
use people::payroll::PayrollRowFacts;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::book::{ShiftBook, load_book, unit_chains};
use crate::compute::{OpenMode, PlanKind};
use crate::report::week_start;
use crate::roster::{guard_past, refuse_locked_days};
use crate::sheet::{Affected, is_owner, own_record, refuse_confirmed_days};
use crate::{
    ATTENDANCE_READ, Attendance, EXEMPTION_MANAGE, field_error, invalid, query_failed,
    require_on_employee,
};

pub const RULE_CREATE: Action = Action::new("time.employee_rule.create");
pub const RULE_UPDATE: Action = Action::new("time.employee_rule.update");
pub const RULE_DELETE: Action = Action::new("time.employee_rule.delete");

/// `deduction_exempt` together with `punch_exempt`: the second already holds the first.
const EXEMPTION_TWICE: &str = "EXEMPTION_TWICE";
/// The most employees or rules of one batch.
const MAX_BATCH: usize = 200;
/// The most rows without `limit`, as before the list had pages.
const MAX_LIST: u32 = 1_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "openapi", schema(as = EmployeeRuleReason))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RuleReason {
    Senior,
    Field,
    Arrangement,
    Other,
}

impl RuleReason {
    pub const fn db_value(self) -> &'static str {
        match self {
            RuleReason::Senior => "SENIOR",
            RuleReason::Field => "FIELD",
            RuleReason::Arrangement => "ARRANGEMENT",
            RuleReason::Other => "OTHER",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        match value {
            "SENIOR" => Some(RuleReason::Senior),
            "FIELD" => Some(RuleReason::Field),
            "ARRANGEMENT" => Some(RuleReason::Arrangement),
            "OTHER" => Some(RuleReason::Other),
            _ => None,
        }
    }
}

/// A special case of one employee over a date range.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EmployeeRule {
    pub id: Uuid,
    pub employee_id: Uuid,
    /// Days are not judged (no late / absent / overtime).
    pub punch_exempt: bool,
    /// His days are judged and his overtime counts, and nothing is deducted for lateness, leaving early, short hours, absence
    /// or a missing punch (T-0284). Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub deduction_exempt: bool,
    /// The pattern's Ramadan times apply inside the company's Ramadan dates.
    pub ramadan_reduced: bool,
    pub effective_from: CivilDate,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub effective_to: Option<CivilDate>,
    pub reason_code: RuleReason,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub reason_text: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EmployeeRuleList {
    pub items: Vec<EmployeeRuleRow>,
    /// T-0284. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub page: PageInfo,
}

/// A name in both languages.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RowName {
    pub name_ar: String,
    pub name_en: String,
}

/// A special case in the list, with where the employee works today (T-0284).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EmployeeRuleRow {
    pub id: Uuid,
    pub employee_id: Uuid,
    pub punch_exempt: bool,
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub deduction_exempt: bool,
    pub ramadan_reduced: bool,
    pub effective_from: CivilDate,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub effective_to: Option<CivilDate>,
    pub reason_code: RuleReason,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub reason_text: Option<String>,
    /// His org unit, the title of his position and his work location; null without one. Always sent.
    pub org_unit: Option<RowName>,
    pub job_title: Option<RowName>,
    pub work_location: Option<RowName>,
}

/// What a special case is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "openapi", schema(as = EmployeeRuleKind))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RuleKind {
    PunchExempt,
    DeductionExempt,
    RamadanReduced,
}

/// Which rules to list.
#[derive(Debug, Clone, Default)]
pub struct RuleFilter {
    pub employee_id: Option<Uuid>,
    /// Those that apply on this day.
    pub effective_on: Option<CivilDate>,
    pub kind: Option<RuleKind>,
}

/// The same special case for several employees.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct EmployeeRuleBatchInput {
    /// 1-200 employees.
    pub employee_ids: Vec<Uuid>,
    pub rule: EmployeeRuleDetails,
}

/// Ends several special cases on one day.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct EmployeeRuleEndInput {
    /// 1-200 rules.
    pub rule_ids: Vec<Uuid>,
    /// The last day on which they apply.
    pub effective_to: CivilDate,
}

/// Why one employee or rule of a batch was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[cfg_attr(feature = "openapi", schema(as = EmployeeRuleRefusalCode))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RuleRefusalCode {
    NotFound,
    /// Also an id that is unknown, for a caller who does not reach the whole company.
    OutOfReach,
    /// Nobody exempts himself; the account owner may.
    OwnRecord,
    Duplicate,
    PastNotAllowed,
    PayrollLocked,
    PayrollBusy,
    SheetConfirmed,
    ExemptionTwice,
    EndsBeforeItBegins,
    AlreadyEnded,
}

/// The answer for one employee or rule, in the order of the call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EmployeeRuleBatchRow {
    /// As it was sent.
    pub id: Uuid,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub rule: Option<EmployeeRule>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub code: Option<RuleRefusalCode>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EmployeeRuleBatchResult {
    pub done: i64,
    pub refused: i64,
    pub results: Vec<EmployeeRuleBatchRow>,
}

#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct EmployeeRuleInput {
    pub employee_id: Uuid,
    pub punch_exempt: bool,
    /// Nothing is deducted for his days, which are judged (T-0284). Not together with `punch_exempt`.
    #[serde(default)]
    pub deduction_exempt: bool,
    /// At least one of the three is true.
    pub ramadan_reduced: bool,
    pub effective_from: CivilDate,
    pub effective_to: Option<CivilDate>,
    pub reason_code: RuleReason,
    /// 0–200 characters; no health or religious reasons.
    pub reason_text: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct EmployeeRuleDetails {
    pub punch_exempt: bool,
    /// Nothing is deducted for his days, which are judged (T-0284). Not together with `punch_exempt`. Left out (an older
    /// client): a stored rule keeps what it has, a new one has it not.
    pub deduction_exempt: Option<bool>,
    pub ramadan_reduced: bool,
    pub effective_from: CivilDate,
    pub effective_to: Option<CivilDate>,
    pub reason_code: RuleReason,
    pub reason_text: Option<String>,
}

impl EmployeeRuleInput {
    fn details(&self) -> EmployeeRuleDetails {
        EmployeeRuleDetails {
            punch_exempt: self.punch_exempt,
            deduction_exempt: Some(self.deduction_exempt),
            ramadan_reduced: self.ramadan_reduced,
            effective_from: self.effective_from,
            effective_to: self.effective_to,
            reason_code: self.reason_code,
            reason_text: self.reason_text.clone(),
        }
    }
}

impl EmployeeRuleDetails {
    fn deducts_nothing(&self) -> bool {
        self.deduction_exempt.unwrap_or(false)
    }

    fn exempts(&self) -> bool {
        self.punch_exempt || self.deducts_nothing()
    }
}

fn check(details: &EmployeeRuleDetails) -> Result<Option<String>, AppError> {
    let mut problems = Vec::new();
    if !details.punch_exempt && !details.ramadan_reduced && !details.deducts_nothing() {
        problems.push(field_error("punch_exempt", "NOTHING_SET"));
    }
    if details.punch_exempt && details.deducts_nothing() {
        problems.push(field_error("deduction_exempt", EXEMPTION_TWICE));
    }
    if details
        .effective_to
        .is_some_and(|to| to.as_naive() < details.effective_from.as_naive())
    {
        problems.push(field_error("effective_to", "BEFORE_EFFECTIVE_FROM"));
    }
    let text = details
        .reason_text
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_owned);
    if text.as_ref().is_some_and(|t| t.chars().count() > 200) {
        problems.push(field_error("reason_text", "TOO_LONG"));
    }
    if problems.is_empty() {
        Ok(text)
    } else {
        Err(AppError::validation(problems))
    }
}

macro_rules! rule_columns {
    () => {
        "id, employee_id, punch_exempt, deduction_exempt, ramadan_reduced, effective_from, effective_to, reason_code, reason_text"
    };
}

/// `$1` tenant, `$2` employee, `$3` a day, `$4` to `$6` the wanted kind (all false: every kind).
macro_rules! rule_filter {
    () => {
        " tenant_id = $1 AND ($2::uuid IS NULL OR employee_id = $2) \
          AND ($3::date IS NULL OR (effective_from <= $3 AND (effective_to IS NULL OR effective_to >= $3))) \
          AND (NOT $4 OR punch_exempt) AND (NOT $5 OR deduction_exempt) AND (NOT $6 OR ramadan_reduced)"
    };
}

type RuleTuple = (
    Uuid,
    Uuid,
    bool,
    bool,
    bool,
    NaiveDate,
    Option<NaiveDate>,
    String,
    Option<String>,
);

impl EmployeeRule {
    fn exempts(&self) -> bool {
        self.punch_exempt || self.deduction_exempt
    }
}

fn to_rule(t: RuleTuple) -> Result<EmployeeRule, AppError> {
    let (id, employee_id, punch_exempt, deduction_exempt, ramadan_reduced, from, to, reason, text) =
        t;
    Ok(EmployeeRule {
        id,
        employee_id,
        punch_exempt,
        deduction_exempt,
        ramadan_reduced,
        effective_from: CivilDate::from_naive(from),
        effective_to: to.map(CivilDate::from_naive),
        reason_code: RuleReason::from_db(&reason).ok_or_else(AppError::internal)?,
        reason_text: text,
    })
}

async fn find(tx: &mut TenantTx, id: Uuid) -> Result<Option<EmployeeRule>, AppError> {
    let row: Option<RuleTuple> = sqlx::query_as(concat!(
        "SELECT ",
        rule_columns!(),
        " FROM time_employee_rules WHERE tenant_id = $1 AND id = $2 FOR UPDATE"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("read employee rule"))?;
    row.map(to_rule).transpose()
}

/// Needs `time.attendance.read`; only employees inside the caller's reach. `page` = None: one page of up to [`MAX_LIST`].
pub async fn list(
    module: &Attendance,
    caller: &Caller<'_>,
    filter: &RuleFilter,
    page: Option<&PageRequest>,
) -> Result<EmployeeRuleList, AppError> {
    let after = page
        .and_then(|page| page.cursor.as_deref())
        .map(parse_cursor)
        .transpose()?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let grants = caller.grants(&mut tx, ATTENDANCE_READ).await?;
    let people = in_reach(&mut tx, caller, &grants, filter).await?;
    let limit = page.map_or(MAX_LIST, |page| page.limit);
    let (from, id) = after.unzip();
    let rows: Vec<RuleTuple> = sqlx::query_as(concat!(
        "SELECT ",
        rule_columns!(),
        " FROM time_employee_rules WHERE",
        rule_filter!(),
        " AND employee_id = ANY($7) AND ($8::date IS NULL OR effective_from < $8 OR (effective_from = $8 AND id > $9)) \
         ORDER BY effective_from DESC, id LIMIT $10"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(filter.employee_id)
    .bind(filter.effective_on.map(|on| on.as_naive()))
    .bind(filter.kind == Some(RuleKind::PunchExempt))
    .bind(filter.kind == Some(RuleKind::DeductionExempt))
    .bind(filter.kind == Some(RuleKind::RamadanReduced))
    .bind(&people)
    .bind(from)
    .bind(id)
    .bind(i64::from(limit) + 1)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list employee rules"))?;
    let mut rules = rows
        .into_iter()
        .map(to_rule)
        .collect::<Result<Vec<_>, _>>()?;
    let limit = usize::try_from(limit).unwrap_or(usize::MAX);
    let more = rules.len() > limit;
    rules.truncate(limit);
    let page = match rules.last() {
        Some(last) if more => {
            PageInfo::more(format!("{}_{}", last.effective_from.as_naive(), last.id))
                .map_err(|_| AppError::internal())?
        }
        _ => PageInfo::last(),
    };
    let ids: Vec<Uuid> = rules.iter().map(|rule| rule.employee_id).collect();
    let places: HashMap<Uuid, PayrollRowFacts> = people::payroll::row_facts(&mut tx, &ids)
        .await?
        .into_iter()
        .map(|facts| (facts.employee_id, facts))
        .collect();
    tx.commit().await?;
    let items = rules
        .into_iter()
        .map(|rule| to_row(rule, &places))
        .collect();
    Ok(EmployeeRuleList { items, page })
}

fn parse_cursor(cursor: &str) -> Result<(NaiveDate, Uuid), AppError> {
    let bad = || invalid("cursor", "INVALID_VALUE");
    let (from, id) = cursor.split_once('_').ok_or_else(bad)?;
    Ok((
        from.parse().map_err(|_| bad())?,
        Uuid::try_parse(id).map_err(|_| bad())?,
    ))
}

fn to_row(rule: EmployeeRule, places: &HashMap<Uuid, PayrollRowFacts>) -> EmployeeRuleRow {
    let facts = places.get(&rule.employee_id);
    let named = |name: Option<&(String, String)>| {
        name.map(|(ar, en)| RowName {
            name_ar: ar.clone(),
            name_en: en.clone(),
        })
    };
    EmployeeRuleRow {
        id: rule.id,
        employee_id: rule.employee_id,
        punch_exempt: rule.punch_exempt,
        deduction_exempt: rule.deduction_exempt,
        ramadan_reduced: rule.ramadan_reduced,
        effective_from: rule.effective_from,
        effective_to: rule.effective_to,
        reason_code: rule.reason_code,
        reason_text: rule.reason_text,
        org_unit: named(facts.and_then(|facts| facts.org_unit.as_ref())),
        job_title: named(facts.and_then(|facts| facts.job_title.as_ref())),
        work_location: named(facts.and_then(|facts| facts.work_location.as_ref())),
    }
}

/// The employees with a rule that `filter` wants whom the caller reaches: asked before the page is cut, so that a page is
/// full and the rules of others are not counted.
async fn in_reach(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    grants: &access::Grants,
    filter: &RuleFilter,
) -> Result<Vec<Uuid>, AppError> {
    let mut people: Vec<Uuid> = sqlx::query_scalar(concat!(
        "SELECT DISTINCT employee_id FROM time_employee_rules WHERE",
        rule_filter!()
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(filter.employee_id)
    .bind(filter.effective_on.map(|on| on.as_naive()))
    .bind(filter.kind == Some(RuleKind::PunchExempt))
    .bind(filter.kind == Some(RuleKind::DeductionExempt))
    .bind(filter.kind == Some(RuleKind::RamadanReduced))
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("find the employees with a rule"))?;
    if !grants.has_all() {
        let subjects = people::directory::subjects_of(tx, &people).await?;
        people.retain(|id| {
            subjects.get(id).is_some_and(|subject| {
                grants.covers(&caller.principal, &access::Target::Subject(subject.clone()))
            })
        });
    }
    Ok(people)
}

/// The days a change judges by another rule, for past days and the confirmed sheets (T-0149, T-0289): when only the end
/// moves, the days between the old and the new end; none when only the reason changes. `None` as the last day = open.
fn changed_days(
    old: Option<&EmployeeRule>,
    new: Option<&EmployeeRuleDetails>,
) -> Option<(NaiveDate, Option<NaiveDate>)> {
    let old = old.map(|r| {
        (
            (
                (r.punch_exempt, r.deduction_exempt, r.ramadan_reduced),
                r.effective_from,
            ),
            r.effective_to.map(|to| to.as_naive()),
        )
    });
    let new = new.map(|r| {
        (
            (
                (r.punch_exempt, r.deducts_nothing(), r.ramadan_reduced),
                r.effective_from,
            ),
            r.effective_to.map(|to| to.as_naive()),
        )
    });
    let later = |a: Option<NaiveDate>, b: Option<NaiveDate>| Some(a?.max(b?));
    match (old, new) {
        (Some((a, old_to)), Some((b, new_to))) if a == b => {
            let first = match (old_to, new_to) {
                (Some(x), Some(y)) if x != y => x.min(y),
                (Some(x), None) | (None, Some(x)) => x,
                _ => return None,
            };
            Some((first.succ_opt()?, later(old_to, new_to)))
        }
        (Some((a, old_to)), Some((b, new_to))) => {
            Some((a.1.as_naive().min(b.1.as_naive()), later(old_to, new_to)))
        }
        (Some((rule, to)), None) | (None, Some((rule, to))) => Some((rule.1.as_naive(), to)),
        (None, None) => None,
    }
}

/// What a change asks of the schedules, read once in a batch: no rule changes them.
#[derive(Default)]
struct Schedules(Option<ShiftBook>);

impl Schedules {
    /// The last day of `..=to` whose result may change: with an hours-per-week pattern the minutes of a week stand on its last
    /// day, and the week is judged or not by all of its days (q1032-3). `None` = open.
    async fn last_changed(
        &mut self,
        tx: &mut TenantTx,
        him: &[EmployeeFacts],
        to: Option<NaiveDate>,
    ) -> Result<Option<NaiveDate>, AppError> {
        let (Some(to), [employee]) = (to, him) else {
            return Ok(to);
        };
        let saturday = week_start(to) + Duration::days(6);
        if saturday == to {
            return Ok(Some(to));
        }
        let book = match &mut self.0 {
            Some(book) => book,
            empty => empty.insert(load_book(tx).await?),
        };
        let units = unit_chains(tx, him).await?;
        let chain = units.get(&employee.id).map_or(&[][..], Vec::as_slice);
        let weekly = week_start(to)
            .iter_days()
            .take_while(|date| *date <= saturday)
            .any(|date| {
                let resolved = book.resolve(employee.id, chain, date, false);
                let plan = book.plan(&resolved, date, book.ramadan(employee.id, date));
                matches!(plan.map(|plan| plan.kind), Some(PlanKind::Open(open)) if open.mode == OpenMode::Weekly)
            });
        Ok(Some(if weekly { saturday } else { to }))
    }
}

/// The days that change may change: the right and the locked months of past days ([`guard_past`]), then the confirmed sheets.
/// Then the calculated pay runs of these days are marked (T-0284); nothing refuses the change after that.
///
/// A rule that began before today is also asked about the locked months from today on (q1027-1): a month is locked before it is
/// over, and then its last days stay judged as they were paid. A new rule, and one that begins today or later, is not: an
/// exemption from today on is ordinary in such a month, and so is taking it back.
async fn guard_changed(
    module: &Attendance,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    (facts, schedules): (&EmployeeFacts, &mut Schedules),
    old: Option<&EmployeeRule>,
    new: Option<&EmployeeRuleDetails>,
) -> Result<(), AppError> {
    let Some((from, to)) = changed_days(old, new) else {
        return Ok(());
    };
    let him = std::slice::from_ref(facts);
    guard_past(module, tx, caller, him, from).await?;
    // With hours per week the last days may stand in the next month, which can be locked too (q1032-6).
    let to = schedules.last_changed(tx, him, to).await?;
    let today = module.today();
    if old.is_some_and(|rule| rule.effective_from.as_naive() < today) {
        // Open ends: no month is locked after this day.
        let last = to.or_else(|| NaiveDate::from_ymd_opt(9999, 12, 31));
        let last = last.ok_or_else(AppError::internal)?;
        if last >= today {
            refuse_locked_days(module, tx, him, from.max(today), last).await?;
        }
    }
    refuse_confirmed_days(tx, Affected::Employees(him), from, to).await?;
    module
        .payroll_locks
        .attendance_changed(tx, facts.id, from, to)
        .await
}

/// Everybody who writes a rule of `employee` waits here for the one before, before any of them is read: otherwise two writers
/// could save both exemptions for one day, and he would lose the overtime of a day that is not judged (q1032-2). Taken before
/// the row of a rule is locked; a batch takes its locks in the order of the ids.
async fn lock_rules(tx: &mut TenantTx, employee: Uuid) -> Result<(), AppError> {
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended('time.employee_rule:' || $1::text || ':' || $2::text, 0))",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("lock the rules of an employee"))?;
    Ok(())
}

/// The rule `id`, held, with the lock of [`lock_rules`].
async fn hold(tx: &mut TenantTx, id: Uuid) -> Result<EmployeeRule, AppError> {
    let employee: Option<Uuid> = sqlx::query_scalar(
        "SELECT employee_id FROM time_employee_rules WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find the employee of a rule"))?;
    lock_rules(tx, employee.ok_or_else(AppError::not_found)?).await?;
    find(tx, id).await?.ok_or_else(AppError::not_found)
}

/// The employee, when the caller may manage his special cases. 403 OWN_RECORD: nobody gives himself an exemption, changes it or
/// takes it back; the account owner may, as on the sheet (q1032-4). `exemption`: the rule is one of the two, before or after.
async fn managed(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    employee: Uuid,
    exemption: bool,
) -> Result<EmployeeFacts, AppError> {
    let facts = require_on_employee(tx, caller, EXEMPTION_MANAGE, employee).await?;
    let own = facts.membership_id == Some(caller.principal.membership_id);
    if exemption && own && !is_owner(tx, caller).await? {
        return Err(own_record("employee_id"));
    }
    Ok(facts)
}

/// 400 EXEMPTION_TWICE when another rule of his has the other exemption on one of the days of `details`. Under [`lock_rules`].
async fn refuse_twice(
    tx: &mut TenantTx,
    employee: Uuid,
    except: Option<Uuid>,
    details: &EmployeeRuleDetails,
) -> Result<(), AppError> {
    if !details.exempts() {
        return Ok(());
    }
    let twice: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM time_employee_rules WHERE tenant_id = $1 AND employee_id = $2 \
         AND ($3::uuid IS NULL OR id <> $3) AND CASE WHEN $4 THEN deduction_exempt ELSE punch_exempt END \
         AND ($6::date IS NULL OR effective_from <= $6) AND (effective_to IS NULL OR effective_to >= $5))",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee)
    .bind(except)
    .bind(details.punch_exempt)
    .bind(details.effective_from.as_naive())
    .bind(details.effective_to.map(|to| to.as_naive()))
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("find the other exemption of an employee"))?;
    if twice {
        let field = if details.punch_exempt {
            "punch_exempt"
        } else {
            "deduction_exempt"
        };
        return Err(invalid(field, EXEMPTION_TWICE));
    }
    Ok(())
}

/// Needs `time.exemption.manage` on the employee. Audited.
pub async fn create(
    module: &Attendance,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &EmployeeRuleInput,
) -> Result<EmployeeRule, AppError> {
    let details = input.details();
    let text = check(&details)?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let employee = input.employee_id;
    lock_rules(&mut tx, employee).await?;
    let schedules = &mut Schedules::default();
    let rule = (&details, text);
    let created = create_in(module, &mut tx, caller, meta, (employee, schedules), rule).await?;
    tx.commit().await?;
    Ok(created)
}

/// [`create`] in the caller's transaction and under [`lock_rules`], for a rule that was checked. A refusal leaves nothing behind.
async fn create_in(
    module: &Attendance,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    (employee, schedules): (Uuid, &mut Schedules),
    (details, text): (&EmployeeRuleDetails, Option<String>),
) -> Result<EmployeeRule, AppError> {
    let facts = managed(tx, caller, employee, details.exempts()).await?;
    refuse_twice(tx, employee, None, details).await?;
    guard_changed(module, tx, caller, (&facts, schedules), None, Some(details)).await?;
    let row: RuleTuple = sqlx::query_as(concat!(
        "INSERT INTO time_employee_rules (tenant_id, employee_id, punch_exempt, deduction_exempt, ramadan_reduced, \
         effective_from, effective_to, reason_code, reason_text) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) RETURNING ",
        rule_columns!()
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(employee)
    .bind(details.punch_exempt)
    .bind(details.deducts_nothing())
    .bind(details.ramadan_reduced)
    .bind(details.effective_from.as_naive())
    .bind(details.effective_to.map(|d| d.as_naive()))
    .bind(details.reason_code.db_value())
    .bind(text)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("insert employee rule"))?;
    let created = to_rule(row)?;
    let after = Some(audit_of(&created));
    audit_rule(tx, caller, meta, RULE_CREATE, &created, None, after).await?;
    Ok(created)
}

/// Needs `time.exemption.manage` on the employee. Audited.
pub async fn update(
    module: &Attendance,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
    details: &EmployeeRuleDetails,
) -> Result<EmployeeRule, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, EXEMPTION_MANAGE).await?;
    let before = hold(&mut tx, id).await?;
    let schedules = &mut Schedules::default();
    let updated = update_in(module, &mut tx, caller, meta, (&before, schedules), details).await?;
    tx.commit().await?;
    Ok(updated)
}

/// [`update`] in the caller's transaction, for a rule that [`hold`] gave. A refusal leaves nothing behind.
async fn update_in(
    module: &Attendance,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    (before, schedules): (&EmployeeRule, &mut Schedules),
    details: &EmployeeRuleDetails,
) -> Result<EmployeeRule, AppError> {
    let details = &EmployeeRuleDetails {
        deduction_exempt: details.deduction_exempt.or(Some(before.deduction_exempt)),
        ..details.clone()
    };
    let exemption = before.exempts() || details.exempts();
    let facts = managed(tx, caller, before.employee_id, exemption).await?;
    let text = check(details)?;
    refuse_twice(tx, before.employee_id, Some(before.id), details).await?;
    let person = (&facts, schedules);
    guard_changed(module, tx, caller, person, Some(before), Some(details)).await?;
    let row: RuleTuple = sqlx::query_as(concat!(
        "UPDATE time_employee_rules SET punch_exempt = $3, deduction_exempt = $4, ramadan_reduced = $5, effective_from = $6, \
         effective_to = $7, reason_code = $8, reason_text = $9 WHERE tenant_id = $1 AND id = $2 RETURNING ",
        rule_columns!()
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(before.id)
    .bind(details.punch_exempt)
    .bind(details.deducts_nothing())
    .bind(details.ramadan_reduced)
    .bind(details.effective_from.as_naive())
    .bind(details.effective_to.map(|d| d.as_naive()))
    .bind(details.reason_code.db_value())
    .bind(text)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("update employee rule"))?;
    let updated = to_rule(row)?;
    let (old, new) = (Some(audit_of(before)), Some(audit_of(&updated)));
    audit_rule(tx, caller, meta, RULE_UPDATE, &updated, old, new).await?;
    Ok(updated)
}

/// Needs `time.exemption.manage` on the employee. Audited.
pub async fn delete(
    module: &Attendance,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    id: Uuid,
) -> Result<(), AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, EXEMPTION_MANAGE).await?;
    let before = hold(&mut tx, id).await?;
    let facts = managed(&mut tx, caller, before.employee_id, before.exempts()).await?;
    let person = (&facts, &mut Schedules::default());
    guard_changed(module, &mut tx, caller, person, Some(&before), None).await?;
    sqlx::query("DELETE FROM time_employee_rules WHERE tenant_id = $1 AND id = $2")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(query_failed("delete employee rule"))?;
    let old = Some(audit_of(&before));
    audit_rule(&mut tx, caller, meta, RULE_DELETE, &before, old, None).await?;
    tx.commit().await?;
    Ok(())
}

// --- several at once (T-0284) ---------------------------------------------------------------------

/// What a refusal of one employee or rule is called in a batch; any other error ends the whole call.
fn refusal_of(error: &AppError, whole_company: bool) -> Option<RuleRefusalCode> {
    let detail = error.details.first().map(|detail| detail.code.as_str());
    match (error.code, detail) {
        (ErrorCode::NotFound, _) if whole_company => Some(RuleRefusalCode::NotFound),
        (_, Some("OWN_RECORD")) => Some(RuleRefusalCode::OwnRecord),
        (_, Some("PAST_DATE")) => Some(RuleRefusalCode::PastNotAllowed),
        (ErrorCode::NotFound | ErrorCode::Forbidden, _) => Some(RuleRefusalCode::OutOfReach),
        (_, Some("PAYROLL_LOCKED")) => Some(RuleRefusalCode::PayrollLocked),
        (_, Some("PAYROLL_BUSY")) => Some(RuleRefusalCode::PayrollBusy),
        (_, Some("SHEET_CONFIRMED")) => Some(RuleRefusalCode::SheetConfirmed),
        (_, Some(EXEMPTION_TWICE)) => Some(RuleRefusalCode::ExemptionTwice),
        _ => None,
    }
}

fn check_ids(field: &str, ids: &[Uuid]) -> Result<(), AppError> {
    match ids.len() {
        0 => Err(invalid(field, "REQUIRED")),
        found if found > MAX_BATCH => Err(invalid(field, "TOO_MANY")),
        _ => Ok(()),
    }
}

/// The answers collected so far.
#[derive(Default)]
struct Answers {
    seen: HashSet<Uuid>,
    rows: Vec<EmployeeRuleBatchRow>,
}

impl Answers {
    fn push(&mut self, id: Uuid, answer: Result<EmployeeRule, RuleRefusalCode>) {
        let (rule, code) = match answer {
            Ok(rule) => (Some(rule), None),
            Err(code) => (None, Some(code)),
        };
        self.rows.push(EmployeeRuleBatchRow { id, rule, code });
    }

    /// Whether `id` came before in this call; then it is answered here.
    fn repeated(&mut self, id: Uuid) -> bool {
        let repeated = !self.seen.insert(id);
        if repeated {
            self.push(id, Err(RuleRefusalCode::Duplicate));
        }
        repeated
    }

    fn done(self) -> Result<EmployeeRuleBatchResult, AppError> {
        let count = |n: usize| i64::try_from(n).map_err(|_| AppError::internal());
        let done = count(self.rows.iter().filter(|row| row.rule.is_some()).count())?;
        Ok(EmployeeRuleBatchResult {
            done,
            refused: count(self.rows.len())? - done,
            results: self.rows,
        })
    }
}

/// The same rule for several employees, each checked and answered as by [`create`]: every refusal comes before the first write
/// for him, so the good ones are kept in one transaction. Every rule is audited.
pub async fn create_many(
    module: &Attendance,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &EmployeeRuleBatchInput,
) -> Result<EmployeeRuleBatchResult, AppError> {
    check_ids("employee_ids", &input.employee_ids)?;
    let text = check(&input.rule)?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let whole_company = caller.grants(&mut tx, EXEMPTION_MANAGE).await?.has_all();
    let in_order: BTreeSet<Uuid> = input.employee_ids.iter().copied().collect();
    for employee in in_order {
        lock_rules(&mut tx, employee).await?;
    }
    let mut schedules = Schedules::default();
    let mut answers = Answers::default();
    for &employee in &input.employee_ids {
        if answers.repeated(employee) {
            continue;
        }
        let rule = (&input.rule, text.clone());
        let person = (employee, &mut schedules);
        let answer = match create_in(module, &mut tx, caller, meta, person, rule).await {
            Ok(created) => Ok(created),
            Err(error) => Err(refusal_of(&error, whole_company).ok_or(error)?),
        };
        answers.push(employee, answer);
    }
    tx.commit().await?;
    answers.done()
}

/// Ends several rules on one day, each checked and answered as by [`update`]. None gets longer. Every change is audited.
pub async fn end_many(
    module: &Attendance,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &EmployeeRuleEndInput,
) -> Result<EmployeeRuleBatchResult, AppError> {
    check_ids("rule_ids", &input.rule_ids)?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let whole_company = caller.grants(&mut tx, EXEMPTION_MANAGE).await?.has_all();
    let employees: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT employee_id FROM time_employee_rules WHERE tenant_id = $1 AND id = ANY($2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&input.rule_ids)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("find the employees of a batch"))?;
    for employee in employees.into_iter().collect::<BTreeSet<_>>() {
        lock_rules(&mut tx, employee).await?;
    }
    let mut schedules = Schedules::default();
    let mut answers = Answers::default();
    for &id in &input.rule_ids {
        if answers.repeated(id) {
            continue;
        }
        let rule = (id, &mut schedules);
        let answer = match end_one(module, &mut tx, caller, meta, rule, input.effective_to).await {
            Ok(answer) => answer,
            Err(error) => Err(refusal_of(&error, whole_company).ok_or(error)?),
        };
        answers.push(id, answer);
    }
    tx.commit().await?;
    answers.done()
}

async fn end_one(
    module: &Attendance,
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    (id, schedules): (Uuid, &mut Schedules),
    last: CivilDate,
) -> Result<Result<EmployeeRule, RuleRefusalCode>, AppError> {
    let before = hold(tx, id).await?;
    // Before anything about the rule is said.
    managed(tx, caller, before.employee_id, before.exempts()).await?;
    if last.as_naive() < before.effective_from.as_naive() {
        return Ok(Err(RuleRefusalCode::EndsBeforeItBegins));
    }
    if before
        .effective_to
        .is_some_and(|to| to.as_naive() <= last.as_naive())
    {
        return Ok(Err(RuleRefusalCode::AlreadyEnded));
    }
    let details = EmployeeRuleDetails {
        punch_exempt: before.punch_exempt,
        deduction_exempt: Some(before.deduction_exempt),
        ramadan_reduced: before.ramadan_reduced,
        effective_from: before.effective_from,
        effective_to: Some(last),
        reason_code: before.reason_code,
        reason_text: before.reason_text.clone(),
    };
    update_in(module, tx, caller, meta, (&before, schedules), &details)
        .await
        .map(Ok)
}

/// Never the free-text reason.
fn audit_of(rule: &EmployeeRule) -> Value {
    json!({
        "employee_id": rule.employee_id, "punch_exempt": rule.punch_exempt,
        "deduction_exempt": rule.deduction_exempt,
        "ramadan_reduced": rule.ramadan_reduced, "effective_from": rule.effective_from,
        "effective_to": rule.effective_to, "reason_code": rule.reason_code,
    })
}

async fn audit_rule(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    action: Action,
    rule: &EmployeeRule,
    before: Option<Value>,
    after: Option<Value>,
) -> Result<(), AppError> {
    audit::record(
        tx,
        &audit::Actor::from_principal(&caller.principal),
        meta,
        audit::AuditEvent {
            action,
            entity_type: "time_employee_rule",
            entity_id: Some(rule.id),
            before,
            after,
        },
    )
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, m, d).unwrap()
    }

    fn details(from: NaiveDate, to: Option<NaiveDate>) -> EmployeeRuleDetails {
        EmployeeRuleDetails {
            punch_exempt: true,
            deduction_exempt: None,
            ramadan_reduced: false,
            effective_from: CivilDate::from_naive(from),
            effective_to: to.map(CivilDate::from_naive),
            reason_code: RuleReason::Field,
            reason_text: None,
        }
    }

    fn rule(from: NaiveDate, to: Option<NaiveDate>) -> EmployeeRule {
        let details = details(from, to);
        EmployeeRule {
            id: Uuid::from_u128(1),
            employee_id: Uuid::from_u128(2),
            punch_exempt: details.punch_exempt,
            deduction_exempt: details.deducts_nothing(),
            ramadan_reduced: details.ramadan_reduced,
            effective_from: details.effective_from,
            effective_to: details.effective_to,
            reason_code: details.reason_code,
            reason_text: details.reason_text,
        }
    }

    /// T-0289: what is asked about the past and the confirmed sheets is asked about these days only.
    #[test]
    fn only_the_days_judged_by_another_rule_change() {
        let (start, june, july) = (day(1, 5), day(6, 10), day(7, 1));
        let changed = |old_to, new_to| {
            changed_days(Some(&rule(start, old_to)), Some(&details(start, new_to)))
        };
        // It ends: from the day after the new end on.
        assert_eq!(changed(None, Some(june)), Some((day(6, 11), None)));
        assert_eq!(
            changed(Some(july), Some(june)),
            Some((day(6, 11), Some(july)))
        );
        // It goes on longer: from the day after the old end on.
        assert_eq!(
            changed(Some(june), Some(july)),
            Some((day(6, 11), Some(july)))
        );
        assert_eq!(changed(Some(june), None), Some((day(6, 11), None)));
        // Only the reason.
        assert_eq!(changed(Some(june), Some(june)), None);
        assert_eq!(changed(None, None), None);
        // Another kind or another start: every day of both.
        let other = EmployeeRuleDetails {
            ramadan_reduced: true,
            ..details(start, Some(june))
        };
        let whole = Some((start, Some(july)));
        assert_eq!(
            changed_days(Some(&rule(start, Some(july))), Some(&other)),
            whole
        );
        let later = details(day(3, 1), Some(june));
        assert_eq!(
            changed_days(Some(&rule(start, Some(july))), Some(&later)),
            whole
        );
        // A new rule and a deleted one.
        assert_eq!(
            changed_days(None, Some(&later)),
            Some((day(3, 1), Some(june)))
        );
        assert_eq!(
            changed_days(Some(&rule(start, None)), None),
            Some((start, None))
        );
    }
}
