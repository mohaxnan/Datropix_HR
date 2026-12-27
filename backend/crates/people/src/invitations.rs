//! The invitation tracker (card T-0264 S4): one list of the people of the company by where their
//! invitation to sign in stands, a counter per state, and what a bulk send / re-send / cancel may do
//! with each chosen row.
//!
//! - **Rows**: the ACTIVE employees the reader may read (`people.employee.read`, the grants of the
//!   employee list) and, for a reader who may enter employees for the whole company
//!   (`people.employee.write`, the right of the drafts), the live employee drafts (the people who
//!   fill their own file before day one). Inactive employees are never listed.
//! - **Invitations are not this module's**: the composition root reads where they stand from their
//!   owner and hands them in as [`InviteFact`]s (the newest invitation per address, and per
//!   pre-hire space). An employee is matched by his work e-mail (unique among the active
//!   employees); a draft by its live pre-hire space.
//! - **States**: ACCEPTED = a user is linked to the file (or the newest invitation to the work
//!   e-mail was accepted; `linked` tells which), for a draft: its person joined his space; WAITING =
//!   the newest invitation is open; EXPIRED = it ran out unused (read against the database clock by
//!   its owner, so no job moves it); NEVER_INVITED = none, or the newest one was cancelled.
//!   "Not delivered" is not a state yet: invitation e-mails are sent by the sign-in service, whose
//!   delivery result this system does not read.
//! - **Bulk actions** only decide here ([`targets`]): an id out of the reader's reach is answered like
//!   an unknown one, and every skipped row has its code. The invitation itself is sent, re-sent or
//!   cancelled by its owner's own functions, with their rights and their audit.
//! - Personal data: the work e-mail is part of the ordinary file; of the personal e-mail only
//!   whether one is on file is shown. Nothing here logs or audits an address.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Utc};
use db::TenantTx;
use kernel::{AppError, ErrorCode, PageInfo, PageRequest, Pii, Timestamp};
use serde::{Deserialize, Serialize};
use sqlx::Row;
use uuid::Uuid;

use crate::common::{decode_cursor, encode_cursor, field_error, query_failed};
use crate::drafts::{self, EmployeeDraftData};
use crate::insights::{EmployeeScope, scope_of};
use crate::{Ctx, EMPLOYEE_READ, EMPLOYEE_WRITE};

/// At most this many rows in one bulk action.
pub const MAX_BULK: usize = 100;

/// Where a person's invitation to sign in stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum InvitationState {
    /// No invitation, or the newest one was cancelled.
    NeverInvited,
    /// Invited; the link is still valid and unused.
    Waiting,
    /// Signed in: a user is linked to the file, the invitation was accepted, or (draft) the person
    /// joined his pre-hire space.
    Accepted,
    /// The newest invitation ran out unused.
    Expired,
}

impl InvitationState {
    const fn db_value(self) -> &'static str {
        match self {
            InvitationState::NeverInvited => "NEVER_INVITED",
            InvitationState::Waiting => "WAITING",
            InvitationState::Accepted => "ACCEPTED",
            InvitationState::Expired => "EXPIRED",
        }
    }

    fn from_db(value: &str) -> Result<Self, sqlx::Error> {
        match value {
            "NEVER_INVITED" => Ok(InvitationState::NeverInvited),
            "WAITING" => Ok(InvitationState::Waiting),
            "ACCEPTED" => Ok(InvitationState::Accepted),
            "EXPIRED" => Ok(InvitationState::Expired),
            _ => Err(sqlx::Error::Decode("unknown invitation state".into())),
        }
    }
}

/// What a row of the tracker is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum InvitationSubject {
    /// An active employee; `id` is the employee id.
    Employee,
    /// A person still being entered (an employee draft); `id` is the draft id.
    Draft,
}

/// What accepting an invitation does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum InvitationKind {
    /// The person becomes a user of the company.
    Member,
    /// The person fills his own file before he starts.
    Prehire,
}

/// Where one invitation stands, as its owner reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum InvitationStanding {
    Pending,
    Expired,
    Accepted,
    /// Cancelled, or replaced by a newer one.
    Revoked,
}

impl InvitationStanding {
    const fn db_value(self) -> &'static str {
        match self {
            InvitationStanding::Pending => "PENDING",
            InvitationStanding::Expired => "EXPIRED",
            InvitationStanding::Accepted => "ACCEPTED",
            InvitationStanding::Revoked => "REVOKED",
        }
    }

    fn from_db(value: &str) -> Result<Self, sqlx::Error> {
        match value {
            "PENDING" => Ok(InvitationStanding::Pending),
            "EXPIRED" => Ok(InvitationStanding::Expired),
            "ACCEPTED" => Ok(InvitationStanding::Accepted),
            "REVOKED" => Ok(InvitationStanding::Revoked),
            _ => Err(sqlx::Error::Decode("unknown invitation standing".into())),
        }
    }
}

