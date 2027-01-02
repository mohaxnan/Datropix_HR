//! Whom payroll waits for while a sheet is not confirmed for pay (T-0278 S0), and the reminder to them.
//!
//! Nobody is a fixed confirmer. The people come from the rights: those who hold `time.sheet.confirm` for the legal
//! entity. A sheet that was confirmed and is reviewed by its approval chain waits for whoever decides the step the
//! request stands on. When that request is decided against the sheet and the sheet could not be opened, it waits for
//! the holders of the right again: only they can open it ([`super::reopen`]).
//!
//! One reminder a Saudi day for a sheet, whoever presses. The notices already written are the record, read under the
//! lock of the sheet's row, so of two presses at once the second finds the notice of the first. A sheet in review is
//! reminded as its request is ([`approvals::remind::press`]): the two buttons share one reminder a day.

use std::collections::{BTreeSet, HashMap};

use access::Subject;
use alerts::recipients::Holders;
use alerts::{EntityType, Notice, NotificationKind, NotificationParams};
use approvals::remind::Pressed;
use approvals::requests::RequestStatus;
use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use kernel::AppError;
use uuid::Uuid;

use super::{SheetKey, SheetOf, ensure_sheet, month_text, scope_of};
use crate::{Attendance, SHEET_CONFIRM, query_failed};

/// How one sheet stands to pay.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SheetForPay {
    /// The version pay reads, as [`super::versions_in_force`] gives it; none while the sheet waits.
    pub in_force: Option<Uuid>,
    /// Its row; none before the first answer.
    sheet: Option<Uuid>,
    /// The request that reviews (or reviewed) the version pay does not read yet.
    review: Option<Uuid>,
}

/// Legal entity, pay group and month of each of `sheets`, as columns.
pub(super) fn columns(
    sheets: &BTreeSet<SheetKey>,
) -> (Vec<Uuid>, Vec<Option<Uuid>>, Vec<NaiveDate>) {
    let entities = sheets.iter().map(|key| key.of.entity).collect();
    let groups = sheets.iter().map(|key| key.of.group).collect();
    let months = sheets.iter().map(|key| key.month).collect();
    (entities, groups, months)
}

/// How each of `sheets` stands to pay, all read by one statement. Every one of them is in the answer.
pub async fn for_pay(
    tx: &mut TenantTx,
    sheets: &BTreeSet<SheetKey>,
) -> Result<HashMap<SheetKey, SheetForPay>, AppError> {
    type Row = (
        Uuid,
        Option<Uuid>,
        NaiveDate,
        Uuid,
        Option<Uuid>,
        Option<Uuid>,
    );
    let mut found: HashMap<SheetKey, SheetForPay> = sheets
        .iter()
        .map(|sheet| (*sheet, SheetForPay::default()))
        .collect();
    let (entities, groups, months) = columns(sheets);
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT s.legal_entity_id, s.pay_group_id, s.month, s.id, \
                CASE WHEN NOT s.review_pending THEN s.current_version_id END, \
                CASE WHEN s.review_pending THEN v.review_request_id END \
         FROM time_sheets s \
         JOIN UNNEST($2::uuid[], $3::uuid[], $4::date[]) AS wanted(entity, pay_group, month) \
           ON wanted.entity = s.legal_entity_id AND wanted.month = s.month \
           AND wanted.pay_group IS NOT DISTINCT FROM s.pay_group_id \
         LEFT JOIN time_sheet_versions v ON v.tenant_id = s.tenant_id AND v.id = s.current_version_id \
         WHERE s.tenant_id = $1",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(entities)
    .bind(groups)
    .bind(months)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read how sheets stand to pay"))?;
    for (entity, group, month, sheet, in_force, review) in rows {
        found.insert(
            SheetKey {
                of: SheetOf { entity, group },
                month,
            },
            SheetForPay {
                in_force,
                sheet: Some(sheet),
                review,
            },
        );
    }
    Ok(found)
}

/// The members who can confirm the sheet `of`: the active holders of `time.sheet.confirm` for the whole company
/// or for its legal entity, and the named reviewer of its pay group (T-0288 S2b).
pub async fn may_confirm(
    module: &Attendance,
    tx: &mut TenantTx,
    of: SheetOf,
) -> Result<Vec<Uuid>, AppError> {
    let mut of_each = may_confirm_each(module, tx, &[of]).await?;
    Ok(of_each.remove(&of).unwrap_or_default())
}

