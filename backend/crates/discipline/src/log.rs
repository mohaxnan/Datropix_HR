//! The log of violations (T-0299): every violation of the people the reader may read (`discipline.violation.read`, per
//! person), searched, filtered, sorted and counted, and the place of one of them in that same list. One function decides
//! what is in the list and in which order ([`found`]); the page, the counts, the total, previous and next all come from it,
//! so none of them tells of a violation out of reach.
//!
//! A reader's own violations are left out unless he may also record on himself, the rule of the other HR views
//! (`violations::forbid_self_read`), and so are those he was not told of, whatever he may do; nobody reads the investigation notes
//! here.

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap};

use access::{Caller, Target};
use chrono::NaiveDate;
use db::TenantTx;
use kernel::{AppError, CivilDate, EmployeeRef, Money, PageInfo, PageRequest, Timestamp};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::exemptions::{self, ViolationExemption};
use crate::objections::{self, ObjectionStatus};
use crate::rules::Penalty;
use crate::severities::{self, ViolationSeverity};
use crate::violations::{
    DeductionStatus, Violation, ViolationStatus, forbid_self_read, forbid_untold, load, load_many,
};
use crate::{
    Discipline, VIOLATION_READ, VIOLATION_RECORD, invalid, query_failed, require_on_employee,
};

const Q_MAX: usize = 100;
/// Search hits by name: more people than any company has.
const NAMES_MAX: i64 = 100_000;

/// OPEN: waits for the approval of its penalty, or the objection of the employee is open. EXEMPTED: exempted, or his
/// objection was accepted. EXPIRED: approved, and so long ago that it no longer counts as an earlier violation (T-0327); what
/// was taken stays taken. CLOSED: every other one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ViolationLogState {
    Open,
    Closed,
    Exempted,
    Expired,
}

/// Where the telling of a violation stands that HR has still to tell the employee of (company setting `discipline.tell_by_task`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ViolationTelling {
    /// Nobody told him yet; he finds nothing of it.
    ToTell,
    /// The same, and no task to tell him is open: nobody but himself would have got it.
    NobodyToTell,
}

/// `None`: he knows of it, or it was decided before anybody told him.
fn telling_of(violation: &Violation) -> Option<ViolationTelling> {
    if !violation.untold() || violation.status != ViolationStatus::PendingApproval {
        None
    } else if violation.case.nobody_to_tell {
        Some(ViolationTelling::NobodyToTell)
    } else {
        Some(ViolationTelling::ToTell)
    }
}

/// The state of a violation: an open objection opens also a case he was exempted from. `expired`: the last day it counts has
/// passed.
pub fn state_of(
    status: ViolationStatus,
    objection: Option<ObjectionStatus>,
    exempted: bool,
    expired: bool,
) -> ViolationLogState {
    if status == ViolationStatus::PendingApproval || objection == Some(ObjectionStatus::Submitted) {
        ViolationLogState::Open
    } else if exempted || objection == Some(ObjectionStatus::Accepted) {
        ViolationLogState::Exempted
    } else if expired {
        ViolationLogState::Expired
    } else {
        ViolationLogState::Closed
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ViolationLogSort {
    #[default]
    Number,
    OccurredOn,
    NameAr,
    NameEn,
    Severity,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "UPPERCASE")]
pub enum ViolationLogOrder {
    Asc,
    #[default]
    Desc,
}

/// What the reader looks for; everything unset = every violation in reach.
#[derive(Debug, Clone, Default)]
pub struct ViolationLogFilter {
    /// Part of the name or the employee number, or the number of the violation.
    pub q: Option<String>,
    pub state: Option<ViolationLogState>,
    pub category: Option<String>,
    pub severity: Option<ViolationSeverity>,
    pub employee_id: Option<Uuid>,
    pub from: Option<CivilDate>,
    pub to: Option<CivilDate>,
    pub sort: ViolationLogSort,
    pub order: ViolationLogOrder,
}

/// One violation in the log.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ViolationLogEntry {
    pub id: Uuid,
    pub number: i64,
    pub employee: EmployeeRef,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub job_title_ar: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub job_title_en: Option<String>,
    pub violation_code: String,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub violation_name_ar: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub violation_name_en: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub category: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub severity: Option<ViolationSeverity>,
    pub occurred_on: CivilDate,
    #[cfg_attr(
        feature = "openapi",
        schema(required = true, pattern = r"^([01][0-9]|2[0-3]):[0-5][0-9]$")
    )]
    pub occurred_time: Option<String>,
    pub created_at: Timestamp,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub reporter: Option<EmployeeRef>,
    pub prior_count: i32,
    pub occurrence: i32,
    pub penalty: Penalty,
    pub status: ViolationStatus,
    pub state: ViolationLogState,
    pub deduction_status: DeductionStatus,
    pub deduction_amount: Money,
    pub deducted_amount: Money,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub objection_status: Option<ObjectionStatus>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub exempted_at: Option<Timestamp>,
    pub attachment_owner_id: Uuid,
    pub attachment_count: i64,
    /// The last day it counts as an earlier violation; null while it does not count.
    pub expires_on: Option<CivilDate>,
    /// It waits for its decision and the employee does not know of it: HR has still to tell him. Null otherwise.
    pub telling: Option<ViolationTelling>,
}