/// The newest invitation to one address (MEMBER) or of one pre-hire space (PREHIRE), handed in by
/// the composition root from the invitations' owner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InviteFact {
    pub id: Uuid,
    pub kind: InvitationKind,
    /// The invited address, lower case. Never logged, never shown from here.
    pub email: Pii<String>,
    /// The pre-hire space, for kind PREHIRE.
    pub prehire_space_id: Option<Uuid>,
    pub standing: InvitationStanding,
    pub sent_at: Timestamp,
    pub expires_at: Timestamp,
}

/// The newest invitation of a row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct InvitationInvite {
    pub id: Uuid,
    pub kind: InvitationKind,
    pub standing: InvitationStanding,
    pub sent_at: Timestamp,
    pub expires_at: Timestamp,
}

/// One person of the tracker.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct InvitationRow {
    pub subject: InvitationSubject,
    /// The employee id or the draft id (see `subject`); what the bulk actions take.
    pub id: Uuid,
    /// Null for a draft without one yet.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub employee_code: Option<String>,
    /// The full name; for a draft the first and family name as far as entered.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub name_ar: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub name_en: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub org_unit_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub org_unit_name_ar: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub org_unit_name_en: Option<String>,
    /// Always null for a draft.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub work_location_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub work_location_name_ar: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub work_location_name_en: Option<String>,
    pub state: InvitationState,
    /// Employee: a user is linked to the file. Draft: the person joined his pre-hire space.
    pub linked: bool,
    /// The newest invitation to the work e-mail (employee) or of the live pre-hire space (draft);
    /// null without one.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub invite: Option<InvitationInvite>,
    /// The work e-mail on the file: where a new invitation goes. Always null for a draft.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub work_email: Option<String>,
    /// A personal e-mail is on the file (the address itself is read on the file, with its right).
    pub has_personal_email: bool,
}

/// A page of the tracker: drafts first (last saved first), then employees by employee code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct InvitationPage {
    pub items: Vec<InvitationRow>,
    pub page: PageInfo,
    /// True when the reader may read only some employees: the others are not listed.
    pub limited: bool,
}

/// How many people stand in each state, among those the other filters find, within the reader's
/// reach only. Each number is the length of the list filtered by that state.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct InvitationCounts {
    pub never_invited: i64,
    pub waiting: i64,
    pub accepted: i64,
    pub expired: i64,
    /// True when the reader may read only some employees: the others are not counted.
    pub limited: bool,
}

impl InvitationCounts {
    fn add(&mut self, state: InvitationState, count: i64) {
        match state {
            InvitationState::NeverInvited => self.never_invited += count,
            InvitationState::Waiting => self.waiting += count,
            InvitationState::Accepted => self.accepted += count,
            InvitationState::Expired => self.expired += count,
        }
    }
}

/// The filters of the tracker, combined with AND.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct InvitationFilter {
    /// `None` = everybody who has not accepted (the people still to follow up).
    pub state: Option<InvitationState>,
    /// This org unit or any unit below it.
    pub org_unit_id: Option<Uuid>,
    /// This work location (a draft has none).
    pub work_location_id: Option<Uuid>,
}

impl InvitationFilter {
    fn states(&self) -> Vec<InvitationState> {
        match self.state {
            Some(state) => vec![state],
            None => vec![
                InvitationState::NeverInvited,
                InvitationState::Waiting,
                InvitationState::Expired,
            ],
        }
    }
}

/// Who reads the tracker.
#[derive(Debug, Clone)]
pub struct InvitationReader {
    scope: EmployeeScope,
    /// He may enter employees for the whole company: the drafts are his to see and to act on.
    drafts: bool,
}

impl InvitationReader {
    /// The employees he may read are only some of them.
    pub fn limited(&self) -> bool {
        !self.scope.is_all()
    }

    /// He sees the drafts (and may re-send or cancel their pre-hire invitations).
    pub fn sees_drafts(&self) -> bool {
        self.drafts
    }
}

/// The caller's tenant transaction and what he may read in the tracker. Needs
/// `people.employee.read` at any scope (403 otherwise). The composition root reads the invitations
/// in the same transaction and commits it.
pub async fn open(ctx: &Ctx<'_>) -> Result<(TenantTx, InvitationReader), AppError> {
    let mut tx = ctx
        .database
        .begin_tenant(&ctx.caller.principal.tenant)
        .await?;
    let grants = ctx.caller.grants(&mut tx, EMPLOYEE_READ).await?;
    let scope = scope_of(&mut tx, &ctx.caller.principal, &grants).await?;
    let drafts = match ctx.caller.require(&mut tx, EMPLOYEE_WRITE).await {
        Ok(()) => true,
        Err(error) if error.code == ErrorCode::Forbidden => false,
        Err(error) => return Err(error),
    };
    Ok((tx, InvitationReader { scope, drafts }))
}

