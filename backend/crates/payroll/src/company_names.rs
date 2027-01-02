//! The company's own addition and deduction names, put in order (card T-0170, migrations 0044 and 0054):
//! rename, stop, use again, and for a deduction what allows it. A name is never deleted and never changes
//! its line code. Joining two names is in [`crate::name_join`].
//!
//! What a rename changes: the list, the suggestions, and the open runs. Their entries show the new name at
//! once; a CALCULATED run that uses it must be calculated again before it goes to approval
//! (`needs_recalculation`), so its payslips get the new name too. What it never changes: a run that was sent
//! for approval or locked. Its payslips carry the names they were calculated with, frozen with the payslip,
//! and its entries show the name saved with them.
//!
//! The legal basis of a deduction is a record for HR ([`DeductionBasis`]): it changes no amount and no limit
//! of the calculation. Without one, entries are still saved; the entry list warns ([`legal_warnings`]).
//!
//! The names themselves and the note of a basis are in no log and no audit row. The row points to the name by
//! its id (`entity_id`): audit keeps changed fields only, and the code never changes.

use std::collections::{BTreeSet, HashMap};

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use chrono::{DateTime, NaiveDate, Utc};
use db::TenantTx;
use kernel::{AppError, Money, Timestamp};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::entry_names::{EntryItem, clean, item_of, match_key, same_item_key, spellings};
use crate::name_join::is_joined;
use crate::payslips::payslips_of;
use crate::runs::{EntryKind, RunEntry};
use crate::{Payroll, RUN_MANAGE, conflict, invalid, legal_limits, query_failed};

pub const ENTRY_NAME_UPDATED: Action = Action::new("payroll.entry_name.update");

macro_rules! names_from {
    () => {
        "SELECT n.code, n.kind, n.name_ar, n.name_en, n.stopped_at, n.created_at, \
                n.joined_into, n.legal_basis, n.legal_basis_note, \
                count(e.id) AS entry_count, max(r.period_start) AS last_month \
         FROM payroll_entry_names n \
         LEFT JOIN payroll_run_entries e ON e.tenant_id = n.tenant_id AND e.code = n.code \
         LEFT JOIN payroll_runs r ON r.tenant_id = e.tenant_id AND r.id = e.run_id \
         WHERE n.tenant_id = $1"
    };
}

/// Longest note of a legal basis, in characters.
pub(crate) const MAX_BASIS_NOTE: usize = 500;

/// What allows a deduction with this name (Labor Law Art. 92; R-DD-01 in
/// `ai-workspace/knowledge/saudi-labor-rules.md`). Recorded by HR, not checked by the system.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DeductionBasis {
    /// Each employee agreed in writing.
    WrittenConsent,
    /// Repayment of a loan from the employer.
    EmployerLoan,
    /// Social insurance and other contributions the law asks for.
    Statutory,
    SavingsFund,
    /// The employer's scheme for owning a home.
    HousingScheme,
    /// A fine for a violation, or the amount of damaged property.
    ViolationOrDamage,
    /// A debt by court judgment.
    CourtOrder,
}

impl DeductionBasis {
    const ALL: [DeductionBasis; 7] = [
        DeductionBasis::WrittenConsent,
        DeductionBasis::EmployerLoan,
        DeductionBasis::Statutory,
        DeductionBasis::SavingsFund,
        DeductionBasis::HousingScheme,
        DeductionBasis::ViolationOrDamage,
        DeductionBasis::CourtOrder,
    ];

    pub(crate) const fn db_value(self) -> &'static str {
        match self {
            DeductionBasis::WrittenConsent => "WRITTEN_CONSENT",
            DeductionBasis::EmployerLoan => "EMPLOYER_LOAN",
            DeductionBasis::Statutory => "STATUTORY",
            DeductionBasis::SavingsFund => "SAVINGS_FUND",
            DeductionBasis::HousingScheme => "HOUSING_SCHEME",
            DeductionBasis::ViolationOrDamage => "VIOLATION_OR_DAMAGE",
            DeductionBasis::CourtOrder => "COURT_ORDER",
        }
    }

    pub(crate) fn from_db(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|basis| basis.db_value() == value)
    }
}