/// How many fit the filters, whatever `state` was asked for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ViolationLogCounts {
    pub open: i64,
    pub closed: i64,
    pub exempted: i64,
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub expired: i64,
    pub all: i64,
}

/// How many violations of one category fit the filters, whatever `state` was asked for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ViolationCategoryCount {
    /// Null: the rule of the violation is gone.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub category: Option<String>,
    pub count: i64,
}

/// One page of the violation log.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ViolationLogPage {
    pub items: Vec<ViolationLogEntry>,
    pub counts: ViolationLogCounts,
    /// Only the categories with a violation, the most first.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub by_category: Vec<ViolationCategoryCount>,
    pub total: i64,
    pub page: PageInfo,
}

/// The place of a violation in the list with the filters and the order asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ViolationLogPosition {
    /// 1 = the first of the list.
    pub number: i64,
    pub total: i64,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub previous_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub next_id: Option<Uuid>,
}

/// One violation of the log.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ViolationLogDetail {
    pub entry: ViolationLogEntry,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub position: Option<ViolationLogPosition>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub exemption: Option<ViolationExemption>,
    pub shared_with_employee: bool,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub report_id: Option<Uuid>,
    pub can_exempt: bool,
    /// HR has still to tell him of it, and the caller may say that he did (`POST /v1/discipline/violations/{id}/told`). False after the 30th day
    /// since the company learned of it (Labour Law Art. 69).
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub can_tell: bool,
    pub exempt_taken_amount: Money,
}

/// The list: needs `discipline.violation.read` at any reach. 400 `q` TOO_LONG, `to` BEFORE_FROM, `cursor` INVALID_VALUE.
pub async fn list(
    module: &Discipline,
    caller: &Caller<'_>,
    filter: &ViolationLogFilter,
    page: &PageRequest,
) -> Result<ViolationLogPage, AppError> {
    let after = page
        .cursor
        .as_deref()
        .map(|text| Uuid::try_parse(text).map_err(|_| invalid("cursor", "INVALID_VALUE")))
        .transpose()?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let today = module.today();
    let list = found(&mut tx, caller, filter, today).await?;
    // The cursor is the last violation of the page before: it goes on behind it, also when new ones came in.
    let start = match after {
        None => 0,
        Some(last) => {
            1 + list
                .keys
                .iter()
                .position(|key| key.id == last)
                .ok_or_else(|| invalid("cursor", "INVALID_VALUE"))?
        }
    };
    let limit = usize::try_from(page.limit).unwrap_or(usize::MAX);
    let ids: Vec<Uuid> = list
        .keys
        .iter()
        .skip(start)
        .take(limit)
        .map(|key| key.id)
        .collect();
    let more = list.keys.len() > start + ids.len();
    let violations = load_many(&mut tx, &ids).await?;
    let items = entries_of(&mut tx, violations, today).await?;
    tx.commit().await?;
    let page = match ids.last().filter(|_| more) {
        Some(last) => {
            PageInfo::more(last.simple().to_string()).map_err(|_| AppError::internal())?
        }
        None => PageInfo::last(),
    };
    Ok(ViolationLogPage {
        items,
        counts: list.counts,
        by_category: list.by_category,
        total: count(list.keys.len()),
        page,
    })
}