/// The employees of the tracker with their state ($1 tenant, $2 the ids in reach or NULL, $3 org
/// unit, $4 work location, $5–$9 the newest MEMBER invitation per address). SQL text only.
macro_rules! tracked {
    () => {
        "WITH inv AS ( \
           SELECT * FROM unnest($5::text[], $6::uuid[], $7::text[], $8::timestamptz[], $9::timestamptz[]) \
             AS t (email, invite_id, standing, sent_at, expires_at)), \
         r AS ( \
           SELECT e.id, e.employee_code, \
             concat_ws(' ', e.first_name_ar, e.second_name_ar, e.third_name_ar, e.family_name_ar) AS name_ar, \
             concat_ws(' ', e.first_name_en, e.second_name_en, e.third_name_en, e.family_name_en) AS name_en, \
             e.org_unit_id, u.name_ar AS org_unit_name_ar, u.name_en AS org_unit_name_en, \
             e.work_location_id, w.name_ar AS work_location_name_ar, w.name_en AS work_location_name_en, \
             e.work_email, (e.membership_id IS NOT NULL) AS linked, \
             (pd.personal_email_enc IS NOT NULL) AS has_personal_email, \
             inv.invite_id, inv.standing, inv.sent_at, inv.expires_at, \
             CASE WHEN e.membership_id IS NOT NULL OR inv.standing = 'ACCEPTED' THEN 'ACCEPTED' \
                  WHEN inv.standing = 'PENDING' THEN 'WAITING' \
                  WHEN inv.standing = 'EXPIRED' THEN 'EXPIRED' \
                  ELSE 'NEVER_INVITED' END AS state \
           FROM employees e \
           LEFT JOIN inv ON inv.email = e.work_email \
           LEFT JOIN org_units u ON u.tenant_id = e.tenant_id AND u.id = e.org_unit_id \
           LEFT JOIN work_locations w ON w.tenant_id = e.tenant_id AND w.id = e.work_location_id \
           LEFT JOIN employee_private_details pd ON pd.tenant_id = e.tenant_id AND pd.employee_id = e.id \
           WHERE e.tenant_id = $1 AND e.status = 'ACTIVE' \
             AND ($2::uuid[] IS NULL OR e.id = ANY ($2)) \
             AND ($3::uuid IS NULL OR e.org_unit_id IN ( \
                  WITH RECURSIVE sub (id) AS ( \
                    SELECT id FROM org_units WHERE tenant_id = $1 AND id = $3 \
                    UNION ALL \
                    SELECT o.id FROM org_units o JOIN sub ON o.parent_id = sub.id WHERE o.tenant_id = $1) \
                  SELECT id FROM sub)) \
             AND ($4::uuid IS NULL OR e.work_location_id = $4)) "
    };
}

/// The values of [`tracked!`]'s invitation part ($5–$9): the MEMBER facts, one per address.
struct MemberFacts {
    emails: Vec<String>,
    ids: Vec<Uuid>,
    standings: Vec<&'static str>,
    sent: Vec<DateTime<Utc>>,
    expires: Vec<DateTime<Utc>>,
}

impl MemberFacts {
    fn of(facts: &[InviteFact]) -> MemberFacts {
        let mut seen = HashSet::new();
        let mut out = MemberFacts {
            emails: Vec::new(),
            ids: Vec::new(),
            standings: Vec::new(),
            sent: Vec::new(),
            expires: Vec::new(),
        };
        for fact in facts {
            // One row per address, so the join never doubles an employee.
            if fact.kind != InvitationKind::Member || !seen.insert(fact.email.expose().as_str()) {
                continue;
            }
            out.emails.push(fact.email.expose().clone());
            out.ids.push(fact.id);
            out.standings.push(fact.standing.db_value());
            out.sent.push(fact.sent_at.as_datetime());
            out.expires.push(fact.expires_at.as_datetime());
        }
        out
    }
}

/// Binds [`tracked!`]'s $1–$9.
macro_rules! bind_tracked {
    ($query:expr, $tx:expr, $reader:expr, $filter:expr, $facts:expr) => {
        $query
            .bind(*$tx.tenant().tenant_id.as_uuid())
            .bind($reader.scope.ids())
            .bind($filter.org_unit_id)
            .bind($filter.work_location_id)
            .bind(&$facts.emails)
            .bind(&$facts.ids)
            .bind(&$facts.standings)
            .bind(&$facts.sent)
            .bind(&$facts.expires)
    };
}

fn state_texts(states: &[InvitationState]) -> Vec<&'static str> {
    states.iter().map(|state| state.db_value()).collect()
}

fn employee_row(row: &sqlx::postgres::PgRow) -> Result<InvitationRow, sqlx::Error> {
    let state: String = row.try_get("state")?;
    let invite = match row.try_get::<Option<Uuid>, _>("invite_id")? {
        None => None,
        Some(id) => {
            let standing: String = row.try_get("standing")?;
            let sent_at: DateTime<Utc> = row.try_get("sent_at")?;
            let expires_at: DateTime<Utc> = row.try_get("expires_at")?;
            Some(InvitationInvite {
                id,
                kind: InvitationKind::Member,
                standing: InvitationStanding::from_db(&standing)?,
                sent_at: Timestamp::from(sent_at),
                expires_at: Timestamp::from(expires_at),
            })
        }
    };
    Ok(InvitationRow {
        subject: InvitationSubject::Employee,
        id: row.try_get("id")?,
        employee_code: Some(row.try_get("employee_code")?),
        name_ar: Some(row.try_get("name_ar")?),
        name_en: Some(row.try_get("name_en")?),
        org_unit_id: row.try_get("org_unit_id")?,
        org_unit_name_ar: row.try_get("org_unit_name_ar")?,
        org_unit_name_en: row.try_get("org_unit_name_en")?,
        work_location_id: row.try_get("work_location_id")?,
        work_location_name_ar: row.try_get("work_location_name_ar")?,
        work_location_name_en: row.try_get("work_location_name_en")?,
        state: InvitationState::from_db(&state)?,
        linked: row.try_get("linked")?,
        invite,
        work_email: row.try_get("work_email")?,
        has_personal_email: row.try_get("has_personal_email")?,
    })
}