/// [`may_confirm`] of several sheets. The rights are read once (T-0280), the named reviewer once for each pay group with a sheet
/// of its own.
pub async fn may_confirm_each(
    module: &Attendance,
    tx: &mut TenantTx,
    sheets: &[SheetOf],
) -> Result<HashMap<SheetOf, Vec<Uuid>>, AppError> {
    let holders = Holders::of(tx, SHEET_CONFIRM).await?;
    let mut found = HashMap::with_capacity(sheets.len());
    for of in sheets {
        let entity = Subject {
            membership_id: None,
            legal_entity_id: Some(of.entity),
            org_units: Vec::new(),
            managers: Vec::new(),
        };
        let mut members = holders.covering(&entity);
        if let Some(group) = of.group {
            let named = module.payroll_locks.reviewer_of(tx, group).await?;
            members.extend(named.filter(|one| !members.contains(one)));
        }
        found.insert(*of, members);
    }
    Ok(found)
}

/// Whom a sheet waits for.
enum Next {
    /// Those who confirm it.
    Confirmers(Vec<Uuid>),
    /// Those who decide this request.
    Reviewers(Uuid, Vec<Uuid>),
    /// Nobody: its review is approved and the job that writes it on the sheet runs.
    Nobody,
}

async fn next_of(
    module: &Attendance,
    tx: &mut TenantTx,
    of: SheetOf,
    review: Option<Uuid>,
) -> Result<Next, AppError> {
    let Some(request) = review else {
        return Ok(Next::Confirmers(may_confirm(module, tx, of).await?));
    };
    Ok(match approvals::requests::status_of(tx, request).await? {
        Some(RequestStatus::InApproval) => Next::Reviewers(
            request,
            approvals::remind::who_decides(&module.approvals, tx, request).await?,
        ),
        Some(RequestStatus::Approved) => Next::Nobody,
        _ => Next::Confirmers(may_confirm(module, tx, of).await?),
    })
}

/// Whom some sheets wait for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SheetsWaitFor {
    pub members: BTreeSet<Uuid>,
    /// The same by sheet; one that waits for nobody is missing.
    pub by_sheet: HashMap<SheetKey, BTreeSet<Uuid>>,
    /// When they were last reminded; none while one of the sheets that waits for somebody had no reminder yet.
    pub reminded_at: Option<DateTime<Utc>>,
}

/// The first and the last day of each of `sheets`: of a confirmed one as it was confirmed, of an open one as it stands now. A pay
/// group without a sheet of its own in that month is missing.
pub async fn days_of(
    module: &Attendance,
    tx: &mut TenantTx,
    sheets: impl IntoIterator<Item = SheetKey>,
) -> Result<HashMap<SheetKey, (NaiveDate, NaiveDate)>, AppError> {
    let locks = module.payroll_locks.as_ref();
    let mut days = HashMap::new();
    for key in sheets {
        if let Some(scope) = scope_of(locks, tx, key.of, key.month, module.now()).await? {
            days.insert(key, (scope.from, scope.to));
        }
    }
    Ok(days)
}

/// A sheet of the month starting `month` or a later one is confirmed: that of the pay group `of`, or the one of its legal entity, where
/// its people stand when it counts the calendar month. Whoever confirms one waits until the caller's transaction ends.
pub async fn confirmed_from(
    tx: &mut TenantTx,
    of: SheetOf,
    month: NaiveDate,
) -> Result<bool, AppError> {
    super::reconcile::lock_entity(tx, of.entity, false).await?;
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM time_sheets WHERE tenant_id = $1 AND legal_entity_id = $2 \
         AND month >= $3 AND current_version_id IS NOT NULL AND (pay_group_id IS NULL OR pay_group_id = $4))",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(of.entity)
    .bind(month)
    .bind(of.group)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("check the confirmed sheets of a pay group"))
}