/// One violation with its place in the list of `filter`. The rights of `violations::get`.
pub async fn get(
    module: &Discipline,
    caller: &Caller<'_>,
    id: Uuid,
    filter: &ViolationLogFilter,
) -> Result<ViolationLogDetail, AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.grants(&mut tx, VIOLATION_READ).await?;
    let violation = load(&mut tx, id).await?.ok_or_else(AppError::not_found)?;
    forbid_untold(&mut tx, caller, &violation).await?;
    require_on_employee(&mut tx, caller, VIOLATION_READ, violation.employee_id).await?;
    forbid_self_read(&mut tx, caller, violation.employee_id).await?;
    let today = module.today();
    let keys = found(&mut tx, caller, filter, today).await?.keys;
    let position = keys
        .iter()
        .position(|key| key.id == id)
        .map(|at| ViolationLogPosition {
            number: count(at + 1),
            total: count(keys.len()),
            previous_id: at
                .checked_sub(1)
                .and_then(|at| keys.get(at))
                .map(|key| key.id),
            next_id: keys.get(at + 1).map(|key| key.id),
        });
    let mut exemption = exemptions::of_violation(&mut tx, id).await?;
    let me = caller.principal.membership_id;
    if people::directory::employee_of_membership(&mut tx, me).await? == Some(violation.employee_id)
        && let Some(exemption) = exemption.as_mut()
    {
        exemption.reason = None;
    }
    let can_tell = crate::case::may_tell(&mut tx, caller, &violation, today).await?;
    let can_exempt = exemptions::may_exempt(&mut tx, caller, &violation).await?;
    let taken = if can_exempt {
        exemptions::taken_of(&violation)
    } else {
        0
    };
    let shared_with_employee = violation.case.shared;
    let report_id = violation.case.report_id;
    let entry = entries_of(&mut tx, vec![violation], today)
        .await?
        .pop()
        .ok_or_else(AppError::internal)?;
    tx.commit().await?;
    Ok(ViolationLogDetail {
        entry,
        position,
        exemption,
        shared_with_employee,
        report_id,
        can_exempt,
        can_tell,
        exempt_taken_amount: Money::from_halalas(taken),
    })
}

// --- the list -------------------------------------------------------------------------------------

/// What the list is sorted and counted by.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Key {
    id: Uuid,
    employee_id: Uuid,
    number: i64,
    occurred_on: NaiveDate,
    /// The place of its severity in the order of the company; two in the same place by their code.
    severity: Option<(i32, ViolationSeverity)>,
}

struct Found {
    /// With the state asked for, in the order asked for.
    keys: Vec<Key>,
    counts: ViolationLogCounts,
    by_category: Vec<ViolationCategoryCount>,
}

fn count(of: usize) -> i64 {
    i64::try_from(of).unwrap_or(i64::MAX)
}

/// Whose violations a reader sees.
struct Reach {
    /// `None` = everybody.
    people: Option<Vec<Uuid>>,
    /// He himself.
    own: Option<Uuid>,
    /// None of his own; else those he was told of.
    without_own: bool,
}

/// The people whose violations `caller` reads.
async fn reach(tx: &mut TenantTx, caller: &Caller<'_>) -> Result<Reach, AppError> {
    let grants = caller.grants(tx, VIOLATION_READ).await?;
    let own = people::directory::employee_of_membership(tx, caller.principal.membership_id).await?;
    let without_own = match own {
        Some(own) => !crate::holds_on(tx, caller, VIOLATION_RECORD, own).await?,
        None => false,
    };
    if grants.has_all() {
        return Ok(Reach {
            people: None,
            own,
            without_own,
        });
    }
    let with_violations: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT employee_id FROM discipline_violations WHERE tenant_id = $1",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list employees with violations"))?;
    let subjects = people::directory::subjects_of(tx, &with_violations).await?;
    let covered = subjects
        .into_iter()
        .filter(|(_, subject)| grants.covers(&caller.principal, &Target::Subject(subject.clone())))
        .map(|(id, _)| id)
        .collect();
    Ok(Reach {
        people: Some(covered),
        own,
        without_own,
    })
}