fn employee_rows(rows: &[sqlx::postgres::PgRow]) -> Result<Vec<InvitationRow>, AppError> {
    rows.iter()
        .map(employee_row)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("read invitation row"))
}

/// The state of a draft: its person joined the live space, or else where the space's newest
/// invitation stands.
fn draft_state(joined: bool, invite: Option<&InviteFact>) -> InvitationState {
    if joined {
        return InvitationState::Accepted;
    }
    match invite.map(|fact| fact.standing) {
        Some(InvitationStanding::Accepted) => InvitationState::Accepted,
        Some(InvitationStanding::Pending) => InvitationState::Waiting,
        Some(InvitationStanding::Expired) => InvitationState::Expired,
        Some(InvitationStanding::Revoked) | None => InvitationState::NeverInvited,
    }
}

/// The live drafts as rows (last saved first), in every state, for a reader who sees them: those of
/// the filter's org unit (with the units below it); none when a work location is asked for (a draft
/// has none).
async fn draft_rows(
    tx: &mut TenantTx,
    ctx: &Ctx<'_>,
    reader: &InvitationReader,
    facts: &[InviteFact],
    filter: &InvitationFilter,
) -> Result<Vec<InvitationRow>, AppError> {
    if !reader.drafts || filter.work_location_id.is_some() {
        return Ok(Vec::new());
    }
    let mut people = drafts::live_people(tx, ctx.keyring).await?;
    let tenant = *tx.tenant().tenant_id.as_uuid();
    if let Some(unit) = filter.org_unit_id {
        let units: Vec<Uuid> = sqlx::query_scalar(
            "WITH RECURSIVE sub (id) AS ( \
               SELECT id FROM org_units WHERE tenant_id = $1 AND id = $2 \
               UNION ALL \
               SELECT o.id FROM org_units o JOIN sub ON o.parent_id = sub.id WHERE o.tenant_id = $1) \
             SELECT id FROM sub",
        )
        .bind(tenant)
        .bind(unit)
        .fetch_all(&mut **tx)
        .await
        .map_err(query_failed("read org unit subtree"))?;
        people.retain(|(_, data)| data.org_unit_id.is_some_and(|id| units.contains(&id)));
    }
    if people.is_empty() {
        return Ok(Vec::new());
    }
    let ids: Vec<Uuid> = people.iter().map(|(id, _)| *id).collect();
    let spaces: HashMap<Uuid, (Uuid, bool)> = sqlx::query_as::<_, (Uuid, Uuid, bool)>(
        "SELECT draft_id, id, membership_id IS NOT NULL FROM prehire_spaces \
         WHERE tenant_id = $1 AND draft_id = ANY ($2) AND status IN ('OPEN', 'SUBMITTED')",
    )
    .bind(tenant)
    .bind(&ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read pre-hire spaces"))?
    .into_iter()
    .map(|(draft, space, joined)| (draft, (space, joined)))
    .collect();
    let unit_ids: Vec<Uuid> = people
        .iter()
        .filter_map(|(_, data)| data.org_unit_id)
        .collect();
    let units: HashMap<Uuid, (String, String)> = sqlx::query_as::<_, (Uuid, String, String)>(
        "SELECT id, name_ar, name_en FROM org_units WHERE tenant_id = $1 AND id = ANY ($2)",
    )
    .bind(tenant)
    .bind(&unit_ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read org unit names"))?
    .into_iter()
    .map(|(id, name_ar, name_en)| (id, (name_ar, name_en)))
    .collect();
    let by_space: HashMap<Uuid, &InviteFact> = facts
        .iter()
        .filter(|fact| fact.kind == InvitationKind::Prehire)
        .filter_map(|fact| fact.prehire_space_id.map(|space| (space, fact)))
        .collect();
    Ok(people
        .into_iter()
        .map(|(id, data)| draft_row(id, &data, spaces.get(&id), &by_space, &units))
        .collect())
}

fn draft_row(
    id: Uuid,
    data: &EmployeeDraftData,
    space: Option<&(Uuid, bool)>,
    by_space: &HashMap<Uuid, &InviteFact>,
    units: &HashMap<Uuid, (String, String)>,
) -> InvitationRow {
    let joined = space.is_some_and(|(_, joined)| *joined);
    let invite = space.and_then(|(space, _)| by_space.get(space).copied());
    // A unit that is gone since the draft was saved shows as none.
    let unit = data
        .org_unit_id
        .and_then(|id| units.get(&id).map(|names| (id, names)));
    InvitationRow {
        subject: InvitationSubject::Draft,
        id,
        employee_code: drafts::filled(&data.employee_code),
        name_ar: drafts::short_name(&data.first_name_ar, &data.family_name_ar),
        name_en: drafts::short_name(&data.first_name_en, &data.family_name_en),
        org_unit_id: unit.map(|(id, _)| id),
        org_unit_name_ar: unit.map(|(_, names)| names.0.clone()),
        org_unit_name_en: unit.map(|(_, names)| names.1.clone()),
        work_location_id: None,
        work_location_name_ar: None,
        work_location_name_en: None,
        state: draft_state(joined, invite),
        linked: joined,
        invite: invite.map(|fact| InvitationInvite {
            id: fact.id,
            kind: InvitationKind::Prehire,
            standing: fact.standing,
            sent_at: fact.sent_at,
            expires_at: fact.expires_at,
        }),
        work_email: None,
        has_personal_email: false,
    }
}

/// The first character of the cursor key of the draft part (an employee code never has it).
const DRAFT_CURSOR: &str = "~D";

/// Where a page starts: after this many drafts, or after this (employee code, id).
enum Start {
    Drafts(usize),
    Employees(String, Uuid),
}

fn start_of(cursor: Option<&str>) -> Result<Start, AppError> {
    let Some(cursor) = cursor else {
        return Ok(Start::Drafts(0));
    };
    let invalid = || AppError::validation(vec![field_error("cursor", "INVALID_VALUE")]);
    let (key, id) = decode_cursor(cursor)?;
    match key.strip_prefix(DRAFT_CURSOR) {
        Some(skip) if id.is_nil() => skip.parse().map(Start::Drafts).map_err(|_| invalid()),
        None if !id.is_nil() => Ok(Start::Employees(key, id)),
        _ => Err(invalid()),
    }
}

/// A page of the tracker, in `tx` of [`open`]: the drafts the filters find (for a reader who sees
/// them), then the employees. 400 `cursor` INVALID_VALUE for a cursor of another list.
pub async fn list(
    tx: &mut TenantTx,
    ctx: &Ctx<'_>,
    reader: &InvitationReader,
    facts: &[InviteFact],
    filter: &InvitationFilter,
    page: &PageRequest,
) -> Result<InvitationPage, AppError> {
    let limit = usize::try_from(page.limit).unwrap_or(usize::MAX);
    let (mut items, after, drafts_seen) = match start_of(page.cursor.as_deref())? {
        Start::Drafts(skip) => {
            let wanted = filter.states();
            let mut shown: Vec<InvitationRow> = draft_rows(tx, ctx, reader, facts, filter)
                .await?
                .into_iter()
                .filter(|row| wanted.contains(&row.state))
                .skip(skip)
                .take(limit + 1)
                .collect();
            if shown.len() > limit {
                shown.truncate(limit);
                let page = encode_cursor(&format!("{DRAFT_CURSOR}{}", skip + limit), Uuid::nil())?;
                return Ok(InvitationPage {
                    items: shown,
                    page,
                    limited: reader.limited(),
                });
            }
            let seen = skip + shown.len();
            (shown, None, seen)
        }
        Start::Employees(code, id) => (Vec::new(), Some((code, id)), 0),
    };
    let room = limit - items.len();
    let member = MemberFacts::of(facts);
    let states = state_texts(&filter.states());
    let rows = bind_tracked!(
        sqlx::query(concat!(
            tracked!(),
            "SELECT * FROM r WHERE r.state = ANY ($10) \
               AND ($11::text IS NULL OR (r.employee_code, r.id) > ($11, $12)) \
             ORDER BY r.employee_code, r.id LIMIT $13"
        )),
        tx,
        reader,
        filter,
        member
    )
    .bind(&states)
    .bind(after.as_ref().map(|(code, _)| code.as_str()))
    .bind(after.as_ref().map(|(_, id)| *id))
    .bind(i64::try_from(room + 1).unwrap_or(i64::MAX))
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list invitations"))?;
    let mut employees = employee_rows(&rows)?;
    let more = employees.len() > room;
    employees.truncate(room);
    items.extend(employees);
    let page = match items.last() {
        Some(last) if more => match (last.subject, last.employee_code.as_deref()) {
            (InvitationSubject::Employee, Some(code)) => encode_cursor(code, last.id)?,
            // The page ended with the last draft: the next one starts at the first employee.
            _ => encode_cursor(&format!("{DRAFT_CURSOR}{drafts_seen}"), Uuid::nil())?,
        },
        _ => PageInfo::last(),
    };
    Ok(InvitationPage {
        items,
        page,
        limited: reader.limited(),
    })
}

/// How many people stand in each state among those the org unit and work location filters find
/// (the state filter is ignored), in `tx` of [`open`].
pub async fn counts(
    tx: &mut TenantTx,
    ctx: &Ctx<'_>,
    reader: &InvitationReader,
    facts: &[InviteFact],
    filter: &InvitationFilter,
) -> Result<InvitationCounts, AppError> {
    let mut counts = InvitationCounts {
        limited: reader.limited(),
        ..InvitationCounts::default()
    };
    for draft in draft_rows(tx, ctx, reader, facts, filter).await? {
        counts.add(draft.state, 1);
    }
    let member = MemberFacts::of(facts);
    let rows: Vec<(String, i64)> = bind_tracked!(
        sqlx::query_as(concat!(
            tracked!(),
            "SELECT r.state, count(*) FROM r GROUP BY r.state"
        )),
        tx,
        reader,
        filter,
        member
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("count invitations"))?;
    for (state, count) in rows {
        let state =
            InvitationState::from_db(&state).map_err(query_failed("read invitation count"))?;
        counts.add(state, count);
    }
    Ok(counts)
}

// --- bulk actions -----------------------------------------------------------------------------------

/// What a bulk action does with the chosen rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvitationAction {
    Send,
    Resend,
    Cancel,
}

/// What the invitations' owner is asked to do for one row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InvitationStep {
    /// A new MEMBER invitation to the employee's work e-mail.
    InviteMember { email: Pii<String> },
    /// The MEMBER invitation is sent again.
    ResendMember { invite_id: Uuid },
    /// The MEMBER invitation is cancelled.
    RevokeMember { invite_id: Uuid },
    /// The pre-hire invitation of the draft is sent again (as from the draft).
    ResendPrehire { draft_id: Uuid },
    /// The pre-hire invitation of the draft is cancelled (as from the draft: its space closes).
    CancelPrehire { draft_id: Uuid },
}