/// A name HR typed once and the company remembers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct CompanyEntryName {
    /// Its line code: never changes, also when the name does.
    pub code: String,
    pub kind: EntryKind,
    pub name_ar: String,
    /// Null: no English name, the Arabic one is shown.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub name_en: Option<String>,
    /// Since when it is no longer used: not offered, and refused for new entries (`NAME_STOPPED`). Null: in use.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub stopped_at: Option<Timestamp>,
    /// Entries in all runs that carry it.
    pub entry_count: i64,
    /// The newest payroll month with such an entry (`YYYY-MM`). Null: none.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub last_month: Option<String>,
    pub created_at: Timestamp,
    /// The code of the name that took this one over. Such a name is stopped for good: typing it finds the
    /// other one, and only the runs that were sent or locked before still carry it. Null: not joined.
    pub joined_into: Option<String>,
    /// DEDUCTION: what allows it, as HR recorded it. Null: not recorded (and for every ADDITION).
    pub legal_basis: Option<DeductionBasis>,
    /// HR's own words to the legal basis. Null: none.
    pub legal_basis_note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct CompanyEntryNameList {
    /// Additions, then deductions, by Arabic name; the stopped ones too.
    pub items: Vec<CompanyEntryName>,
}

/// What changes; a field that is not sent stays as it is.
#[derive(Debug, Clone, Default, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct CompanyEntryNamePatch {
    /// The new name, with the limits of `name_ar` of a new entry.
    pub name_ar: Option<String>,
    /// The new English name; an empty text removes it.
    pub name_en: Option<String>,
    /// true: stop using it; false: use it again.
    pub stopped: Option<bool>,
    /// What allows a deduction with this name; null removes it, with its note. An ADDITION has none
    /// (`legal_basis` NOT_ALLOWED).
    #[cfg_attr(feature = "openapi", schema(value_type = Option<DeductionBasis>))]
    #[serde(default, deserialize_with = "present")]
    pub legal_basis: Option<Option<DeductionBasis>>,
    /// Up to 500 characters, only with a legal basis (else `legal_basis` REQUIRED); an empty text removes
    /// it. For HR only: never on a payslip.
    pub legal_basis_note: Option<String>,
}

/// A field that is present (`Some`), with its value or null.
fn present<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Option<DeductionBasis>>, D::Error> {
    Option::<DeductionBasis>::deserialize(deserializer).map(Some)
}

/// What to check for the lawfulness of a deduction: something is missing, or it is above a special limit of
/// the law ([`crate::legal_limits`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LegalGap {
    /// No legal basis is recorded for the name.
    BasisMissing,
    /// The name needs the employee's written consent, and the entry has no file that can be opened.
    ConsentFileMissing,
    /// Legal basis EMPLOYER_LOAN: this deduction is more than 10 % of the wage due (Art. 92).
    LoanAboveTenth,
    /// Legal basis COURT_ORDER: the employee's court debts of the month are more than a quarter of the wage
    /// due (Art. 92). The judgment may say otherwise.
    CourtDebtAboveQuarter,
    /// Legal basis VIOLATION_OR_DAMAGE, or the listed type DAMAGE_OR_LOSS: together more than the wage of
    /// five days in the month (Art. 91).
    DamageAboveFiveDays,
}

/// A hint about one entry. It refuses nothing and changes no amount.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EntryLegalWarning {
    pub entry_id: Uuid,
    pub gap: LegalGap,
    /// Above a limit: what is taken, of this entry (LOAN_ABOVE_TENTH) or of all the employee's entries under
    /// that limit. Otherwise null.
    pub amount: Option<Money>,
    /// Above a limit: the most the law allows, from the last calculation of the run. Otherwise null.
    pub limit: Option<Money>,
}

/// Needs `payroll.run.manage`.
pub async fn list(module: &Payroll, caller: &Caller<'_>) -> Result<CompanyEntryNameList, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RUN_MANAGE).await?;
    let rows = sqlx::query(concat!(
        names_from!(),
        " GROUP BY n.id ORDER BY n.kind, n.name_ar, n.id"
    ))
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_all(&mut *tx)
    .await
    .map_err(query_failed("list company entry names"))?;
    let items = rows
        .iter()
        .map(to_name)
        .collect::<Result<Vec<_>, _>>()
        .map_err(query_failed("decode company entry name"))?;
    tx.commit().await?;
    Ok(CompanyEntryNameList { items })
}

