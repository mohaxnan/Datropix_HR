//! The one-off entries of an open run from one Excel file (card T-0170): [`template`] → filled in →
//! [`check`] (writes nothing, says for every row what would happen) → [`save`] → [`refused`] (only the
//! refused rows, with the reason, to correct and send alone).
//!
//! - **The file is not kept.** The same file is sent for the check, for saving and for the refused rows; it
//!   lives in memory for that request only. Of the last one that was saved the run keeps the counts and which rows were
//!   refused and why ([`crate::entry_file_record`]), without amounts, names and notes.
//! - **What is saved is what was shown.** The check gives a fingerprint of the rows that are ready;
//!   [`save`] wants it back and refuses (`check` CHANGED) when the ready rows are no longer the same.
//! - **The same file twice adds nothing.** A row is recognised by what it says: employee, kind, name,
//!   amount or minutes, and note. When the run already holds such an entry the row is ALREADY_SAVED,
//!   also in a file that was sorted again, corrected or written anew. Two rows that say the same inside
//!   one file: the second is refused, since a doubled row cannot be told from a wanted one (another note
//!   makes it a different entry). Checked under the run's row lock when saving, so two clicks at once
//!   save once.
//! - The rules of a row are those of an entry typed by hand ([`crate::runs::entry_problems`]), and it is
//!   stored by the same function. Names and notes never reach a log or an audit row.

mod workbook;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use db::TenantTx;
use kernel::{AppError, FieldError, Money};
use people::insights::EmployeeRef;
use ring::digest;
use serde::Serialize;
use serde_json::json;
use tokio::sync::Semaphore;
use uuid::Uuid;

use crate::entry_names::{
    self, EntryItem, KnownName, Remembered, match_key, same_item_key, spellings,
};
use crate::entry_switches::EntrySwitches;
use crate::entry_ways::{EntryPaymentWay, ItemWays, Ways};
use crate::group_rights::{GroupRight, on_run};
use crate::runs::{self, EntryKind, EntrySource, PayrollRun, RunEntry, RunEntryInput};
use crate::{Payroll, conflict, field_error, invalid, name_join};
use workbook::{Cell, Cells, Column, RowOut, SheetRow};

pub use workbook::{MAX_FILE, MAX_ROWS, too_large};

/// Entries of one file were saved (counts only; every entry has its own audit row as well).
pub const ENTRIES_IMPORTED: Action = Action::new("payroll.entry_file.save");
/// The template, with the codes and names of the run's employees, was downloaded.
pub const TEMPLATE_EXPORTED: Action = Action::new("payroll.entry_file.template");

/// Files unpacked and read at the same time, whatever the number of requests.
static READERS: Semaphore = Semaphore::const_new(2);

/// What is written and offered for a kind, then what is understood as well.
const KINDS: [(EntryKind, &str, &[&str]); 3] = [
    (EntryKind::Addition, "إضافة", &["إضافات", "addition"]),
    (
        EntryKind::Deduction,
        "خصم",
        &["حسم", "استقطاع", "deduction"],
    ),
    (
        EntryKind::Overtime,
        "عمل إضافي",
        &[
            "وقت إضافي",
            "الوقت الإضافي",
            "العمل الإضافي",
            "ساعات إضافية",
            "overtime",
        ],
    ),
];

/// An `.xlsx` file to download.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntryWorkbook {
    pub file_name: String,
    pub bytes: Vec<u8>,
}

/// What happens to a row of the file. READY: it becomes an entry when the file is saved. REFUSED: it is not
/// saved, `problems` says why. ALREADY_SAVED: the run already holds this entry, it is not saved again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EntryRowStatus {
    Ready,
    Refused,
    AlreadySaved,
}

/// One filled row of the file. Rows of the template where nothing was typed are left out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EntryFileRow {
    /// The row number in Excel (the headers are row 1).
    pub row: i64,
    pub status: EntryRowStatus,
    /// As typed in the file.
    pub employee_code: String,
    /// Null: no employee of the run has this number.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub employee_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub employee_name_ar: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub employee_name_en: Option<String>,
    /// Null: the kind was not understood.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub kind: Option<EntryKind>,
    /// The name the entry gets: of a listed type, of a remembered name, or as typed.
    pub name_ar: String,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub name_en: Option<String>,
    /// The company does not know this name yet; saving the file remembers it.
    pub new_name: bool,
    /// Null for overtime and when the cell is not an amount.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub amount: Option<Money>,
    /// From the hours column (`2:30` = 150) or the minutes column, whichever is filled.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub overtime_minutes: Option<i32>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub note: Option<String>,
    /// The way the entry takes: the default of the addition in the run's pay group (T-0280); the file has no column for it.
    /// ALREADY_SAVED: the way of the entry the run holds. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub payment_way: EntryPaymentWay,
    /// The run already holds an entry of this employee with this name, with another amount or note: show
    /// it as a warning. The row is saved as one more entry; nothing is replaced.
    pub same_name_in_run: bool,
    /// A deduction that the system may also take by itself: the code of that line, as in EntryName (T-0280). A warning. Not sent
    /// for any other row.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub also_taken_by_system: Option<String>,
    /// Empty unless REFUSED. `field`: employee_code, kind, name, amount,
    /// overtime_hours, overtime_minutes, note or row.
    pub problems: Vec<FieldError>,
}

