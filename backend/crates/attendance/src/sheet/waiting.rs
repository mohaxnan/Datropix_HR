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

use super::{ensure_sheet, last_day, month_text, scope_of};
use crate::{Attendance, SHEET_CONFIRM, query_failed};

/// A legal entity and the first day of a month.
type Key = (Uuid, NaiveDate);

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

/// How each of `sheets` stands to pay, all read by one statement. Every one of them is in the answer.
pub async fn for_pay(
    tx: &mut TenantTx,
    sheets: &BTreeSet<Key>,
) -> Result<HashMap<Key, SheetForPay>, AppError> {
    type Row = (Uuid, NaiveDate, Uuid, Option<Uuid>, Option<Uuid>);
    let mut found: HashMap<Key, SheetForPay> = sheets
        .iter()
        .map(|sheet| (*sheet, SheetForPay::default()))
        .collect();
    let (entities, months): (Vec<Uuid>, Vec<NaiveDate>) = sheets.iter().copied().unzip();
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT s.legal_entity_id, s.month, s.id, \
                CASE WHEN NOT s.review_pending THEN s.current_version_id END, \
                CASE WHEN s.review_pending THEN v.review_request_id END \
         FROM time_sheets s \
         JOIN UNNEST($2::uuid[], $3::date[]) AS wanted(entity, month) \
           ON wanted.entity = s.legal_entity_id AND wanted.month = s.month \
         LEFT JOIN time_sheet_versions v ON v.tenant_id = s.tenant_id AND v.id = s.current_version_id \
         WHERE s.tenant_id = $1",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(entities)
    .bind(months)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read how sheets stand to pay"))?;
    for (entity, month, sheet, in_force, review) in rows {
        found.insert(
            (entity, month),
            SheetForPay {
                in_force,
                sheet: Some(sheet),
                review,
            },
        );
    }
    Ok(found)
}

/// The members who can confirm a sheet of `entity`: the active holders of `time.sheet.confirm` for the whole company
/// or for this legal entity.
pub async fn may_confirm(tx: &mut TenantTx, entity: Uuid) -> Result<Vec<Uuid>, AppError> {
    let mut of_each = may_confirm_each(tx, &[entity]).await?;
    Ok(of_each.remove(&entity).unwrap_or_default())
}

/// [`may_confirm`] of several legal entities; the rights are read once (T-0280).
pub async fn may_confirm_each(
    tx: &mut TenantTx,
    entities: &[Uuid],
) -> Result<HashMap<Uuid, Vec<Uuid>>, AppError> {
    let holders = Holders::of(tx, SHEET_CONFIRM).await?;
    Ok(entities
        .iter()
        .map(|entity| {
            let subject = Subject {
                membership_id: None,
                legal_entity_id: Some(*entity),
                org_units: Vec::new(),
                managers: Vec::new(),
            };
            (*entity, holders.covering(&subject))
        })
        .collect())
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
    entity: Uuid,
    review: Option<Uuid>,
) -> Result<Next, AppError> {
    let Some(request) = review else {
        return Ok(Next::Confirmers(may_confirm(tx, entity).await?));
    };
    Ok(match approvals::requests::status_of(tx, request).await? {
        Some(RequestStatus::InApproval) => Next::Reviewers(
            request,
            approvals::remind::who_decides(&module.approvals, tx, request).await?,
        ),
        Some(RequestStatus::Approved) => Next::Nobody,
        _ => Next::Confirmers(may_confirm(tx, entity).await?),
    })
}

/// Whom some sheets wait for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SheetsWaitFor {
    pub members: BTreeSet<Uuid>,
    /// When they were last reminded; none while one of the sheets that waits for somebody had no reminder yet.
    pub reminded_at: Option<DateTime<Utc>>,
}

/// Whom the sheets of `states` that pay does not read yet wait for. No permission check.
pub async fn waits_for(
    module: &Attendance,
    tx: &mut TenantTx,
    states: &HashMap<Key, SheetForPay>,
) -> Result<SheetsWaitFor, AppError> {
    let mut members = BTreeSet::new();
    let mut reminded: Vec<Option<DateTime<Utc>>> = Vec::new();
    for ((entity, _), state) in states {
        if state.in_force.is_some() {
            continue;
        }
        let (people, record) = match next_of(module, tx, *entity, state.review).await? {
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
        members.extend(people);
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
        members,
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

/// Reminds whoever the sheet of `entity` and `month` waits for, except `member`, who presses. The caller checked his
/// right, writes the audit row and commits. For several sheets: always in the order of their keys, as each press keeps
/// the locks of the rows it asked about.
pub async fn remind(
    module: &Attendance,
    tx: &mut TenantTx,
    member: Uuid,
    (entity, month): Key,
) -> Result<SheetReminder, AppError> {
    let sheet = ensure_sheet(tx, entity, month).await?;
    // The lock: no confirmation between, and two presses at once stand in line.
    sqlx::query("SELECT id FROM time_sheets WHERE tenant_id = $1 AND id = $2 FOR NO KEY UPDATE")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(sheet)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("lock attendance sheet"))?;
    let key = (entity, month);
    let state = for_pay(tx, &BTreeSet::from([key]))
        .await?
        .remove(&key)
        .unwrap_or_default();
    if state.in_force.is_some() {
        return Ok(SheetReminder::Confirmed);
    }
    let mut people = match next_of(module, tx, entity, state.review).await? {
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
    let scope = scope_of(tx, entity, (month, last_day(month)), now).await?;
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
