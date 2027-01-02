//! Confirming the sheet, opening it again, and its history (T-0149 part 2b, spec ux/15 §6.4, §6.5).
//!
//! A confirmation is ONE transaction: the legal entity's lock, the sheet row, the version, its days,
//! the pointer, the history entry, the audit event and the notices. Either all of it is there or
//! nothing. The caller must reach every person of the sheet.
//!
//! With the company setting `time.sheet_review_by_chain` on (T-0244 S6) the same call also sends the sheet to the
//! company's approval chain ([`super::review`]): the version is written and holds its numbers, but pay reads
//! the sheet as confirmed only once the request is approved.

use access::{AccessDenied, Caller, Grants};
use audit::{Action, RequestMeta};
use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, CivilDate, ErrorCode, Timestamp};
use people::directory::EmployeeFacts;
use serde_json::json;
use tenancy::settings::SheetOpenExceptionsRule;
use uuid::Uuid;

use super::days::{SheetDay, check_text};
use super::read::{counts_of, lines_of};
use super::reconcile::{self, Judged};
use super::review;
use super::unpaid;
use super::write::{lock_scope, own_record, record};
use super::{
    Person, Records, Scope, SheetChange, SheetConfirmInput, SheetDifferenceCause, SheetEvent,
    SheetEventKind, SheetHistory, SheetOf, SheetReopenInput, SheetStatus, SwitchesOf, Version,
    covers_all, is_owner, last_day, month_end, month_of, month_text, names_of, open_for_write,
    people_of, records_of, refusal,
};
use crate::compute::DayStatus;
use crate::{Attendance, SHEET_CONFIRM, SHEET_MANAGE, invalid, query_failed};

pub const SHEET_CONFIRMED: Action = Action::new("time.sheet.confirm");
pub const SHEET_REOPENED: Action = Action::new("time.sheet.reopen");

/// The columns of `time_sheet_days` are limited to a day and to a week.
const DAY_MINUTES: i64 = 1_440;
const WEEK_MINUTES: i64 = 10_080;

fn conflict(field: &str, detail: &str, message: &str) -> AppError {
    refusal(ErrorCode::Conflict, field, detail, message)
}

fn sheet_changed() -> AppError {
    conflict(
        "facts_key",
        "SHEET_CHANGED",
        "The numbers changed since you read them. Read the sheet again before you confirm it.",
    )
}

fn out_of_reach() -> AppError {
    AppError {
        details: vec![crate::field_error("employees", "OUT_OF_REACH")],
        ..AppError::from(AccessDenied)
    }
}

// --- the numbers as one text ----------------------------------------------------------------------

/// The sheet as it would be confirmed: people, their days with the decisions applied, the open rows,
/// the closing day, the policy and what their pay groups state over it. Two equal keys confirm the same numbers.
pub(super) async fn facts_key(
    tx: &mut TenantTx,
    scope: &Scope,
    people: &[Person],
    records: &Records,
) -> Result<String, AppError> {
    let policy = serde_json::to_string(&scope.policy).map_err(|_| AppError::internal())?;
    let versions = scope.stored.map_or(0, |stored| stored.version_count);
    let mut text = format!("{}|{}|{versions}|{policy}", scope.entity, scope.closes_on);
    if let Some(group) = scope.group {
        text.push_str(&format!("|{group}|{}", scope.from));
    }
    for person in people {
        text.push_str(&person_text(person, records));
    }
    sqlx::query_scalar("SELECT encode(sha256(convert_to($1, 'UTF8')), 'hex')")
        .bind(text)
        .fetch_one(&mut **tx)
        .await
        .map_err(query_failed("hash the attendance sheet"))
}

fn person_text(person: &Person, records: &Records) -> String {
    let employee = person.facts.id;
    let excluded = records.exclusions.contains_key(&employee);
    let mut text = format!("\n{employee}:{}", u8::from(excluded));
    let own = records.switches.as_ref().and_then(|of| of.get(&employee));
    if let Some(own) = own {
        text.push_str(&format!("|{own:?}"));
    }
    for day in records.days.get(&employee).into_iter().flatten() {
        let value = records.value(employee, day);
        text.push_str(&format!("\n{}={}", day.date, value.key()));
    }
    for line in lines_of(person, records) {
        text.push_str(&format!(
            "\n{}~{}~{:?}",
            line.day.date,
            line.item_type.order(),
            line.state
        ));
    }
    text
}