/// What saving this file would do now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EntryFileCheck {
    /// In the order of the file.
    pub rows: Vec<EntryFileRow>,
    pub ready: i64,
    pub refused: i64,
    pub already_saved: i64,
    /// Sum of the READY additions.
    pub ready_additions: Money,
    /// Of `ready_additions`, what is paid by hand outside the run (T-0280). Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub ready_outside_run: Money,
    /// Sum of the READY deductions.
    pub ready_deductions: Money,
    /// Sum of the minutes of the READY overtime rows. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub ready_overtime_minutes: i64,
    /// Send it back as `check` to save exactly the READY rows. Null when there is none.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub check: Option<String>,
}

/// What was saved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EntryFileSaved {
    /// Entries added now; 0 when the same file had been saved before.
    pub saved: i64,
    pub already_saved: i64,
    pub refused: i64,
}

/// Needs `payroll.run.edit_amounts`; 404 unknown run; 409 RUN_NOT_OPEN. The API asks it before it receives the
/// file, so the file of someone who may not send one is not read.
pub async fn begin(module: &Payroll, caller: &Caller<'_>, run_id: Uuid) -> Result<(), AppError> {
    let (tx, _) = open_run(module, caller, run_id, false).await?;
    tx.commit().await?;
    Ok(())
}

/// Needs `payroll.run.edit_amounts`; 404 unknown run; 409 RUN_NOT_OPEN. One row per employee of the run and
/// the names in use. Audited (the number of employees).
pub async fn template(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    run_id: Uuid,
) -> Result<EntryWorkbook, AppError> {
    let (mut tx, run) = open_run(module, caller, run_id, false).await?;
    let staff = Staff::of(&mut tx, &run).await?;
    let names = Names::load(&mut tx, Some(run.pay_group_id)).await?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: TEMPLATE_EXPORTED,
            entity_type: "payroll_run",
            entity_id: Some(run_id),
            before: None,
            after: Some(json!({ "employee_count": staff.people.len() })),
        },
    )
    .await?;
    tx.commit().await?;
    let rows = staff
        .people
        .iter()
        .map(|person| {
            let mut cells = Cells::default();
            cells[Column::Code as usize] = Cell::text(&person.employee_code);
            cells[Column::Employee as usize] = Cell::text(&person.full_name_ar);
            RowOut {
                cells,
                reason: None,
            }
        })
        .collect();
    render(&run, rows, names, "template").await
}

/// Needs `payroll.run.edit_amounts`; 404 unknown run; 409 RUN_NOT_OPEN. Writes nothing.
pub async fn check(
    module: &Payroll,
    caller: &Caller<'_>,
    run_id: Uuid,
    file: Vec<u8>,
) -> Result<EntryFileCheck, AppError> {
    let rows = read(file).await?;
    let (mut tx, run) = open_run(module, caller, run_id, false).await?;
    let judged = judge(&mut tx, &run, rows).await?;
    tx.commit().await?;
    let sum = |wanted: &dyn Fn(&ReadyEntry) -> bool| {
        judged
            .iter()
            .filter_map(|row| row.ready.as_ref())
            .filter(|ready| wanted(ready))
            .filter_map(|ready| ready.input.amount)
            .map(Money::halalas)
            .sum::<i64>()
    };
    Ok(EntryFileCheck {
        ready: count(&judged, EntryRowStatus::Ready),
        refused: count(&judged, EntryRowStatus::Refused),
        already_saved: count(&judged, EntryRowStatus::AlreadySaved),
        ready_additions: Money::from_halalas(sum(&|one| one.input.kind == EntryKind::Addition)),
        ready_outside_run: Money::from_halalas(sum(&|one| one.way == EntryPaymentWay::OutsideRun)),
        ready_deductions: Money::from_halalas(sum(&|one| one.input.kind == EntryKind::Deduction)),
        ready_overtime_minutes: judged
            .iter()
            .filter_map(|row| row.ready.as_ref()?.input.overtime_minutes)
            .map(i64::from)
            .sum(),
        check: fingerprint(run_id, &judged)?,
        rows: judged.into_iter().map(|row| row.shown).collect(),
    })
}