/// Why a row is left out of a bulk action (the `code` of its result).
pub mod skip {
    /// Not a person of the tracker within the caller's reach (unknown, inactive, another
    /// company's, or out of his grants).
    pub const NOT_FOUND: &str = "NOT_FOUND";
    /// Signed in already: nothing to send or cancel.
    pub const ALREADY_ACCEPTED: &str = "ALREADY_ACCEPTED";
    /// An invitation is open: send it again instead.
    pub const ALREADY_WAITING: &str = "ALREADY_WAITING";
    /// No invitation to send again or to cancel.
    pub const NOT_INVITED: &str = "NOT_INVITED";
    /// No work e-mail on the file to send to.
    pub const NO_WORK_EMAIL: &str = "NO_WORK_EMAIL";
    /// The first invitation of a draft is sent from the draft (it needs the address and the
    /// sections to fill).
    pub const PREHIRE_FROM_DRAFT: &str = "PREHIRE_FROM_DRAFT";
}

/// One chosen row and what to do with it, or the code it is skipped with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvitationTarget {
    pub id: Uuid,
    pub step: Result<InvitationStep, &'static str>,
}

/// The step of `action` for one row (pure: the rules of the bulk actions).
pub fn step_of(
    action: InvitationAction,
    row: &InvitationRow,
) -> Result<InvitationStep, &'static str> {
    use InvitationState::{Accepted, Expired, NeverInvited, Waiting};
    if row.state == Accepted {
        return Err(skip::ALREADY_ACCEPTED);
    }
    let invite = row.invite.as_ref().map(|invite| invite.id);
    match (row.subject, action) {
        (InvitationSubject::Employee, InvitationAction::Send) => match row.state {
            Waiting => Err(skip::ALREADY_WAITING),
            _ => match &row.work_email {
                Some(email) => Ok(InvitationStep::InviteMember {
                    email: Pii::new(email.clone()),
                }),
                None => Err(skip::NO_WORK_EMAIL),
            },
        },
        (InvitationSubject::Employee, InvitationAction::Resend | InvitationAction::Cancel) => {
            match (row.state, invite) {
                (Waiting | Expired, Some(invite_id)) if action == InvitationAction::Resend => {
                    Ok(InvitationStep::ResendMember { invite_id })
                }
                (Waiting | Expired, Some(invite_id)) => {
                    Ok(InvitationStep::RevokeMember { invite_id })
                }
                _ => Err(skip::NOT_INVITED),
            }
        }
        (InvitationSubject::Draft, InvitationAction::Send) => Err(skip::PREHIRE_FROM_DRAFT),
        // A cancelled or lost link of a live space may be sent again, as from the draft.
        (InvitationSubject::Draft, InvitationAction::Resend) => match invite {
            Some(_) => Ok(InvitationStep::ResendPrehire { draft_id: row.id }),
            None => Err(skip::NOT_INVITED),
        },
        (InvitationSubject::Draft, InvitationAction::Cancel) => match row.state {
            Waiting | Expired => Ok(InvitationStep::CancelPrehire { draft_id: row.id }),
            Accepted | NeverInvited => Err(skip::NOT_INVITED),
        },
    }
}