// --- confirm --------------------------------------------------------------------------------------

/// Confirms the sheet (`time.sheet.confirm` covering everybody on it). The refusals and their order
/// are in the contract (`confirmTimeSheet`).
pub async fn confirm(
    module: &Attendance,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    of: impl Into<SheetOf>,
    month: &str,
    input: &SheetConfirmInput,
) -> Result<SheetChange, AppError> {
    let of = of.into();
    let range = month_of(month)?;
    let reason = check_text(input.reason.as_deref(), 3, 300)
        .map_err(|()| invalid("reason", "INVALID_LENGTH"))?;
    let without_effect = input.without_effect || input.left_out;
    match (without_effect, reason) {
        (true, None) => return Err(invalid("reason", "REQUIRED")),
        (false, Some(_)) => return Err(invalid("reason", "NOT_ALLOWED")),
        _ => {}
    }
    judge_earlier_months(module, caller, of, range).await?;

    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    reconcile::lock_entity(&mut tx, of.entity, true).await?;
    let (grants, mut scope) =
        open_for_write(module, &mut tx, caller, SHEET_CONFIRM, of, range).await?;
    require_everyone(&mut tx, caller, &grants, &scope).await?;
    if scope.version().is_some() {
        return Err(conflict(
            "month",
            "ALREADY_CONFIRMED",
            "This attendance sheet is already confirmed.",
        ));
    }
    if module.today() <= scope.closes_on {
        return Err(conflict(
            "month",
            "NOT_OVER",
            "The days of this sheet are not over yet.",
        ));
    }
    let sheet = lock_scope(&mut tx, &mut scope).await?;
    // Confirming judges every day up to the closing day for everybody, also a day still running in
    // a zone west of Saudi Arabia: a day left out here would never be judged later.
    scope.now = None;
    let people = people_of(&mut tx, caller, &scope, None).await?;
    if !covers_all(&grants, caller, &people) {
        return Err(out_of_reach());
    }
    // Both take his own absences out of pay too: somebody else does it. With its numbers he can confirm the sheet.
    if without_effect
        && people.iter().any(|person| person.own)
        && !is_owner(&mut tx, caller).await?
    {
        return Err(own_record(if input.left_out {
            "left_out"
        } else {
            "without_effect"
        }));
    }
    let records = records_of(module, &mut tx, &scope, &people).await?;
    let punched = records.days.values().flatten().any(SheetDay::has_punch);
    if without_effect && !input.left_out && punched {
        return Err(conflict(
            "without_effect",
            "HAS_PUNCHES",
            "This month has punches. Confirm it with its numbers, or leave the whole sheet out.",
        ));
    }
    if facts_key(&mut tx, &scope, &people, &records).await? != input.facts_key {
        return Err(sheet_changed());
    }
    refuse_open(&mut tx, &scope, &people, &records, without_effect).await?;

    end_stale(&mut tx, caller, sheet, &people, &records).await?;
    let (excluded, counted): (Vec<&Person>, Vec<&Person>) = people
        .iter()
        .partition(|person| records.exclusions.contains_key(&person.facts.id));
    // T-0244 S6: the request first, so the version is written with it.
    let review = if tenancy::settings::sheet_review_by_chain(&mut tx).await? {
        let days = records.days.values().flatten();
        let left_out = input
            .left_out
            .then(|| days.filter(|day| day.has_punch()).count());
        let numbers = (counted.len(), left_out);
        let sent = review::send(module, &mut tx, caller, meta, sheet, &scope, numbers).await?;
        Some(sent)
    } else {
        None
    };
    let switches = records.switches.as_ref();
    let version = insert_version(
        &mut tx,
        caller,
        sheet,
        (&scope, switches),
        (reason, input.left_out),
        review,
    )
    .await?;
    // Whoever has no confirmed day on it is written down with his days, so that they stand on no other sheet too (q0163-4).
    let silent = |employee| without_effect || records.exclusions.contains_key(&employee);
    scope
        .places
        .keep(&mut tx, scope.key(), version.id, &people, silent)
        .await?;
    if !without_effect {
        insert_days(&mut tx, version.id, &people, &records).await?;
    }
    point_at(&mut tx, sheet, Some(version.id), review.is_some()).await?;
    let actor = caller.principal.membership_id;
    event(&mut tx, actor, sheet, "CONFIRMED", version.id, None).await?;
    let version_no = scope.stored.map_or(0, |stored| stored.version_count) + 1;
    record(
        &mut tx,
        caller,
        meta,
        SHEET_CONFIRMED,
        ("time_sheet", sheet),
        (
            None,
            Some(json!({
                "legal_entity_id": of.entity, "pay_group_id": of.group, "month": month, "version_no": version_no,
                "without_effect": without_effect, "left_out": input.left_out, "employee_count": counted.len(),
                "excluded_count": excluded.len(), "review_request_id": review,
            })),
        ),
    )
    .await?;

    if !without_effect {
        // Their salary takes nothing from attendance now; HR settles their days later.
        let left_out: Vec<EmployeeFacts> = excluded.iter().map(|p| p.facts.clone()).collect();
        let judged = Judged {
            sheet: scope.key(),
            group: of.group,
            places: &scope.places,
            people: &left_out,
            from: scope.from,
            to: version.closed_through,
            cause: SheetDifferenceCause::Exclusion,
        };
        reconcile::judge_whole(module.ports(), &mut tx, &version, &judged).await?;
    }
    if review.is_none() {
        unpaid::settle(module.ports(), &mut tx, (of, scope.month), &version).await?;
    }
    if of.group.is_none() && last_day(scope.month) < module.today() {
        reconcile::judge_later_days(module.ports(), &mut tx, sheet).await?;
    }
    // A sheet under review is not confirmed yet: its people are told when the chain approves it.
    if review.is_none() {
        let members: Vec<Uuid> = counted
            .iter()
            .filter_map(|person| person.facts.membership_id)
            .collect();
        confirmed_notice(&mut tx, sheet, scope.month, version_no, &members).await?;
    }
    tx.commit().await?;
    Ok(SheetChange {
        status: SheetStatus::Confirmed,
        version_no,
        at: Timestamp::from_datetime(version.at),
        review_request_id: review,
    })
}