/// Whom the sheets of `states` that pay does not read yet wait for. No permission check.
pub async fn waits_for(
    module: &Attendance,
    tx: &mut TenantTx,
    states: &HashMap<SheetKey, SheetForPay>,
) -> Result<SheetsWaitFor, AppError> {
    let mut by_sheet: HashMap<SheetKey, BTreeSet<Uuid>> = HashMap::new();
    let mut reminded: Vec<Option<DateTime<Utc>>> = Vec::new();
    for (key, state) in states {
        if state.in_force.is_some() {
            continue;
        }
        let (people, record) = match next_of(module, tx, key.of, state.review).await? {
            Next::Confirmers(people) => (
                people,
                state
                    .sheet
                    .map(|sheet| (NotificationKind::AttendanceSheetReminder, sheet)),
            ),
            Next::Reviewers(request, people) => {
                (people, Some((NotificationKind::ApprovalReminder, request)))
            }
            Next::Nobody => continue,
        };
        if people.is_empty() {
            continue;
        }
        by_sheet.insert(*key, people.into_iter().collect());
        reminded.push(match record {
            Some((kind, id)) => alerts::notify::last_sent(tx, kind, &[id])
                .await?
                .remove(&id),
            None => None,
        });
    }
    let reminded_at = reminded
        .into_iter()
        .collect::<Option<Vec<_>>>()
        .and_then(|times| times.into_iter().min());
    Ok(SheetsWaitFor {
        members: by_sheet.values().flatten().copied().collect(),
        by_sheet,
        reminded_at,
    })
}

/// What a press on "remind" did for one sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SheetReminder {
    /// Pay reads the sheet as confirmed: nothing to ask.
    Confirmed,
    /// Its days are not over yet: nobody can confirm it.
    NotOver,
    /// Somebody reminded about it today (Saudi time).
    AlreadyToday,
    /// Nobody can confirm it, or only the one who presses.
    Nobody,
    Sent {
        at: DateTime<Utc>,
        recipients: u64,
    },
}

/// Reminds whoever the sheet `key` waits for, except `member`, who presses. The caller checked his
/// right, writes the audit row and commits. For several sheets: always in the order of their keys, as each press keeps
/// the locks of the rows it asked about.
pub async fn remind(
    module: &Attendance,
    tx: &mut TenantTx,
    member: Uuid,
    key: SheetKey,
) -> Result<SheetReminder, AppError> {
    let SheetKey { of, month } = key;
    let entity = of.entity;
    let sheet = ensure_sheet(tx, of, month).await?;
    // The lock: no confirmation between, and two presses at once stand in line.
    sqlx::query("SELECT id FROM time_sheets WHERE tenant_id = $1 AND id = $2 FOR NO KEY UPDATE")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(sheet)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("lock attendance sheet"))?;
    let state = for_pay(tx, &BTreeSet::from([key]))
        .await?
        .remove(&key)
        .unwrap_or_default();
    if state.in_force.is_some() {
        return Ok(SheetReminder::Confirmed);
    }
    let mut people = match next_of(module, tx, of, state.review).await? {
        Next::Confirmers(people) => people,
        Next::Nobody => return Ok(SheetReminder::Nobody),
        Next::Reviewers(request, _) => {
            let pressed = approvals::remind::press(&module.approvals, tx, member, request).await?;
            return Ok(match pressed {
                Pressed::Sent(recipients) => SheetReminder::Sent {
                    at: alerts::notify::last_sent(
                        tx,
                        NotificationKind::ApprovalReminder,
                        &[request],
                    )
                    .await?
                    .remove(&request)
                    .ok_or_else(AppError::internal)?,
                    recipients,
                },
                Pressed::AlreadyToday => SheetReminder::AlreadyToday,
                Pressed::Nobody | Pressed::NotWaiting => SheetReminder::Nobody,
            });
        }
    };
    let now = module.now();
    let locks = module.payroll_locks.as_ref();
    let scope = scope_of(locks, tx, of, month, now).await?;
    let Some(scope) = scope else {
        return Ok(SheetReminder::Nobody);
    };
    if approvals::saudi_date(now) <= scope.closes_on {
        return Ok(SheetReminder::NotOver);
    }
    let notice = Notice::new(
        NotificationKind::AttendanceSheetReminder,
        EntityType::AttendanceSheet,
        sheet,
    )
    .with(NotificationParams {
        period: Some(month_text(month)),
        legal_entity_id: Some(entity),
        ..NotificationParams::default()
    })
    .once_per(approvals::saudi_date(now).to_string());
    if alerts::notify::told_at(tx, &notice).await?.is_some() {
        return Ok(SheetReminder::AlreadyToday);
    }
    people.retain(|person| *person != member);
    let recipients = alerts::notify(tx, &notice, &people).await?;
    Ok(match alerts::notify::told_at(tx, &notice).await? {
        Some(at) => SheetReminder::Sent { at, recipients },
        None => SheetReminder::Nobody,
    })
}