/// One row of the list as the database answers it.
#[derive(sqlx::FromRow)]
struct Row {
    id: Uuid,
    employee_id: Uuid,
    number: i64,
    occurred_on: NaiveDate,
    severity: Option<String>,
    severity_position: Option<i32>,
    category: Option<String>,
    status: String,
    objection: Option<String>,
    exempted: bool,
    expires_on: Option<NaiveDate>,
}

/// Has a violation whose last day is `expires_on` expired on `today`?
fn expired(expires_on: Option<NaiveDate>, today: NaiveDate) -> bool {
    expires_on.is_some_and(|last| last < today)
}

async fn found(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    filter: &ViolationLogFilter,
    today: NaiveDate,
) -> Result<Found, AppError> {
    let reach = reach(tx, caller).await?;
    let text = filter.q.as_deref().map(str::trim).filter(|q| !q.is_empty());
    if text.is_some_and(|text| text.chars().count() > Q_MAX) {
        return Err(invalid("q", "TOO_LONG"));
    }
    if filter
        .from
        .zip(filter.to)
        .is_some_and(|(from, to)| to < from)
    {
        return Err(invalid("to", "BEFORE_FROM"));
    }
    let named = match text {
        Some(text) => people::insights::ids_matching_name(tx, text, NAMES_MAX).await?,
        None => Vec::new(),
    };
    let rows: Vec<Row> = sqlx::query_as(concat!(
        "SELECT v.id, v.employee_id, v.number, v.occurred_on, v.severity, s.position AS severity_position, t.category, \
         v.status, o.status AS objection, x.violation_id IS NOT NULL AS exempted, ",
        crate::violations::expires_on!(),
        " AS expires_on \
         FROM discipline_violations v \
         LEFT JOIN discipline_severities s ON s.tenant_id = v.tenant_id AND s.code = v.severity \
         LEFT JOIN discipline_violation_types t ON t.tenant_id = v.tenant_id AND t.code = v.violation_code \
         LEFT JOIN discipline_objections o ON o.tenant_id = v.tenant_id AND o.violation_id = v.id \
         LEFT JOIN discipline_exemptions x ON x.tenant_id = v.tenant_id AND x.violation_id = v.id \
         WHERE v.tenant_id = $1 AND ($2::uuid[] IS NULL OR v.employee_id = ANY($2)) \
           AND NOT (v.employee_id IS NOT DISTINCT FROM $3 AND ($11 OR (v.tell_by_task AND v.told_at IS NULL))) AND ($4::uuid IS NULL OR v.employee_id = $4) \
           AND ($5::text IS NULL OR t.category = $5) AND ($6::text IS NULL OR v.severity = $6) \
           AND ($7::date IS NULL OR v.occurred_on >= $7) AND ($8::date IS NULL OR v.occurred_on <= $8) \
           AND ($9::text IS NULL OR v.number::text = ltrim($9, '#') OR v.employee_id = ANY($10))",
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(reach.people)
    .bind(reach.own)
    .bind(filter.employee_id)
    .bind(&filter.category)
    .bind(filter.severity.as_ref().map(ViolationSeverity::as_str))
    .bind(filter.from.map(|day| day.as_naive()))
    .bind(filter.to.map(|day| day.as_naive()))
    .bind(text)
    .bind(named)
    .bind(reach.without_own)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list the violation log"))?;
    let mut counts = ViolationLogCounts::default();
    let mut keys = Vec::with_capacity(rows.len());
    let mut categories: BTreeMap<Option<String>, i64> = BTreeMap::new();
    for row in rows {
        let status = ViolationStatus::from_db(&row.status).ok_or_else(AppError::internal)?;
        let objection = row
            .objection
            .as_deref()
            .map(|text| ObjectionStatus::from_db(text).ok_or_else(AppError::internal))
            .transpose()?;
        let state = state_of(
            status,
            objection,
            row.exempted,
            expired(row.expires_on, today),
        );
        counts.all += 1;
        *categories.entry(row.category).or_default() += 1;
        match state {
            ViolationLogState::Open => counts.open += 1,
            ViolationLogState::Closed => counts.closed += 1,
            ViolationLogState::Exempted => counts.exempted += 1,
            ViolationLogState::Expired => counts.expired += 1,
        }
        if filter.state.is_none_or(|wanted| wanted == state) {
            keys.push(Key {
                id: row.id,
                employee_id: row.employee_id,
                number: row.number,
                occurred_on: row.occurred_on,
                severity: row.severity.map(|code| {
                    let place = row
                        .severity_position
                        .unwrap_or_else(|| severities::default_position(&code));
                    (place, ViolationSeverity::new(code))
                }),
            });
        }
    }
    let names = match filter.sort {
        ViolationLogSort::NameAr | ViolationLogSort::NameEn => {
            let people: Vec<Uuid> = keys.iter().map(|key| key.employee_id).collect();
            people::insights::employee_refs(tx, &people)
                .await?
                .into_iter()
                .map(|person| {
                    let name = if filter.sort == ViolationLogSort::NameAr {
                        person.full_name_ar
                    } else {
                        person.full_name_en.to_lowercase()
                    };
                    (person.id, name)
                })
                .collect()
        }
        _ => HashMap::new(),
    };
    keys.sort_by(|a, b| compare(a, b, filter.sort, filter.order, &names));
    let mut by_category: Vec<ViolationCategoryCount> = categories
        .into_iter()
        .map(|(category, count)| ViolationCategoryCount { category, count })
        .collect();
    // Stable: equal ones stay in the order of their codes.
    by_category.sort_by_key(|one| std::cmp::Reverse(one.count));
    Ok(Found {
        keys,
        counts,
        by_category,
    })
}

/// Equal ones by their number, in the same direction; violations without a severity last either way.
fn compare(
    a: &Key,
    b: &Key,
    sort: ViolationLogSort,
    order: ViolationLogOrder,
    names: &HashMap<Uuid, String>,
) -> Ordering {
    let turned = |one: Ordering| match order {
        ViolationLogOrder::Asc => one,
        ViolationLogOrder::Desc => one.reverse(),
    };
    let first = match sort {
        ViolationLogSort::Number => Ordering::Equal,
        ViolationLogSort::OccurredOn => turned(a.occurred_on.cmp(&b.occurred_on)),
        ViolationLogSort::NameAr | ViolationLogSort::NameEn => {
            turned(names.get(&a.employee_id).cmp(&names.get(&b.employee_id)))
        }
        ViolationLogSort::Severity => match (&a.severity, &b.severity) {
            (Some(a), Some(b)) => turned((a.0, a.1.as_str()).cmp(&(b.0, b.1.as_str()))),
            (a, b) => b.is_some().cmp(&a.is_some()),
        },
    };
    first.then_with(|| turned(a.number.cmp(&b.number)))
}

/// The record its files are under: the report it came from, else the violation.
fn files_of(violation: &Violation) -> Uuid {
    violation.case.report_id.unwrap_or(violation.id)
}

async fn entries_of(
    tx: &mut TenantTx,
    violations: Vec<Violation>,
    today: NaiveDate,
) -> Result<Vec<ViolationLogEntry>, AppError> {
    let people: Vec<Uuid> = violations.iter().map(|v| v.employee_id).collect();
    let refs: HashMap<Uuid, EmployeeRef> = people::insights::employee_refs(tx, &people)
        .await?
        .into_iter()
        .map(|person| (person.id, person))
        .collect();
    let titles = people::placements::job_titles_of(tx, &people).await?;
    let mut recorders: HashMap<Uuid, Uuid> = HashMap::new();
    for v in &violations {
        // Rows recorded before T-0142 name nobody: who sent the penalty for approval recorded it.
        let recorder = match v.case.recorded_by {
            Some(recorder) => Some(recorder),
            None => objections::recorder_of(tx, v.id).await?,
        };
        if let Some(recorder) = recorder {
            recorders.insert(v.id, recorder);
        }
    }
    let members: Vec<Uuid> = recorders.values().copied().collect();
    let reporters = people::insights::refs_by_employee_or_membership(tx, &members).await?;
    let ids: Vec<Uuid> = violations.iter().map(files_of).collect();
    let files =
        files::lifecycle::count_of_records(tx, crate::attachments::OWNER_TYPE, &ids).await?;
    violations
        .into_iter()
        .map(|v| {
            let title = titles.get(&v.employee_id);
            Ok(ViolationLogEntry {
                employee: refs
                    .get(&v.employee_id)
                    .cloned()
                    .ok_or_else(AppError::internal)?,
                job_title_ar: title.map(|title| title.0.clone()),
                job_title_en: title.and_then(|title| title.1.clone()),
                reporter: recorders
                    .get(&v.id)
                    .and_then(|who| reporters.get(who))
                    .cloned(),
                state: state_of(
                    v.status,
                    v.objection_status,
                    v.exempted_at.is_some(),
                    expired(v.expires_on.map(|day| day.as_naive()), today),
                ),
                telling: telling_of(&v),
                attachment_owner_id: files_of(&v),
                attachment_count: files.get(&files_of(&v)).map_or(0, |count| count.usable),
                id: v.id,
                number: v.case.number,
                violation_code: v.violation_code,
                violation_name_ar: v.violation_name_ar,
                violation_name_en: v.violation_name_en,
                category: v.case.category,
                severity: v.case.severity,
                occurred_on: v.occurred_on,
                occurred_time: v.case.occurred_time,
                created_at: v.created_at,
                prior_count: v.prior_count,
                occurrence: v.occurrence,
                penalty: v.penalty,
                status: v.status,
                deduction_status: v.deduction_status,
                deduction_amount: v.deduction_amount,
                deducted_amount: v.deducted_amount,
                objection_status: v.objection_status,
                exempted_at: v.exempted_at,
                expires_on: v.expires_on,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(number: i64, severity: Option<(i32, &str)>) -> Key {
        Key {
            id: Uuid::nil(),
            employee_id: Uuid::nil(),
            number,
            occurred_on: NaiveDate::from_ymd_opt(2027, 1, 1).unwrap(),
            severity: severity.map(|(place, code)| (place, ViolationSeverity::new(code))),
        }
    }

    fn sorted(mut keys: Vec<Key>, sort: ViolationLogSort, order: ViolationLogOrder) -> Vec<i64> {
        keys.sort_by(|a, b| compare(a, b, sort, order, &HashMap::new()));
        keys.into_iter().map(|key| key.number).collect()
    }

    #[test]
    fn a_violation_without_a_severity_comes_last_either_way() {
        let (high, low) = (Some((30, "HIGH")), Some((10, "LOW")));
        let keys = || vec![key(1, None), key(2, high), key(3, low), key(4, high)];
        let by = ViolationLogSort::Severity;
        assert_eq!(sorted(keys(), by, ViolationLogOrder::Desc), [4, 2, 3, 1]);
        assert_eq!(sorted(keys(), by, ViolationLogOrder::Asc), [3, 2, 4, 1]);
        let plain = ViolationLogSort::default();
        assert_eq!(
            sorted(keys(), plain, ViolationLogOrder::default()),
            [4, 3, 2, 1]
        );
    }

    #[test]
    fn the_state_follows_the_objection_first() {
        use ViolationLogState::{Closed, Exempted, Expired, Open};
        use ViolationStatus::{Approved, Cancelled, PendingApproval, Rejected};
        for (status, objection, exempted, state) in [
            (PendingApproval, None, false, Open),
            (Approved, None, false, Closed),
            (Approved, Some(ObjectionStatus::Submitted), false, Open),
            (Approved, Some(ObjectionStatus::Submitted), true, Open),
            (Approved, Some(ObjectionStatus::Accepted), false, Exempted),
            (Approved, Some(ObjectionStatus::Amended), false, Closed),
            (Approved, None, true, Exempted),
            (Rejected, None, false, Closed),
            (Cancelled, None, false, Closed),
        ] {
            assert_eq!(state_of(status, objection, exempted, false), state);
            // Expired, only what would be closed says so.
            let later = if state == Closed { Expired } else { state };
            assert_eq!(state_of(status, objection, exempted, true), later);
        }
    }

    #[test]
    fn a_violation_expires_the_day_after_its_last_one() {
        let day = |d| NaiveDate::from_ymd_opt(2027, 1, d).unwrap();
        assert!(!expired(None, day(2)));
        assert!(!expired(Some(day(2)), day(2)));
        assert!(expired(Some(day(1)), day(2)));
    }
}