/// Tells `members` once per version that their month is confirmed.
pub(super) async fn confirmed_notice(
    tx: &mut TenantTx,
    sheet: Uuid,
    month: NaiveDate,
    version_no: i32,
    members: &[Uuid],
) -> Result<(), AppError> {
    let notice = alerts::Notice::new(
        alerts::NotificationKind::AttendanceConfirmed,
        alerts::EntityType::AttendanceSheet,
        sheet,
    )
    .with(alerts::NotificationParams {
        period: Some(month_text(month)),
        ..Default::default()
    })
    .once_per(version_no.to_string());
    alerts::notify(tx, &notice, members).await.map(|_| ())
}

/// The days after an early closing day of EARLIER months must be differences before this month is
/// confirmed. Its own transaction: when the confirmation is refused because of them, they stay and
/// HR sees them. The monthly job does the same, so this finds something only when the job is late.
async fn judge_earlier_months(
    module: &Attendance,
    caller: &Caller<'_>,
    of: SheetOf,
    range: (NaiveDate, NaiveDate),
) -> Result<(), AppError> {
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let (grants, scope) = open_for_write(module, &mut tx, caller, SHEET_CONFIRM, of, range).await?;
    require_everyone(&mut tx, caller, &grants, &scope).await?;
    month_end::judge_later_days(
        module.ports(),
        &mut tx,
        of.entity,
        Some(scope.month),
        module.today(),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

pub(super) async fn require_everyone(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    grants: &Grants,
    scope: &Scope,
) -> Result<(), AppError> {
    if grants.has_all() {
        return Ok(());
    }
    let people = people_of(tx, caller, scope, None).await?;
    if covers_all(grants, caller, &people) {
        Ok(())
    } else {
        Err(out_of_reach())
    }
}

/// How many waiting differences a refusal names at most.
const NAMED_DIFFERENCES: i64 = 50;

/// 409 `ITEMS_OPEN` while something must be decided first.
async fn refuse_open(
    tx: &mut TenantTx,
    scope: &Scope,
    people: &[Person],
    records: &Records,
    without_effect: bool,
) -> Result<(), AppError> {
    let waiting: Vec<(NaiveDate, Option<Uuid>, Uuid)> = sqlx::query_as(
        "SELECT s.month, s.pay_group_id, d.id FROM time_sheet_differences d \
         JOIN time_sheet_versions v ON v.tenant_id = d.tenant_id AND v.id = d.version_id \
         JOIN time_sheets s ON s.tenant_id = v.tenant_id AND s.id = v.sheet_id \
         WHERE d.tenant_id = $1 AND d.status = 'PENDING' AND s.legal_entity_id = $2 AND s.month < $3 \
           AND ($4::uuid[] IS NULL OR d.employee_id = ANY($4)) AND d.employee_id <> ALL($5) \
         ORDER BY s.month, s.pay_group_id NULLS FIRST, d.work_date, d.id LIMIT $6",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(scope.entity)
    .bind(scope.month)
    .bind(scope.places.of_group())
    .bind(scope.places.not_here())
    .bind(NAMED_DIFFERENCES)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("check differences of earlier months"))?;
    if let Some((month, group, _)) = waiting.first() {
        let mut error = conflict(
            "differences",
            "ITEMS_OPEN",
            "Differences of earlier months wait for a decision.",
        );
        // The reviewer of a group does not see the sheet of the legal entity or of another group: somebody else settles it (q1104-1).
        let sheet = match group {
            Some(group) => format!("sheet:{}/{group}", month_text(*month)),
            None => format!("sheet:{}", month_text(*month)),
        };
        error.details.push(crate::field_error(sheet, "ITEMS_OPEN"));
        // Which ones: whoever may read them opens each by its id (T-0293).
        let each = waiting.iter().map(|(.., id)| format!("difference:{id}"));
        let each = each.map(|field| crate::field_error(field, "ITEMS_OPEN"));
        error.details.extend(each);
        return Err(error);
    }
    let counts = counts_of(people, records);
    let stop = scope.policy.open_exceptions == SheetOpenExceptionsRule::Stop;
    if !without_effect && (counts.must_items > 0 || (stop && counts.open_items > 0)) {
        return Err(conflict(
            "items",
            "ITEMS_OPEN",
            "Some days still need a decision.",
        ));
    }
    Ok(())
}

/// Ends the answers that no longer count, so that everything in force is part of the version: a
/// decision on a day that changed, and the answers about people who are not on the sheet any more. A day he is exempt from
/// punching is not judged, which changes nothing about it: its decisions wait, and hold again when the exemption is taken back
/// (without this a day somebody settled as not worked was paid after that, and waived minutes were taken, both unsaid).
async fn end_stale(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    sheet: Uuid,
    people: &[Person],
    records: &Records,
) -> Result<(), AppError> {
    let stale: Vec<Uuid> = records
        .decisions
        .iter()
        .filter(|((employee, date, item), decision)| {
            records.day(*employee, *date).is_none_or(|day| {
                !day.punch_exempt && (!day.has(*item) || decision.facts != day.facts(*item))
            })
        })
        .map(|(_, decision)| decision.id)
        .collect();
    let ids: Vec<Uuid> = people.iter().map(|person| person.facts.id).collect();
    sqlx::query(
        "UPDATE time_sheet_decisions SET ended_at = now(), ended_by_membership_id = $3 \
         WHERE tenant_id = $1 AND sheet_id = $2 AND ended_at IS NULL \
           AND (id = ANY($4) OR NOT (employee_id = ANY($5)))",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(sheet)
    .bind(caller.principal.membership_id)
    .bind(stale)
    .bind(&ids)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("end stale decisions"))?;
    sqlx::query(
        "UPDATE time_sheet_exclusions SET ended_at = now(), ended_by_membership_id = $3 \
         WHERE tenant_id = $1 AND sheet_id = $2 AND ended_at IS NULL AND NOT (employee_id = ANY($4))",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(sheet)
    .bind(caller.principal.membership_id)
    .bind(&ids)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("end stale exclusions"))?;
    Ok(())
}

/// The version of a confirmation; it is without effect exactly when it has a reason.
async fn insert_version(
    tx: &mut TenantTx,
    caller: &Caller<'_>,
    sheet: Uuid,
    (scope, switches): (&Scope, Option<&SwitchesOf>),
    (without_effect_reason, left_out): (Option<&str>, bool),
    review: Option<Uuid>,
) -> Result<Version, AppError> {
    let number = scope.stored.map_or(0, |stored| stored.version_count) + 1;
    let policy = serde_json::to_value(scope.policy).map_err(|_| AppError::internal())?;
    let switches = switches
        .map(serde_json::to_value)
        .transpose()
        .map_err(|_| AppError::internal())?;
    let counted_from = Some(scope.from).filter(|from| *from < scope.month);
    let (id, at): (Uuid, DateTime<Utc>) = sqlx::query_as(
        "INSERT INTO time_sheet_versions (tenant_id, sheet_id, version_no, closed_through, without_effect, \
         without_effect_reason, policy, confirmed_by_membership_id, review_request_id, switches, counted_from, left_out) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12) RETURNING id, confirmed_at",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(sheet)
    .bind(number)
    .bind(scope.closes_on)
    .bind(without_effect_reason.is_some())
    .bind(without_effect_reason)
    .bind(policy)
    .bind(caller.principal.membership_id)
    .bind(review)
    .bind(switches)
    .bind(counted_from)
    .bind(left_out)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("store sheet version"))?;
    Ok(Version {
        id,
        by: caller.principal.membership_id,
        at,
        closed_through: scope.closes_on,
        counted_from,
        without_effect: without_effect_reason.is_some(),
        left_out,
        policy: scope.policy,
    })
}

/// One column of the confirmed days per field.
#[derive(Default)]
struct Columns {
    employees: Vec<Uuid>,
    dates: Vec<NaiveDate>,
    statuses: Vec<String>,
    leave_types: Vec<Option<String>>,
    check_ins: Vec<Option<DateTime<Utc>>>,
    check_outs: Vec<Option<DateTime<Utc>>>,
    missing_punch: Vec<bool>,
    no_pattern: Vec<bool>,
    excused: Vec<bool>,
    waived: Vec<bool>,
    worked: Vec<i32>,
    late: Vec<i32>,
    early: Vec<i32>,
    short: Vec<i32>,
    accepted: Vec<i32>,
    refused: Vec<i32>,
    absence: Vec<i32>,
    requested: Vec<Option<i32>>,
    not_worked: Vec<bool>,
    exempt: Vec<bool>,
}

fn clamp(minutes: i64, most: i64) -> i32 {
    i32::try_from(minutes.clamp(0, most)).unwrap_or(0)
}

impl Columns {
    fn push(&mut self, employee: Uuid, day: &SheetDay, records: &Records) -> Result<(), AppError> {
        let value = records.value(employee, day);
        let status = serde_json::to_value(value.status).map_err(|_| AppError::internal())?;
        let status = status.as_str().ok_or_else(AppError::internal)?;
        self.employees.push(employee);
        self.dates.push(day.date);
        self.statuses.push(status.to_owned());
        self.leave_types.push(value.leave_type_code);
        self.check_ins.push(day.check_in);
        self.check_outs.push(day.check_out);
        self.missing_punch.push(value.missing_punch);
        self.not_worked.push(value.missing_punch_not_worked);
        self.exempt.push(value.deduction_exempt);
        self.no_pattern.push(day.no_pattern);
        self.excused.push(value.absence_excused);
        self.waived.push(value.minutes_waived);
        self.worked.push(clamp(day.worked_minutes, DAY_MINUTES));
        self.late.push(clamp(value.late_minutes, DAY_MINUTES));
        self.early
            .push(clamp(value.early_leave_minutes, DAY_MINUTES));
        self.short.push(clamp(value.short_minutes, WEEK_MINUTES));
        self.accepted
            .push(clamp(value.overtime_accepted_minutes, DAY_MINUTES));
        self.refused
            .push(clamp(value.overtime_refused_minutes, DAY_MINUTES));
        self.absence
            .push(clamp(value.excused_minutes, WEEK_MINUTES));
        self.requested.push(
            value
                .overtime_requested_minutes
                .map(|minutes| clamp(minutes, DAY_MINUTES)),
        );
        Ok(())
    }
}

/// The days of everybody who is not left out, for as long as he was employed.
async fn insert_days(
    tx: &mut TenantTx,
    version: Uuid,
    people: &[Person],
    records: &Records,
) -> Result<(), AppError> {
    let mut columns = Columns::default();
    for person in people {
        let employee = person.facts.id;
        if records.exclusions.contains_key(&employee) {
            continue;
        }
        for day in records.days.get(&employee).into_iter().flatten() {
            if day.status != DayStatus::NotEmployed {
                columns.push(employee, day, records)?;
            }
        }
    }
    sqlx::query(
        "INSERT INTO time_sheet_days (tenant_id, version_id, employee_id, work_date, status, leave_type_code, \
         check_in_at, check_out_at, missing_punch, no_pattern, absence_excused, minutes_waived, worked_minutes, \
         late_minutes, early_leave_minutes, short_minutes, overtime_accepted_minutes, overtime_refused_minutes, \
         excused_minutes, overtime_requested_minutes, missing_punch_not_worked, deduction_exempt) \
         SELECT $1::uuid, $2::uuid, d.* FROM UNNEST($3::uuid[], $4::date[], $5::text[], $6::text[], $7::timestamptz[], \
         $8::timestamptz[], $9::bool[], $10::bool[], $11::bool[], $12::bool[], $13::int[], $14::int[], \
         $15::int[], $16::int[], $17::int[], $18::int[], $19::int[], $20::int[], $21::bool[], $22::bool[]) AS d",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(version)
    .bind(columns.employees)
    .bind(columns.dates)
    .bind(columns.statuses)
    .bind(columns.leave_types)
    .bind(columns.check_ins)
    .bind(columns.check_outs)
    .bind(columns.missing_punch)
    .bind(columns.no_pattern)
    .bind(columns.excused)
    .bind(columns.waived)
    .bind(columns.worked)
    .bind(columns.late)
    .bind(columns.early)
    .bind(columns.short)
    .bind(columns.accepted)
    .bind(columns.refused)
    .bind(columns.absence)
    .bind(columns.requested)
    .bind(columns.not_worked)
    .bind(columns.exempt)
    .execute(&mut **tx)
    .await
    .map(|_| ())
    .map_err(query_failed("store confirmed days"))
}

/// Confirmed by `version`, or open.
/// Puts `version` in force (`None` = the sheet is open); `in_review` = it still waits for its approval chain.
async fn point_at(
    tx: &mut TenantTx,
    sheet: Uuid,
    version: Option<Uuid>,
    in_review: bool,
) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE time_sheets SET current_version_id = $3, review_pending = $4 WHERE tenant_id = $1 AND id = $2",
    )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(sheet)
        .bind(version)
        .bind(in_review)
        .execute(&mut **tx)
        .await
        .map(|_| ())
        .map_err(query_failed("change the state of an attendance sheet"))
}

/// Writes what happened, after it happened; `actor` is the member of the session, or for a decision of the
/// approval chain the member who sent the sheet.
async fn event(
    tx: &mut TenantTx,
    actor: Uuid,
    sheet: Uuid,
    kind: &'static str,
    version: Uuid,
    reason: Option<&str>,
) -> Result<DateTime<Utc>, AppError> {
    sqlx::query_scalar(
        "INSERT INTO time_sheet_events (tenant_id, sheet_id, kind, version_id, reason, actor_membership_id) \
         VALUES ($1, $2, $3, $4, $5, $6) RETURNING at",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(sheet)
    .bind(kind)
    .bind(version)
    .bind(reason)
    .bind(actor)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("store sheet history"))
}

// --- reopen ---------------------------------------------------------------------------------------

/// Opens a confirmed sheet again (`time.sheet.confirm` covering everybody on it). Refused once the
/// pay run was sent, and when a difference of the month was already settled: its days would count in
/// this salary and again in the one that took the difference.
pub async fn reopen(
    module: &Attendance,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    of: impl Into<SheetOf>,
    month: &str,
    input: &SheetReopenInput,
) -> Result<SheetChange, AppError> {
    let of = of.into();
    let range = month_of(month)?;
    let reason = match check_text(Some(&input.reason), 10, 300) {
        Ok(Some(reason)) => reason,
        Ok(None) => return Err(invalid("reason", "REQUIRED")),
        Err(()) => return Err(invalid("reason", "INVALID_LENGTH")),
    };
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    reconcile::lock_entity(&mut tx, of.entity, true).await?;
    let (grants, scope) = open_for_write(module, &mut tx, caller, SHEET_CONFIRM, of, range).await?;
    require_everyone(&mut tx, caller, &grants, &scope).await?;
    let Some((stored, version)) = scope.stored.and_then(|s| Some((s, s.version?))) else {
        return Err(conflict(
            "month",
            "NOT_CONFIRMED",
            "This attendance sheet is not confirmed.",
        ));
    };
    // T-0244 S6: the chain decides a sheet it holds; cancelling the request opens the sheet. A request that is
    // decided holds nothing any more: its sheet is still marked only when the decision could not open it (the
    // pay run was sent then) or was never applied, and HR opens it here once the rules below allow it.
    let waits = match stored.review {
        Some(request) => {
            approvals::requests::status_of(&mut tx, request).await?
                == Some(approvals::requests::RequestStatus::InApproval)
        }
        None => false,
    };
    if waits {
        return Err(conflict(
            "month",
            "IN_REVIEW",
            "This attendance sheet waits for its review. Cancel the review request to open it again.",
        ));
    }
    // Held until the end: the run cannot be sent while the sheet opens.
    let run = module
        .payroll_locks
        .sheet_run_state(&mut tx, of, scope.month, true)
        .await?;
    // A run that was sent before the sheet was confirmed took nothing from it: its people get their days as differences (T-0288 S2d).
    let locks = module.payroll_locks.as_ref();
    if run.closed()
        && !locks
            .paid_without(&mut tx, of, scope.month)
            .await?
            .nothing_taken
    {
        return Err(conflict(
            "month",
            "PAYROLL_SENT",
            "The pay run of this month was already sent. Changes become differences of the next month.",
        ));
    }
    let waiting = waiting_of(&mut tx, version.id).await?;
    if !locks.in_settlement(&mut tx, &waiting).await?.is_empty() {
        return Err(conflict(
            "differences",
            "IN_SETTLEMENT",
            "A final settlement was sent with a difference of this sheet. Have the settlement returned to draft first.",
        ));
    }
    if difference_settled(&mut tx, version.id).await? {
        return Err(conflict(
            "differences",
            "DIFFERENCE_SETTLED",
            "A difference of this sheet was already settled, so its days cannot count here again.",
        ));
    }
    let actor = caller.principal.membership_id;
    let at = open_again(&mut tx, stored.id, version.id, actor, reason).await?;
    let facts = json!({
        "legal_entity_id": of.entity, "pay_group_id": of.group, "month": month, "version_no": stored.version_count,
    });
    record(
        &mut tx,
        caller,
        meta,
        SHEET_REOPENED,
        ("time_sheet", stored.id),
        (Some(facts), None),
    )
    .await?;
    tx.commit().await?;
    Ok(SheetChange {
        status: SheetStatus::Open,
        version_no: stored.version_count,
        at: Timestamp::from_datetime(at),
        review_request_id: None,
    })
}

/// The differences of `version` that nobody decided; reopening its sheet closes them.
async fn waiting_of(tx: &mut TenantTx, version: Uuid) -> Result<Vec<Uuid>, AppError> {
    sqlx::query_scalar(
        "SELECT id FROM time_sheet_differences WHERE tenant_id = $1 AND version_id = $2 AND status = 'PENDING'",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(version)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read waiting differences"))
}

/// A difference of `version` was already settled: its days cannot count in the sheet again.
pub(super) async fn difference_settled(tx: &mut TenantTx, version: Uuid) -> Result<bool, AppError> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM time_sheet_differences WHERE tenant_id = $1 AND version_id = $2 \
         AND status IN ('ADDED', 'SETTLED_OUTSIDE'))",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(version)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("check settled differences"))
}