/// Needs `payroll.run.edit_amounts`; 404 unknown run; 409 RUN_NOT_OPEN, and `check` CHANGED when the READY rows
/// are not those the check showed. All READY rows or none; a repeat saves nothing and answers 0.
pub async fn save(
    module: &Payroll,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    run_id: Uuid,
    file: Vec<u8>,
    shown: &str,
) -> Result<EntryFileSaved, AppError> {
    let rows = read(file).await?;
    let (mut tx, run) = open_run(module, caller, run_id, true).await?;
    let judged = judge(&mut tx, &run, rows).await?;
    let result = EntryFileSaved {
        saved: count(&judged, EntryRowStatus::Ready),
        already_saved: count(&judged, EntryRowStatus::AlreadySaved),
        refused: count(&judged, EntryRowStatus::Refused),
    };
    match fingerprint(run_id, &judged)? {
        None if result.already_saved > 0 => return Ok(result),
        None => return Err(invalid("file", "NOTHING_TO_SAVE")),
        Some(now) if now != shown => {
            return Err(conflict(
                "The rows to save are no longer those that were shown; check the file again.",
                "check",
                "CHANGED",
            ));
        }
        Some(_) => {}
    }
    let refused = judged
        .iter()
        .map(|row| &row.shown)
        .filter(|row| row.status == EntryRowStatus::Refused);
    crate::entry_file_record::keep(&mut tx, caller, run_id, &result, refused).await?;
    let switches = EntrySwitches::read(&mut tx, Some(run.pay_group_id)).await?;
    for ready in judged.into_iter().filter_map(|row| row.ready) {
        let item =
            runs::stored_item(&mut tx, caller, ready.input.kind, ready.item, &switches).await?;
        runs::insert_entry(
            &mut tx,
            caller,
            meta,
            run_id,
            &ready.input,
            (&item, ready.way),
            EntrySource::Excel,
        )
        .await?;
    }
    runs::mark_stale(&mut tx, &run).await?;
    audit::record(
        &mut tx,
        &Actor::from_principal(&caller.principal),
        meta,
        AuditEvent {
            action: ENTRIES_IMPORTED,
            entity_type: "payroll_run",
            entity_id: Some(run_id),
            before: None,
            after: Some(json!({
                "saved": result.saved, "already_saved": result.already_saved, "refused": result.refused,
            })),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(result)
}

/// Needs `payroll.run.edit_amounts`; 404 unknown run; 409 RUN_NOT_OPEN. The refused rows as they were typed,
/// each with its reason in Arabic; the corrected file is sent like any other. Writes nothing.
pub async fn refused(
    module: &Payroll,
    caller: &Caller<'_>,
    run_id: Uuid,
    file: Vec<u8>,
) -> Result<EntryWorkbook, AppError> {
    let rows = read(file).await?;
    let (mut tx, run) = open_run(module, caller, run_id, false).await?;
    let judged = judge(&mut tx, &run, rows).await?;
    let names = Names::load(&mut tx, Some(run.pay_group_id)).await?;
    tx.commit().await?;
    let rows: Vec<RowOut> = judged
        .into_iter()
        .filter(|row| row.shown.status == EntryRowStatus::Refused)
        .map(|row| RowOut {
            reason: Some(workbook::reason(&row.shown.problems)),
            cells: row.typed,
        })
        .collect();
    if rows.is_empty() {
        return Err(invalid("file", "NOTHING_REFUSED"));
    }
    render(&run, rows, names, "refused").await
}

/// The caller's right, the run, and that it is open; with `lock` its row stays locked.
async fn open_run(
    module: &Payroll,
    caller: &Caller<'_>,
    run_id: Uuid,
    lock: bool,
) -> Result<(TenantTx, PayrollRun), AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    on_run(&mut tx, caller, GroupRight::EditAmounts, run_id).await?;
    let run = if lock {
        runs::lock_status(&mut tx, run_id).await?
    } else {
        runs::load(&mut tx, run_id)
            .await?
            .ok_or_else(AppError::not_found)?
    };
    if !run.status.is_open() {
        return Err(runs::not_open());
    }
    Ok((tx, run))
}

/// Reads the file on a blocking thread, without a database connection in hand. A panic of the reading
/// library over a malformed file is a refused file, not a failed server.
async fn read(file: Vec<u8>) -> Result<Vec<SheetRow>, AppError> {
    let _place = READERS.acquire().await.map_err(|_| AppError::internal())?;
    let rows = tokio::task::spawn_blocking(move || workbook::read(&file))
        .await
        .unwrap_or(Err(workbook::Unfit::NotXlsx))?;
    Ok(rows)
}

async fn render(
    run: &PayrollRun,
    rows: Vec<RowOut>,
    names: Names,
    what: &str,
) -> Result<EntryWorkbook, AppError> {
    let with_reasons = rows.iter().any(|row| row.reason.is_some());
    let bytes = tokio::task::spawn_blocking(move || {
        let kinds = KINDS.map(|(_, word, _)| word);
        workbook::write(&rows, &kinds, &names.offered, with_reasons)
    })
    .await
    .map_err(|_| AppError::internal())??;
    Ok(EntryWorkbook {
        file_name: format!("payroll-entries-{}-{what}.xlsx", run.month),
        bytes,
    })
}

/// The employees the run pays, found by the number typed in the file.
struct Staff {
    people: Vec<EmployeeRef>,
    /// Number → index in `people`.
    exact: HashMap<String, usize>,
    /// The same without letter case and digit script; `None` when two employees share it.
    folded: HashMap<String, Option<usize>>,
}

impl Staff {
    async fn of(tx: &mut TenantTx, run: &PayrollRun) -> Result<Staff, AppError> {
        let ids: Vec<Uuid> = crate::pay_groups::crew(tx, run, None)
            .await?
            .into_iter()
            .map(|employee| employee.id)
            .collect();
        Ok(Staff::new(people::insights::employee_refs(tx, &ids).await?))
    }

    fn new(people: Vec<EmployeeRef>) -> Staff {
        let mut exact = HashMap::new();
        let mut folded = HashMap::new();
        for (index, person) in people.iter().enumerate() {
            exact.insert(person.employee_code.trim().to_owned(), index);
            folded
                .entry(match_key(&person.employee_code))
                .and_modify(|found| *found = None)
                .or_insert(Some(index));
        }
        Staff {
            people,
            exact,
            folded,
        }
    }

    fn find(&self, code: &str) -> Option<&EmployeeRef> {
        self.exact
            .get(code)
            .copied()
            .or_else(|| self.folded.get(&match_key(code)).copied().flatten())
            .and_then(|index| self.people.get(index))
    }
}

/// The names an entry can have: the listed types and what the company remembers.
struct Names {
    /// (kind, key of the Arabic or English name) → the name, and whether the company stopped using it.
    remembered: HashMap<(&'static str, String), (Remembered, bool)>,
    /// (kind, key) of every Arabic name of the company, and of an English one that is also the name of a ready type of S3f or S3l: it
    /// comes before a listed type, as for a name typed by hand.
    own: HashSet<(&'static str, String)>,
    /// The ready types the company switched off (T-0280 S2): (kind, code).
    stopped_types: HashSet<(String, String)>,
    /// What the run's pay group states over that, and over the company's own names (s3a-5).
    switches: EntrySwitches,
    /// How each addition is paid in the run's pay group (T-0280).
    ways: Ways,
    /// For the list in the file.
    offered: BTreeSet<String>,
}

impl Names {
    async fn load(tx: &mut TenantTx, pay_group_id: Option<Uuid>) -> Result<Names, AppError> {
        let all = entry_names::all_remembered(tx).await?;
        let stopped_types = entry_names::stopped_types(tx).await?;
        let switches = EntrySwitches::read(tx, pay_group_id).await?;
        let own_instead = entry_names::own_instead(tx).await?;
        let mut offered: BTreeSet<String> = [EntryKind::Addition, EntryKind::Deduction]
            .into_iter()
            .flat_map(|kind| {
                entry_names::listed(kind)
                    .iter()
                    .map(move |code| (kind, *code))
            })
            .filter(|(kind, code)| {
                let of_company =
                    stopped_types.contains(&(kind.db_value().to_owned(), (*code).to_owned()));
                !switches.is_off(*kind, code, of_company) && !own_instead.contains(code)
            })
            .filter_map(|(_, code)| entry_names::label(code))
            .map(|(name_ar, _)| name_ar.to_owned())
            .collect();
        offered.extend(
            all.iter()
                .filter(|known| {
                    known.joined_into.is_none()
                        && !switches.is_off(known.kind, &known.name.0, known.stopped)
                })
                .map(|known| known.name.1.clone()),
        );
        Ok(Names {
            remembered: by_typed_name(&all),
            own: all
                .iter()
                .flat_map(|known| {
                    let kind = known.kind;
                    let english = known.name.2.as_deref();
                    let english =
                        english.filter(|name| entry_names::ready_named(kind, name).is_some());
                    [Some(known.name.1.as_str()), english]
                        .into_iter()
                        .flatten()
                        .flat_map(move |name| entry_names::own_keys(kind, name))
                        .map(move |key| (kind.db_value(), key))
                })
                .collect(),
            stopped_types,
            switches,
            ways: Ways::read(tx, pay_group_id).await?,
            offered,
        })
    }
}

/// What a typed name is, by kind and key: the remembered name, or the one it was joined into, and whether the
/// company stopped using that.
fn by_typed_name(all: &[KnownName]) -> HashMap<(&'static str, String), (Remembered, bool)> {
    let of_code: HashMap<&str, &KnownName> = all
        .iter()
        .map(|known| (known.name.0.as_str(), known))
        .collect();
    let found = |known: &KnownName| {
        let lives_on = known
            .joined_into
            .as_deref()
            .and_then(|code| of_code.get(code).copied())
            .unwrap_or(known);
        (lives_on.name.clone(), lives_on.stopped)
    };
    let mut names = HashMap::new();
    // Later ones win: the English name of a living name over that of a joined one, then every Arabic name, as
    // for a name typed by hand.
    for joined in [true, false] {
        for known in all.iter().filter(|k| k.joined_into.is_some() == joined) {
            if let Some(name_en) = &known.name.2 {
                names.insert((known.kind.db_value(), match_key(name_en)), found(known));
            }
        }
    }
    for known in all {
        names.insert(
            (known.kind.db_value(), match_key(&known.name.1)),
            found(known),
        );
    }
    names
}

/// What an entry says: employee, kind, name or code, amount or minutes, note. Two entries that say the
/// same are the same entry.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
struct Meaning {
    employee_id: Uuid,
    kind: &'static str,
    item: String,
    value: i64,
    note: String,
}

impl Meaning {
    fn new(
        employee_id: Uuid,
        kind: EntryKind,
        item: String,
        value: i64,
        note: Option<&str>,
    ) -> Meaning {
        Meaning {
            employee_id,
            kind: kind.db_value(),
            item,
            value,
            // Excel and a web form end lines differently.
            note: note
                .unwrap_or_default()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" "),
        }
    }
}

fn typed_item(name_ar: &str) -> String {
    format!("name:{}", same_item_key(name_ar))
}

/// The entries the run holds, by code and by the name saved with them.
struct Stored {
    /// With the way of the first entry that says so.
    meanings: HashMap<Meaning, EntryPaymentWay>,
    named: HashSet<(Uuid, &'static str, String)>,
}

impl Stored {
    fn new(entries: &[RunEntry]) -> Stored {
        let mut stored = Stored {
            meanings: HashMap::new(),
            named: HashSet::new(),
        };
        for entry in entries {
            let value = entry
                .amount
                .map(Money::halalas)
                .or(entry.overtime_minutes.map(i64::from))
                .unwrap_or_default();
            for item in [
                Some(entry.code.clone()),
                entry.name_ar.as_deref().map(typed_item),
            ]
            .into_iter()
            .flatten()
            {
                stored
                    .named
                    .insert((entry.employee_id, entry.kind.db_value(), item.clone()));
                let meaning = Meaning::new(
                    entry.employee_id,
                    entry.kind,
                    item,
                    value,
                    entry.note.as_deref(),
                );
                stored.meanings.entry(meaning).or_insert(entry.payment_way);
            }
        }
        stored
    }
}

struct ReadyEntry {
    input: RunEntryInput,
    item: EntryItem,
    way: EntryPaymentWay,
    meaning: Meaning,
    /// The company stopped using the name: refused, unless the run holds the entry already.
    stopped: bool,
}

struct Judged {
    shown: EntryFileRow,
    typed: Cells,
    ready: Option<ReadyEntry>,
}

fn count(judged: &[Judged], status: EntryRowStatus) -> i64 {
    judged
        .iter()
        .filter(|row| row.shown.status == status)
        .count() as i64
}

/// SHA-256 over the rows that are ready, for this run; `None` when there is none.
fn fingerprint(run_id: Uuid, judged: &[Judged]) -> Result<Option<String>, AppError> {
    let ready: Vec<(&Meaning, EntryPaymentWay)> = judged
        .iter()
        .filter_map(|row| row.ready.as_ref())
        .map(|ready| (&ready.meaning, ready.way))
        .collect();
    if ready.is_empty() {
        return Ok(None);
    }
    let text = serde_json::to_vec(&(run_id, ready)).map_err(|_| AppError::internal())?;
    Ok(Some(
        digest::digest(&digest::SHA256, &text)
            .as_ref()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect(),
    ))
}

async fn judge(
    tx: &mut TenantTx,
    run: &PayrollRun,
    rows: Vec<SheetRow>,
) -> Result<Vec<Judged>, AppError> {
    let staff = Staff::of(tx, run).await?;
    let names = Names::load(tx, Some(run.pay_group_id)).await?;
    let mut entries = runs::entries_of(tx, run.id).await?;
    // An entry that still carries a joined name is the same entry as a row with the name that stayed.
    let joined = name_join::joined_codes(tx).await?;
    for entry in &mut entries {
        if let Some(code) = joined.get(&entry.code) {
            entry.code.clone_from(code);
        }
    }
    let stored = Stored::new(&entries);
    Ok(judge_rows(&staff, &names, &stored, rows))
}

fn judge_rows(staff: &Staff, names: &Names, stored: &Stored, rows: Vec<SheetRow>) -> Vec<Judged> {
    let mut in_file: HashSet<Meaning> = HashSet::new();
    rows.into_iter()
        .map(|row| {
            let (mut shown, ready) = judge_row(staff, names, &row);
            let mut ready = ready;
            if let Some(entry) = &ready {
                shown.same_name_in_run = stored.named.contains(&(
                    entry.input.employee_id,
                    entry.input.kind.db_value(),
                    entry.meaning.item.clone(),
                ));
                if !in_file.insert(entry.meaning.clone()) {
                    shown.status = EntryRowStatus::Refused;
                    shown.problems = vec![field_error("row", "REPEATED_IN_FILE")];
                    ready = None;
                } else if let Some(way) = stored.meanings.get(&entry.meaning) {
                    shown.payment_way = *way;
                    shown.status = EntryRowStatus::AlreadySaved;
                    shown.same_name_in_run = false;
                    ready = None;
                } else if entry.stopped {
                    shown.status = EntryRowStatus::Refused;
                    shown.problems = vec![field_error("name", "NAME_STOPPED")];
                    ready = None;
                }
            }
            Judged {
                shown,
                typed: row.cells,
                ready,
            }
        })
        .collect()
}

fn kind_named(text: &str) -> Option<EntryKind> {
    let key = match_key(text);
    KINDS
        .iter()
        .find(|(_, word, others)| {
            match_key(word) == key || others.iter().any(|other| match_key(other) == key)
        })
        .map(|(kind, _, _)| *kind)
}

/// Judges one row by itself: every problem at once, or the entry it makes.
fn judge_row(staff: &Staff, names: &Names, row: &SheetRow) -> (EntryFileRow, Option<ReadyEntry>) {
    // One reason per field: the first one found.
    let mut problems: BTreeMap<String, String> = BTreeMap::new();
    let mut refuse = |field: &str, code: &str| {
        problems
            .entry(field.to_owned())
            .or_insert_with(|| code.to_owned());
    };
    let mut text = |column: Column, field: &str| -> String {
        row.cell(column).as_text().unwrap_or_else(|code| {
            refuse(field, code);
            String::new()
        })
    };
    let employee_code = text(Column::Code, "employee_code");
    let kind_word = text(Column::Kind, "kind");
    let name = text(Column::Name, "name");
    let note = text(Column::Note, "note");

    let employee = staff.find(&employee_code);
    if employee_code.is_empty() {
        refuse("employee_code", "REQUIRED");
    } else if employee.is_none() {
        refuse("employee_code", "NOT_IN_RUN");
    }
    let kind = kind_named(&kind_word);
    if kind_word.is_empty() {
        refuse("kind", "REQUIRED");
    } else if kind.is_none() {
        refuse("kind", "INVALID_VALUE");
    }

    let (amount_cell, hours_cell, minutes_cell) = (
        row.cell(Column::Amount),
        row.cell(Column::Hours),
        row.cell(Column::Minutes),
    );
    // Both columns filled is refused below, so neither of them is shown as the time.
    let both = !hours_cell.is_empty() && !minutes_cell.is_empty();
    let (time, time_field) = if hours_cell.is_empty() {
        (minutes_cell.whole(), "overtime_minutes")
    } else {
        (hours_cell.hours(), "overtime_hours")
    };
    let mut shown = EntryFileRow {
        row: i64::from(row.line),
        status: EntryRowStatus::Ready,
        employee_code,
        employee_id: employee.map(|e| e.id),
        employee_name_ar: employee.map(|e| e.full_name_ar.clone()),
        employee_name_en: employee.map(|e| e.full_name_en.clone()),
        kind,
        name_ar: name.clone(),
        name_en: None,
        new_name: false,
        amount: amount_cell.halalas().ok().map(Money::from_halalas),
        overtime_minutes: time
            .ok()
            .filter(|_| !both)
            .and_then(|minutes| i32::try_from(minutes).ok()),
        note: (!note.is_empty()).then(|| note.clone()),
        payment_way: EntryPaymentWay::InRun,
        same_name_in_run: false,
        also_taken_by_system: None,
        problems: Vec::new(),
    };

    let mut entry = None;
    if let Some(kind) = kind {
        let overtime = kind == EntryKind::Overtime;
        let (value, value_field) = if overtime {
            if !amount_cell.is_empty() {
                refuse("amount", "NOT_ALLOWED");
            }
            if both {
                refuse("overtime_hours", "BOTH_FILLED");
            }
            (time, time_field)
        } else {
            for (cell, field) in [
                (hours_cell, "overtime_hours"),
                (minutes_cell, "overtime_minutes"),
            ] {
                if !cell.is_empty() {
                    refuse(field, "NOT_ALLOWED");
                }
            }
            (amount_cell.halalas(), "amount")
        };
        // A value that cannot be read is reported here; 1 stands in so that the rest is checked too.
        let value = value.unwrap_or_else(|code| {
            refuse(value_field, code);
            1
        });
        // Overtime has no name of its own; the word itself in the name column says the same.
        let no_name = overtime && (name.is_empty() || kind_named(&name) == Some(kind));
        let input = RunEntryInput {
            employee_id: employee.map_or(Uuid::nil(), |e| e.id),
            kind,
            code: None,
            name_ar: (!no_name).then(|| name.clone()),
            name_en: None,
            amount: (!overtime).then(|| Money::from_halalas(value)),
            overtime_minutes: overtime.then(|| i32::try_from(value).unwrap_or(i32::MAX)),
            days: None,
            note: Some(note),
            idempotency_key: None,
            consent_on: None,
            payment_way: None,
            reason: None,
        };
        let own = names.own.contains(&(kind.db_value(), match_key(&name)));
        match runs::entry_problems(&input, own) {
            Err(found) => {
                for problem in found {
                    let field = match problem.field.as_str() {
                        "name_ar" | "name_en" | "code" => "name",
                        "overtime_minutes" => value_field,
                        field => field,
                    };
                    refuse(field, &problem.code);
                }
            }
            Ok(item) => {
                let known = match &item {
                    EntryItem::Name { name_ar, .. } => spellings(name_ar)
                        .into_iter()
                        .find_map(|key| names.remembered.get(&(kind.db_value(), key))),
                    EntryItem::Code(_) => None,
                };
                let stopped = match (&item, known) {
                    (EntryItem::Code(code), _) => {
                        let of_company = names
                            .stopped_types
                            .contains(&(kind.db_value().to_owned(), code.clone()));
                        names.switches.is_off(kind, code, of_company)
                    }
                    (EntryItem::Name { .. }, Some((name, of_company))) => {
                        names.switches.is_off(kind, &name.0, *of_company)
                    }
                    (EntryItem::Name { .. }, None) => false,
                };
                let known = known.map(|(name, _)| name);
                let item = known.map_or(item, |name| EntryItem::Code(name.0.clone()));
                let item_text = match &item {
                    EntryItem::Code(code) => {
                        let label = entry_names::label(code)
                            .map(|(ar, en)| (ar.to_owned(), Some(en.to_owned())))
                            .or_else(|| known.map(|name| (name.1.clone(), name.2.clone())));
                        if let Some((name_ar, name_en)) = label {
                            shown.name_ar = name_ar;
                            shown.name_en = name_en;
                        }
                        code.clone()
                    }
                    EntryItem::Name { name_ar, .. } => {
                        shown.name_ar.clone_from(name_ar);
                        shown.new_name = true;
                        typed_item(name_ar)
                    }
                };
                let code = match &item {
                    EntryItem::Code(code) => code,
                    EntryItem::Name { .. } => "",
                };
                shown.also_taken_by_system = entry_names::taken_by_system(
                    kind,
                    code,
                    Some(&shown.name_ar),
                    shown.name_en.as_deref(),
                );
                // A name the company does not know yet has no setting either.
                let way = match &item {
                    EntryItem::Code(code) => names.ways.of(kind, code),
                    EntryItem::Name { .. } => ItemWays::BUILT_IN,
                }
                .default;
                shown.payment_way = way;
                entry = Some(ReadyEntry {
                    way,
                    meaning: Meaning::new(
                        input.employee_id,
                        kind,
                        item_text,
                        value,
                        input.note.as_deref(),
                    ),
                    item,
                    input,
                    stopped,
                });
            }
        }
    }
    if !problems.is_empty() {
        entry = None;
        shown.status = EntryRowStatus::Refused;
        shown.new_name = false;
        shown.problems = problems
            .iter()
            .map(|(field, code)| field_error(field.as_str(), code))
            .collect();
    }
    (shown, entry)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn staff() -> Staff {
        Staff::new(
            ["1001", "1002", "ab7", "AB7"]
                .into_iter()
                .enumerate()
                .map(|(index, code)| EmployeeRef {
                    id: Uuid::from_u128(index as u128 + 1),
                    employee_code: code.to_owned(),
                    full_name_ar: "موظف".to_owned(),
                    full_name_en: "Employee".to_owned(),
                })
                .collect(),
        )
    }

    fn names() -> Names {
        let known = |code: &str, name_ar: &str, name_en: Option<&str>, stopped: bool| {
            let name = (
                code.to_owned(),
                name_ar.to_owned(),
                name_en.map(str::to_owned),
            );
            (name, stopped)
        };
        let till = known("NAME_A", "عجز الصندوق", Some("Till shortage"), false);
        Names {
            own: HashSet::new(),
            stopped_types: HashSet::new(),
            switches: EntrySwitches::default(),
            ways: Ways::default(),
            remembered: HashMap::from([
                (("DEDUCTION", match_key("عجز الصندوق")), till.clone()),
                (("DEDUCTION", match_key("Till shortage")), till),
                (
                    ("DEDUCTION", match_key("اسم قديم")),
                    known("NAME_B", "اسم قديم", None, true),
                ),
            ]),
            offered: BTreeSet::new(),
        }
    }

    /// code, kind, name, amount, minutes, note
    fn row(line: u32, [code, kind, name, amount, minutes, note]: [&str; 6]) -> SheetRow {
        SheetRow {
            line,
            // Here the time is typed in the hours column when it holds a ':' or a '.'.
            cells: if minutes.contains([':', '.']) {
                [code, "", kind, name, amount, minutes, "", note].map(Cell::text)
            } else {
                [code, "", kind, name, amount, "", minutes, note].map(Cell::text)
            },
        }
    }

    fn judged(rows: &[[&str; 6]]) -> Vec<Judged> {
        let rows = rows
            .iter()
            .zip(2..)
            .map(|(r, line)| row(line, *r))
            .collect();
        judge_rows(&staff(), &names(), &Stored::new(&[]), rows)
    }

    fn problems(row: &Judged) -> String {
        row.shown
            .problems
            .iter()
            .map(|p| format!("{}:{}", p.field, p.code))
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    fn every_problem_of_a_row_is_named() {
        for (cells, expected) in [
            (["9", "حسم", "x", "5", "", ""], "employee_code:NOT_IN_RUN"),
            (["", "حسم", "x", "5", "", ""], "employee_code:REQUIRED"),
            // Two employees differ only by the letter case.
            (["Ab7", "حسم", "x", "5", "", ""], "employee_code:NOT_IN_RUN"),
            (["1001", "", "x", "5", "", ""], "kind:REQUIRED"),
            (["1001", "راتب", "x", "5", "", ""], "kind:INVALID_VALUE"),
            (
                ["1001", "حسم", "", "", "", ""],
                "amount:REQUIRED name:REQUIRED",
            ),
            (["1001", "حسم", "x", "0", "", ""], "amount:OUT_OF_RANGE"),
            (["1001", "حسم", "x", "-5", "", ""], "amount:OUT_OF_RANGE"),
            (
                ["1001", "حسم", "x", "1.234", "", ""],
                "amount:TOO_MANY_DECIMALS",
            ),
            (
                ["1001", "حسم", "التأخير", "5", "", ""],
                "name:RESERVED_NAME",
            ),
            (["1001", "حسم", "حسم آخر", "5", "", ""], "note:REQUIRED"),
            (
                ["1001", "حسم", "اسم قديم", "5", "", ""],
                "name:NAME_STOPPED",
            ),
            (
                ["1001", "حسم", "x", "5", "30", ""],
                "overtime_minutes:NOT_ALLOWED",
            ),
            (
                ["1001", "وقت إضافي", "", "5", "", ""],
                "amount:NOT_ALLOWED overtime_minutes:REQUIRED",
            ),
            (
                ["1001", "وقت إضافي", "مكافأة", "", "30", ""],
                "name:NOT_ALLOWED",
            ),
            (
                ["1001", "وقت إضافي", "", "", "20001", ""],
                "overtime_minutes:OUT_OF_RANGE",
            ),
            (
                ["1001", "وقت إضافي", "", "", "ساعة", ""],
                "overtime_minutes:INVALID_VALUE",
            ),
            (
                ["1001", "عمل إضافي", "", "", "2.5", ""],
                "overtime_hours:DECIMAL_HOURS",
            ),
            (
                ["1001", "عمل إضافي", "", "", "2:75", ""],
                "overtime_hours:INVALID_VALUE",
            ),
            (
                ["1001", "عمل إضافي", "", "", "0:00", ""],
                "overtime_hours:OUT_OF_RANGE",
            ),
            (
                ["1001", "عمل إضافي", "", "", "333:21", ""],
                "overtime_hours:OUT_OF_RANGE",
            ),
            (
                ["1001", "حسم", "x", "5", "2:30", ""],
                "overtime_hours:NOT_ALLOWED",
            ),
        ] {
            let rows = judged(&[cells]);
            assert_eq!(problems(&rows[0]), expected, "{cells:?}");
            assert_eq!(rows[0].shown.status, EntryRowStatus::Refused);
            assert!(rows[0].ready.is_none());
            assert_ne!(
                workbook::reason(&rows[0].shown.problems),
                "الصف غير صالح",
                "{cells:?}"
            );
        }
    }

    #[test]
    fn names_are_found_in_both_languages_and_new_ones_are_marked() {
        let rows = judged(&[
            ["1001", "حسم", "عَجز  الصندوق", "5", "", ""],
            ["1002", "خصم", "TILL shortage", "5", "", ""],
            ["ab7", "deduction", "مخالفه مروريه", "5", "", ""],
            ["١٠٠١", "حسم", "كسر جهاز", "5", "", " سطر\r\nثان "],
            ["1001", "وقت إضافي", "Overtime", "", "90", ""],
        ]);
        let shown: Vec<(&str, bool)> = rows
            .iter()
            .map(|row| {
                assert_eq!(problems(row), "");
                (row.shown.name_ar.as_str(), row.shown.new_name)
            })
            .collect();
        assert_eq!(
            shown[..4],
            [
                ("عجز الصندوق", false),
                ("عجز الصندوق", false),
                ("مخالفة مرورية", false),
                ("كسر جهاز", true),
            ]
        );
        assert!(!shown[4].1);
        assert_eq!(rows[3].shown.employee_id, Some(Uuid::from_u128(1)));
        assert_eq!(
            rows[4]
                .ready
                .as_ref()
                .map(|r| (r.input.amount, r.input.overtime_minutes)),
            Some((None, Some(90)))
        );
    }

    /// T-0226: 2:30 and 150 are the same entry; both columns in one row are refused.
    #[test]
    fn overtime_is_typed_in_hours_or_in_minutes() {
        let rows = judged(&[
            ["1001", "عمل إضافي", "", "", "2:30", ""],
            ["1002", "وقت إضافي", "", "", "150", ""],
            ["1001", "عمل إضافي", "", "", "150", ""],
        ]);
        for row in &rows[..2] {
            assert_eq!(problems(row), "");
            assert_eq!(row.shown.overtime_minutes, Some(150));
        }
        assert_eq!(problems(&rows[2]), "row:REPEATED_IN_FILE");
        let both = SheetRow {
            line: 2,
            cells: ["1001", "", "عمل إضافي", "", "", "2:30", "150", ""].map(Cell::text),
        };
        let rows = judge_rows(&staff(), &names(), &Stored::new(&[]), vec![both]);
        assert_eq!(problems(&rows[0]), "overtime_hours:BOTH_FILLED");
        assert_eq!(rows[0].shown.overtime_minutes, None);
    }

    #[test]
    fn a_row_is_recognised_by_what_it_says() {
        let first = judged(&[
            ["1001", "حسم", "كسر جهاز", "5", "", "أ"],
            ["1001", "حسم", "كسر  جهاز", "5.00", "", " أ "],
            ["1001", "حسم", "كسر جهاز", "5", "", "ب"],
            ["1001", "حسم", "كسر جهاز", "6", "", "أ"],
            ["1002", "حسم", "كسر جهاز", "5", "", "أ"],
            ["1001", "إضافة", "كسر جهاز", "5", "", "أ"],
        ]);
        let statuses: Vec<EntryRowStatus> = first.iter().map(|row| row.shown.status).collect();
        assert_eq!(
            statuses,
            [
                EntryRowStatus::Ready,
                EntryRowStatus::Refused,
                EntryRowStatus::Ready,
                EntryRowStatus::Ready,
                EntryRowStatus::Ready,
                EntryRowStatus::Ready,
            ]
        );
        assert_eq!(problems(&first[1]), "row:REPEATED_IN_FILE");
    }

    #[test]
    fn the_fingerprint_follows_the_ready_rows_only() {
        let run = Uuid::from_u128(7);
        let of = |rows: &[[&str; 6]]| fingerprint(run, &judged(rows)).unwrap();
        let good = ["1001", "حسم", "كسر جهاز", "5", "", ""];
        let bad = ["9", "حسم", "كسر جهاز", "5", "", ""];
        let one = of(&[good]).unwrap();
        assert_eq!(one.len(), 64);
        assert_eq!(of(&[bad, good]), Some(one.clone()));
        assert_eq!(of(&[bad]), None);
        assert_ne!(
            of(&[["1001", "حسم", "كسر جهاز", "5.01", "", ""]]),
            Some(one.clone())
        );
        assert_ne!(
            fingerprint(Uuid::from_u128(8), &judged(&[good])).unwrap(),
            Some(one)
        );
    }
}