/// What `action` does with each of `ids` (in their order, each once), in `tx` of [`open`]. An id
/// that is not a row of the tracker within the reader's reach is skipped as NOT_FOUND, whatever it
/// is. 400 `ids` COUNT_OUT_OF_RANGE for none or more than [`MAX_BULK`].
pub async fn targets(
    tx: &mut TenantTx,
    ctx: &Ctx<'_>,
    reader: &InvitationReader,
    facts: &[InviteFact],
    action: InvitationAction,
    ids: &[Uuid],
) -> Result<Vec<InvitationTarget>, AppError> {
    let mut seen = HashSet::new();
    let ids: Vec<Uuid> = ids.iter().copied().filter(|id| seen.insert(*id)).collect();
    if ids.is_empty() || ids.len() > MAX_BULK {
        return Err(AppError::validation(vec![field_error(
            "ids",
            "COUNT_OUT_OF_RANGE",
        )]));
    }
    let everybody = InvitationFilter::default();
    let member = MemberFacts::of(facts);
    let rows = bind_tracked!(
        sqlx::query(concat!(
            tracked!(),
            "SELECT * FROM r WHERE r.id = ANY ($10)"
        )),
        tx,
        reader,
        everybody,
        member
    )
    .bind(&ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read invitation targets"))?;
    let mut found: HashMap<Uuid, InvitationRow> = employee_rows(&rows)?
        .into_iter()
        .map(|row| (row.id, row))
        .collect();
    if found.len() < ids.len() {
        for row in draft_rows(tx, ctx, reader, facts, &everybody).await? {
            if seen.contains(&row.id) {
                found.insert(row.id, row);
            }
        }
    }
    Ok(ids
        .into_iter()
        .map(|id| InvitationTarget {
            id,
            step: match found.get(&id) {
                Some(row) => step_of(action, row),
                None => Err(skip::NOT_FOUND),
            },
        })
        .collect())
}

/// The rows a bulk action names.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct InvitationBulkInput {
    /// 1–100 row ids of the tracker (employee or draft ids); a repeated id counts once.
    pub ids: Vec<Uuid>,
}