/// Needs `payroll.run.manage`. 404 unknown code; 400 as for the name of a new entry, and for a legal basis
/// see [`CompanyEntryNamePatch`]; 409 `name_ar` NAME_TAKEN (another name of the kind is the same name) or
/// LISTED_NAME (every company has that type); 409 `code` NAME_JOINED (it lives on as another name).
/// Audited (the id of the name and what kind of change, no name).
pub async fn update(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    code: &str,
    patch: &CompanyEntryNamePatch,
) -> Result<CompanyEntryName, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    caller.require(&mut tx, RUN_MANAGE).await?;
    // The open runs first and the name second, as a new entry locks them: no deadlock, and a calculation
    // that is running ends before the name changes.
    lock_open_runs(&mut tx).await?;
    lock_names(&mut tx, &[code]).await?;
    let before = one(&mut tx, code).await?.ok_or_else(AppError::not_found)?;
    if before.joined_into.is_some() {
        return Err(is_joined("code"));
    }
    let Some(change) = change_in(&mut tx, &before, patch).await? else {
        return Ok(before);
    };
    let NameChange {
        renamed,
        stopped,
        basis,
        basis_note,
    } = change;
    let name_id = id_of(&mut tx, code).await?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: ENTRY_NAME_UPDATED,
            entity_type: "payroll_entry_name",
            entity_id: Some(name_id),
            before: Some(json!({
                "stopped": before.stopped_at.is_some(), "legal_basis": before.legal_basis,
            })),
            after: Some(json!({
                "stopped": stopped, "renamed": renamed, "legal_basis": basis,
                "legal_basis_note_changed": basis_note != before.legal_basis_note,
            })),
        },
    )
    .await?;
    let after = one(&mut tx, code).await?.ok_or_else(AppError::internal)?;
    tx.commit().await?;
    Ok(after)
}

/// What [`change_in`] wrote.
pub(crate) struct NameChange {
    pub renamed: bool,
    pub stopped: bool,
    pub basis: Option<DeductionBasis>,
    pub basis_note: Option<String>,
}

fn name_taken() -> AppError {
    conflict(
        "The company already has this name.",
        "name_ar",
        "NAME_TAKEN",
    )
}