/// Opens the sheet whose version in force is `version`: what waited about its days is closed, no version is in
/// force, and the history says so. The caller holds the legal entity's lock and checked that it may open.
pub(super) async fn open_again(
    tx: &mut TenantTx,
    sheet: Uuid,
    version: Uuid,
    actor: Uuid,
    reason: &str,
) -> Result<DateTime<Utc>, AppError> {
    // The days count in the sheet again, so nothing waits about them.
    sqlx::query(
        "UPDATE time_sheet_differences SET status = 'VOID', decided_at = now() \
         WHERE tenant_id = $1 AND version_id = $2 AND status = 'PENDING'",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(version)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("close waiting differences"))?;
    point_at(tx, sheet, None, false).await?;
    event(tx, actor, sheet, "REOPENED", version, Some(reason)).await
}

// --- history --------------------------------------------------------------------------------------

/// Every confirmation, reopening and team review, newest first (`time.sheet.manage`).
pub async fn history(
    module: &Attendance,
    caller: &Caller<'_>,
    of: impl Into<SheetOf>,
    month: &str,
) -> Result<SheetHistory, AppError> {
    type Line = (
        String,
        DateTime<Utc>,
        Uuid,
        Option<String>,
        Option<i32>,
        Option<NaiveDate>,
        Option<String>,
        bool,
    );
    let of = of.into();
    let range = month_of(month)?;
    let mut tx = module
        .database
        .begin_tenant(&caller.principal.tenant)
        .await?;
    let (_, scope) = open_for_write(module, &mut tx, caller, SHEET_MANAGE, of, range).await?;
    let Some(stored) = scope.stored else {
        return Ok(SheetHistory { items: Vec::new() });
    };
    let rows: Vec<Line> = sqlx::query_as(
        "SELECT e.kind, e.at, e.actor_membership_id, e.reason, v.version_no, v.closed_through, \
         v.without_effect_reason, COALESCE(v.left_out, false) FROM time_sheet_events e \
         LEFT JOIN time_sheet_versions v ON v.tenant_id = e.tenant_id AND v.id = e.version_id \
         WHERE e.tenant_id = $1 AND e.sheet_id = $2 ORDER BY e.at DESC, v.version_no DESC NULLS LAST, e.id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(stored.id)
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("read sheet history"))?;
    let actors: Vec<Uuid> = rows.iter().map(|row| row.2).collect();
    let names = names_of(&mut tx, &actors).await?;
    tx.commit().await?;
    let items = rows
        .into_iter()
        .map(
            |(kind, at, actor, reason, version_no, closed, without, left_out)| {
                let kind = SheetEventKind::from_db(&kind).ok_or_else(AppError::internal)?;
                Ok(SheetEvent {
                    kind,
                    at: Timestamp::from_datetime(at),
                    actor: names.get(&actor).cloned(),
                    version_no,
                    closed_through: closed.map(CivilDate::from_naive),
                    without_effect: without.is_some(),
                    left_out,
                    reason: reason.or_else(|| {
                        (kind == SheetEventKind::Confirmed)
                            .then_some(without)
                            .flatten()
                    }),
                })
            },
        )
        .collect::<Result<Vec<_>, AppError>>()?;
    Ok(SheetHistory { items })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minutes_stay_inside_their_columns() {
        assert_eq!(clamp(-5, DAY_MINUTES), 0);
        assert_eq!(clamp(90, DAY_MINUTES), 90);
        assert_eq!(clamp(5_000, DAY_MINUTES), 1_440);
        assert_eq!(clamp(50_000, WEEK_MINUTES), 10_080);
    }

    #[test]
    fn a_missing_person_is_named_as_a_refusal() {
        let error = out_of_reach();
        assert_eq!(error.code.http_status(), 403);
        assert_eq!(error.details[0].field, "employees");
        assert_eq!(error.details[0].code, "OUT_OF_REACH");
    }
}