/// The rows to invite, and the roles they get when they accept.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct InvitationSendInput {
    /// 1–100 row ids of the tracker (employee or draft ids); a repeated id counts once.
    pub ids: Vec<Uuid>,
    /// 1 to 20 role codes of the company; each must be one the caller may hand out, never `owner`.
    pub role_codes: Vec<String>,
}

/// What happened to one row of a bulk action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum InvitationOutcome {
    /// Sent, sent again or cancelled.
    Done,
    /// Left as it was; `code` says why.
    Skipped,
    /// Tried and refused; `code` says why. Nothing changed for this row.
    Failed,
}

/// One row of a bulk action's answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct InvitationResult {
    pub id: Uuid,
    pub outcome: InvitationOutcome,
    /// Null when DONE. SKIPPED: NOT_FOUND (not a row within the caller's reach), ALREADY_ACCEPTED,
    /// ALREADY_WAITING, NOT_INVITED, NO_WORK_EMAIL, PREHIRE_FROM_DRAFT. FAILED: FORBIDDEN (the
    /// caller may not send, or may not hand out these roles), DELIVERY_FAILED (the e-mail could not
    /// be ordered; retry), or the code the invitation routes answer (INVITE_OPEN, UNKNOWN_ROLE, ...).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub code: Option<String>,
}

/// The answer of a bulk action: one result per chosen row, in the order asked, and the totals.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct InvitationBulkResult {
    pub results: Vec<InvitationResult>,
    pub done: u32,
    pub skipped: u32,
    pub failed: u32,
}