/// Checks and writes `patch` on a name that is not joined; `None` when it changes nothing. The caller holds the open runs and
/// the name, and audits. A calculated run that uses a renamed name asks for a new calculation.
pub(crate) async fn change_in(
    tx: &mut TenantTx,
    before: &CompanyEntryName,
    patch: &CompanyEntryNamePatch,
) -> Result<Option<NameChange>, AppError> {
    let code = before.code.as_str();
    let (name_ar, name_en) = new_names(before, patch)?;
    let renamed = name_ar != before.name_ar || name_en != before.name_en;
    let stopped = patch.stopped.unwrap_or(before.stopped_at.is_some());
    let (basis, basis_note) = new_basis(before, patch)?;
    let same_basis = basis == before.legal_basis && basis_note == before.legal_basis_note;
    if !renamed && same_basis && stopped == before.stopped_at.is_some() {
        return Ok(None);
    }
    if match_key(&name_ar) != match_key(&before.name_ar) {
        // The same name with the other word for a deduction (T-0278 S10); the unique key refuses the same word.
        let taken: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM payroll_entry_names \
             WHERE tenant_id = $1 AND kind = $2 AND code <> $3 AND match_key = ANY($4))",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(before.kind.db_value())
        .bind(code)
        .bind(spellings(&name_ar))
        .fetch_one(&mut **tx)
        .await
        .map_err(query_failed("look for a taken entry name"))?;
        if taken {
            return Err(name_taken());
        }
    }
    sqlx::query(
        "UPDATE payroll_entry_names SET name_ar = $3, match_key = $4, name_en = $5, match_key_en = $6, \
                stopped_at = CASE WHEN $7 THEN COALESCE(stopped_at, now()) END, \
                legal_basis = $8, legal_basis_note = $9 \
         WHERE tenant_id = $1 AND code = $2",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(code)
    .bind(&name_ar)
    .bind(match_key(&name_ar))
    .bind(&name_en)
    .bind(name_en.as_deref().map(match_key).unwrap_or_default())
    .bind(stopped)
    .bind(basis.map(DeductionBasis::db_value))
    .bind(&basis_note)
    .execute(&mut **tx)
    .await
    .map_err(|error| {
        if error.as_database_error().and_then(|e| e.constraint())
            == Some("payroll_entry_names_match_key")
        {
            name_taken()
        } else {
            query_failed("update entry name")(error)
        }
    })?;
    if renamed {
        sqlx::query(
            "UPDATE payroll_runs r SET needs_recalculation = true \
             WHERE r.tenant_id = $1 AND r.status = 'CALCULATED' AND NOT r.needs_recalculation \
               AND EXISTS (SELECT 1 FROM payroll_run_entries e \
                           WHERE e.tenant_id = r.tenant_id AND e.run_id = r.id AND e.code = $2)",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(code)
        .execute(&mut **tx)
        .await
        .map_err(query_failed("mark runs for recalculation"))?;
    }
    Ok(Some(NameChange {
        renamed,
        stopped,
        basis,
        basis_note,
    }))
}

/// The names after the change, checked like those of a new entry. Names that stay as they are are not
/// checked again (a rule may be younger than the name); the other word for a deduction is the same name.
fn new_names(
    before: &CompanyEntryName,
    patch: &CompanyEntryNamePatch,
) -> Result<(String, Option<String>), AppError> {
    if patch.name_ar.is_none() && patch.name_en.is_none() {
        return Ok((before.name_ar.clone(), before.name_en.clone()));
    }
    let name_ar = patch.name_ar.as_deref().unwrap_or(&before.name_ar);
    let name_en = patch.name_en.as_deref().or(before.name_en.as_deref());
    let same_ar = same_item_key(name_ar) == same_item_key(&before.name_ar);
    let same_en = name_en.map(clean) == before.name_en;
    let checked_en = name_en.filter(|_| !same_en);
    match item_of(before.kind, None, Some(name_ar), checked_en, same_ar)
        .map_err(AppError::validation)?
    {
        EntryItem::Name { name_ar, name_en } => {
            let kept = before.name_en.clone().filter(|_| same_en);
            Ok((name_ar, kept.or(name_en)))
        }
        EntryItem::Code(_) => Err(conflict(
            "This is the name of a type every company has.",
            "name_ar",
            "LISTED_NAME",
        )),
    }
}

/// The legal basis and its note after the change.
fn new_basis(
    before: &CompanyEntryName,
    patch: &CompanyEntryNamePatch,
) -> Result<(Option<DeductionBasis>, Option<String>), AppError> {
    let basis = patch.legal_basis.unwrap_or(before.legal_basis);
    let sent = patch.legal_basis_note.as_deref().map(str::trim);
    if basis.is_some() && before.kind != EntryKind::Deduction {
        return Err(invalid("legal_basis", "NOT_ALLOWED"));
    }
    if basis.is_none() {
        return match sent {
            Some(note) if !note.is_empty() => Err(invalid("legal_basis", "REQUIRED")),
            _ => Ok((None, None)),
        };
    }
    let note = match sent {
        Some(note) if note.chars().count() > MAX_BASIS_NOTE => {
            return Err(invalid("legal_basis_note", "TOO_LONG"));
        }
        Some(note) => (!note.is_empty()).then(|| note.to_owned()),
        None => before.legal_basis_note.clone(),
    };
    Ok((basis, note))
}

/// What to check for the deductions among `entries`, all of one run; their files must be counted before. What
/// allows a listed type is left to HR: the system does not say it.
pub(crate) async fn legal_warnings(
    tx: &mut TenantTx,
    run_id: Uuid,
    entries: &[RunEntry],
) -> Result<Vec<EntryLegalWarning>, AppError> {
    let deduction = |e: &&RunEntry| e.kind == EntryKind::Deduction && e.name_ar.is_some();
    let codes: BTreeSet<&str> = entries
        .iter()
        .filter(deduction)
        .map(|e| e.code.as_str())
        .collect();
    let codes: Vec<&str> = codes.into_iter().collect();
    // A joined name has the basis of the name it was joined into.
    let rows: Vec<(String, Option<String>)> = sqlx::query_as(
        "SELECT n.code, t.legal_basis FROM payroll_entry_names n \
         JOIN payroll_entry_names t ON t.tenant_id = n.tenant_id AND t.code = COALESCE(n.joined_into, n.code) \
         WHERE n.tenant_id = $1 AND n.code = ANY($2)",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(&codes)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("read legal bases"))?;
    let bases: HashMap<String, Option<DeductionBasis>> = rows
        .into_iter()
        .map(|(code, basis)| (code, basis.as_deref().and_then(DeductionBasis::from_db)))
        .collect();
    let mut warnings: Vec<EntryLegalWarning> = entries
        .iter()
        .filter(deduction)
        .filter_map(|entry| {
            let gap = match bases.get(&entry.code)? {
                None => LegalGap::BasisMissing,
                Some(DeductionBasis::WrittenConsent) if entry.file_count == 0 => {
                    LegalGap::ConsentFileMissing
                }
                Some(_) => return None,
            };
            Some(EntryLegalWarning {
                entry_id: entry.id,
                gap,
                amount: None,
                limit: None,
            })
        })
        .collect();
    let limited: Vec<(&RunEntry, LegalGap)> = entries
        .iter()
        .filter_map(|entry| {
            let basis = bases.get(&entry.code).copied().flatten();
            Some((entry, legal_limits::limit_of(entry, basis)?))
        })
        .collect();
    if !limited.is_empty() {
        let payslips = payslips_of(tx, run_id, None).await?;
        warnings.extend(legal_limits::above(&limited, &payslips));
    }
    Ok(warnings)
}

/// Every open run of the company, row-locked in one order: no entry is added and nothing is calculated
/// until this transaction ends.
pub(crate) async fn lock_open_runs(tx: &mut TenantTx) -> Result<(), AppError> {
    sqlx::query(
        "SELECT id FROM payroll_runs WHERE tenant_id = $1 AND status IN ('DRAFT', 'CALCULATED') \
         ORDER BY id FOR UPDATE",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .execute(&mut **tx)
    .await
    .map_err(query_failed("lock open payroll runs"))?;
    Ok(())
}

/// The names with these codes, row-locked in one order; always after the runs.
pub(crate) async fn lock_names(tx: &mut TenantTx, codes: &[&str]) -> Result<(), AppError> {
    sqlx::query(
        "SELECT id FROM payroll_entry_names WHERE tenant_id = $1 AND code = ANY($2) \
         ORDER BY code FOR UPDATE",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(codes)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("lock entry names"))?;
    Ok(())
}

/// The id of a known name: what its audit rows point to.
pub(crate) async fn id_of(tx: &mut TenantTx, code: &str) -> Result<Uuid, AppError> {
    sqlx::query_scalar("SELECT id FROM payroll_entry_names WHERE tenant_id = $1 AND code = $2")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(code)
        .fetch_one(&mut **tx)
        .await
        .map_err(query_failed("find the id of an entry name"))
}

pub(crate) async fn one(
    tx: &mut TenantTx,
    code: &str,
) -> Result<Option<CompanyEntryName>, AppError> {
    sqlx::query(concat!(names_from!(), " AND n.code = $2 GROUP BY n.id"))
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(code)
        .fetch_optional(&mut **tx)
        .await
        .map_err(query_failed("find company entry name"))?
        .as_ref()
        .map(to_name)
        .transpose()
        .map_err(query_failed("decode company entry name"))
}

fn to_name(row: &sqlx::postgres::PgRow) -> Result<CompanyEntryName, sqlx::Error> {
    let kind: String = row.try_get("kind")?;
    let stopped: Option<DateTime<Utc>> = row.try_get("stopped_at")?;
    let created: DateTime<Utc> = row.try_get("created_at")?;
    let last: Option<NaiveDate> = row.try_get("last_month")?;
    let basis: Option<String> = row.try_get("legal_basis")?;
    Ok(CompanyEntryName {
        code: row.try_get("code")?,
        kind: EntryKind::from_db(&kind)
            .ok_or_else(|| sqlx::Error::Decode("unknown entry kind".into()))?,
        name_ar: row.try_get("name_ar")?,
        name_en: row.try_get("name_en")?,
        stopped_at: stopped.map(Timestamp::from_datetime),
        entry_count: row.try_get("entry_count")?,
        last_month: last.map(|day| day.format("%Y-%m").to_string()),
        created_at: Timestamp::from_datetime(created),
        joined_into: row.try_get("joined_into")?,
        legal_basis: basis
            .map(|basis| {
                DeductionBasis::from_db(&basis)
                    .ok_or_else(|| sqlx::Error::Decode("unknown legal basis".into()))
            })
            .transpose()?,
        legal_basis_note: row.try_get("legal_basis_note")?,
    })
}