impl InvitationBulkResult {
    pub fn of(results: Vec<InvitationResult>) -> InvitationBulkResult {
        let count = |outcome: InvitationOutcome| {
            let found = results.iter().filter(|result| result.outcome == outcome);
            u32::try_from(found.count()).unwrap_or(u32::MAX)
        };
        InvitationBulkResult {
            done: count(InvitationOutcome::Done),
            skipped: count(InvitationOutcome::Skipped),
            failed: count(InvitationOutcome::Failed),
            results,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(subject: InvitationSubject, state: InvitationState, invited: bool) -> InvitationRow {
        let at = Timestamp::from(DateTime::<Utc>::UNIX_EPOCH);
        InvitationRow {
            subject,
            id: Uuid::from_u128(7),
            employee_code: None,
            name_ar: None,
            name_en: None,
            org_unit_id: None,
            org_unit_name_ar: None,
            org_unit_name_en: None,
            work_location_id: None,
            work_location_name_ar: None,
            work_location_name_en: None,
            state,
            linked: false,
            invite: invited.then_some(InvitationInvite {
                id: Uuid::from_u128(9),
                kind: InvitationKind::Member,
                standing: InvitationStanding::Pending,
                sent_at: at,
                expires_at: at,
            }),
            work_email: Some("synthetic@example.test".to_owned()),
            has_personal_email: false,
        }
    }

    #[test]
    fn accepted_rows_are_skipped_by_every_action() {
        for subject in [InvitationSubject::Employee, InvitationSubject::Draft] {
            for action in [
                InvitationAction::Send,
                InvitationAction::Resend,
                InvitationAction::Cancel,
            ] {
                let accepted = row(subject, InvitationState::Accepted, true);
                assert_eq!(step_of(action, &accepted), Err(skip::ALREADY_ACCEPTED));
            }
        }
    }

    #[test]
    fn an_employee_is_sent_resent_and_cancelled_by_state() {
        use InvitationAction::{Cancel, Resend, Send};
        use InvitationState::{Expired, NeverInvited, Waiting};
        let employee = InvitationSubject::Employee;
        let invite_id = Uuid::from_u128(9);
        assert!(matches!(
            step_of(Send, &row(employee, NeverInvited, false)),
            Ok(InvitationStep::InviteMember { .. })
        ));
        assert!(matches!(
            step_of(Send, &row(employee, Expired, true)),
            Ok(InvitationStep::InviteMember { .. })
        ));
        assert_eq!(
            step_of(Send, &row(employee, Waiting, true)),
            Err(skip::ALREADY_WAITING)
        );
        let mut no_address = row(employee, NeverInvited, false);
        no_address.work_email = None;
        assert_eq!(step_of(Send, &no_address), Err(skip::NO_WORK_EMAIL));
        for state in [Waiting, Expired] {
            assert_eq!(
                step_of(Resend, &row(employee, state, true)),
                Ok(InvitationStep::ResendMember { invite_id })
            );
            assert_eq!(
                step_of(Cancel, &row(employee, state, true)),
                Ok(InvitationStep::RevokeMember { invite_id })
            );
        }
        // A cancelled invitation reads NEVER_INVITED: it is sent anew, not again.
        for action in [Resend, Cancel] {
            assert_eq!(
                step_of(action, &row(employee, NeverInvited, true)),
                Err(skip::NOT_INVITED)
            );
        }
    }

    #[test]
    fn a_draft_is_never_first_invited_from_the_tracker() {
        use InvitationAction::{Cancel, Resend, Send};
        use InvitationState::{Expired, NeverInvited, Waiting};
        let draft = InvitationSubject::Draft;
        let draft_id = Uuid::from_u128(7);
        assert_eq!(
            step_of(Send, &row(draft, NeverInvited, false)),
            Err(skip::PREHIRE_FROM_DRAFT)
        );
        for state in [Waiting, Expired, NeverInvited] {
            assert_eq!(
                step_of(Resend, &row(draft, state, true)),
                Ok(InvitationStep::ResendPrehire { draft_id })
            );
        }
        assert_eq!(
            step_of(Resend, &row(draft, NeverInvited, false)),
            Err(skip::NOT_INVITED)
        );
        assert_eq!(
            step_of(Cancel, &row(draft, Waiting, true)),
            Ok(InvitationStep::CancelPrehire { draft_id })
        );
        assert_eq!(
            step_of(Cancel, &row(draft, NeverInvited, true)),
            Err(skip::NOT_INVITED)
        );
    }

    #[test]
    fn a_draft_reads_its_space_and_its_newest_invitation() {
        let at = Timestamp::from(DateTime::<Utc>::UNIX_EPOCH);
        let fact = |standing| InviteFact {
            id: Uuid::from_u128(1),
            kind: InvitationKind::Prehire,
            email: Pii::new("synthetic@example.test".to_owned()),
            prehire_space_id: Some(Uuid::from_u128(2)),
            standing,
            sent_at: at,
            expires_at: at,
        };
        assert_eq!(draft_state(false, None), InvitationState::NeverInvited);
        assert_eq!(
            draft_state(true, Some(&fact(InvitationStanding::Revoked))),
            InvitationState::Accepted
        );
        for (standing, state) in [
            (InvitationStanding::Pending, InvitationState::Waiting),
            (InvitationStanding::Expired, InvitationState::Expired),
            (InvitationStanding::Revoked, InvitationState::NeverInvited),
        ] {
            assert_eq!(draft_state(false, Some(&fact(standing))), state);
        }
    }

    #[test]
    fn states_and_cursors_read_back() {
        for state in [
            InvitationState::NeverInvited,
            InvitationState::Waiting,
            InvitationState::Accepted,
            InvitationState::Expired,
        ] {
            assert_eq!(InvitationState::from_db(state.db_value()).unwrap(), state);
        }
        assert!(matches!(start_of(None), Ok(Start::Drafts(0))));
        let drafts = encode_cursor("~D12", Uuid::nil()).unwrap();
        assert!(matches!(
            start_of(drafts.next_cursor()),
            Ok(Start::Drafts(12))
        ));
        let id = Uuid::from_u128(5);
        let employees = encode_cursor("E-1", id).unwrap();
        assert!(matches!(
            start_of(employees.next_cursor()),
            Ok(Start::Employees(code, found)) if code == "E-1" && found == id
        ));
        let other = encode_cursor("E-1", Uuid::nil()).unwrap();
        assert!(start_of(other.next_cursor()).is_err());
    }

    #[test]
    fn the_default_filter_leaves_out_who_accepted() {
        let states = InvitationFilter::default().states();
        assert!(!states.contains(&InvitationState::Accepted));
        assert_eq!(states.len(), 3);
    }
}
