//! T-0170: the entries of an open run from one Excel file, against a real PostgreSQL: template → check →
//! save → refused rows → corrected file; the same file twice, at once and after a change; the closed run,
//! other rights and another company. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::Cursor;
use std::sync::Arc;

use access::testing::{member_with_role, tenant_with_roles};
use access::{Caller, DefaultRole, Principal, Registry, RoleAccess};
use audit::RequestMeta;
use calamine::{Data, Reader, Xlsx};
use chrono::{TimeZone, Utc};
use db::testing::TestDb;
use kernel::{AppError, ErrorCode, FakeClock, Money, TenantContext};
use payroll::Payroll;
use payroll::entry_import::{
    self, EntryFileCheck, EntryFileSaved, EntryRowStatus,
    EntryRowStatus::{AlreadySaved, Ready, Refused},
    EntryWorkbook,
};
use payroll::runs::{EntryKind, PayrollRunInput, RunEntry, RunEntryInput, RunStatus};
use rust_xlsxwriter::Workbook;
use secrets::{Keyring, LocalKek};
use uuid::Uuid;

/// T-0244 S5: `payroll::runs::create`, also behind an earlier month that is still open (409 PREVIOUS_UNCLOSED) or
/// before the latest month (409 EARLIER_THAN_LATEST). These tests need several open months at once, or build months
/// newest first, as a reopened month or the release before S5 leaves them; such a run is written as `runs::create`
/// writes it. Every other answer is passed on.
async fn create_run(
    module: &payroll::Payroll,
    by: &access::Caller<'_>,
    meta: &audit::RequestMeta,
    input: &payroll::runs::PayrollRunInput,
) -> Result<payroll::runs::PayrollRun, kernel::AppError> {
    match payroll::runs::create(module, by, meta, input).await {
        Err(error)
            if error.details.first().is_some_and(|detail| {
                detail.code == "PREVIOUS_UNCLOSED" || detail.code == "EARLIER_THAN_LATEST"
            }) =>
        {
            let tenant = by.principal.tenant;
            let mut tx = module.database().begin_tenant(&tenant).await.unwrap();
            let id: uuid::Uuid = sqlx::query_scalar(
                "INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end, created_by_membership_id) \
                 SELECT $1, $2, m.d, (m.d + interval '1 month - 1 day')::date, $4 FROM (SELECT $3::date AS d) m RETURNING id",
            )
            .bind(*tenant.tenant_id.as_uuid())
            .bind(input.legal_entity_id)
            .bind(format!("{}-01", input.month))
            .bind(by.principal.membership_id)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            tx.commit().await.unwrap();
            payroll::runs::get(module, by, id).await
        }
        other => other,
    }
}

static ACCESS: RoleAccess = RoleAccess;
const REGISTRY: Registry = Registry::new(&[
    alerts::PERMISSIONS,
    access::PERMISSIONS,
    tenancy::PERMISSIONS,
    approvals::PERMISSIONS,
    people::PERMISSIONS,
    leave::PERMISSIONS,
    attendance::PERMISSIONS,
    payroll::PERMISSIONS,
]);
const NAME: &str = "كسر جهاز تجريبي";
const NOTE: &str = "seen by HR only";
const HEADERS: [&str; 6] = [
    "الرقم الوظيفي",
    "النوع",
    "اسم البند",
    "المبلغ (ر.س)",
    "دقائق الوقت الإضافي",
    "ملاحظة",
];

struct World {
    db: TestDb,
    tenant: TenantContext,
    module: Payroll,
    hr: Principal,
    run: Uuid,
    /// E001, E002 and 0003 in the run's legal entity.
    people: [Uuid; 3],
}

fn caller(principal: &Principal) -> Caller<'_> {
    Caller {
        principal: *principal,
        access: &ACCESS,
    }
}

fn meta() -> RequestMeta {
    RequestMeta::default()
}

/// A DRAFT run of 2026-11; OTH9 works in another legal entity of the company.
async fn world() -> World {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let hr = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
    // Approves the runs.
    member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::Owner).await;
    let t = *tenant.tenant_id.as_uuid();
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let mut entities = Vec::new();
    for name in ["Synthetic Main", "Synthetic Other"] {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO legal_entities (tenant_id, name_ar, name_en, mhrsd_office_code, mhrsd_sequence) \
             VALUES ($1, 'منشأة', $2, '1', '12345') RETURNING id",
        )
        .bind(t)
        .bind(name)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        entities.push(id);
    }
    // The month is paid from live attendance: the confirmed sheet has its own tests (T-0149).
    sqlx::query(
        "INSERT INTO tenant_settings (tenant_id, key, value_type, value) \
         VALUES ($1, 'payroll.attendance_source', 'string', '\"LIVE\"')",
    )
    .bind(t)
    .execute(&mut *tx)
    .await
    .unwrap();
    let mut people = Vec::new();
    for (code, entity) in [("E001", 0), ("E002", 0), ("0003", 0), ("OTH9", 1)] {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
             family_name_en, nationality, gender, hire_date, legal_entity_id) \
             VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', '2020-01-01', $3) \
             RETURNING id",
        )
        .bind(t)
        .bind(code)
        .bind(entities[entity])
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        people.push(id);
    }
    tx.commit().await.unwrap();
    let module = Payroll::new(
        db.app_user().clone(),
        Arc::new(FakeClock::new(
            Utc.with_ymd_and_hms(2026, 12, 11, 9, 0, 0).unwrap(),
        )),
        Arc::new(leave::calendar::LeaveCalendar),
        Some(Arc::new(Keyring::new(Arc::new(LocalKek::for_tests(7))))),
    );
    let run = create_run(
        &module,
        &caller(&hr),
        &meta(),
        &PayrollRunInput {
            legal_entity_id: entities[0],
            month: "2026-11".into(),
        },
    )
    .await
    .unwrap()
    .id;
    World {
        db,
        tenant,
        module,
        hr,
        run,
        people: [people[0], people[1], people[2]],
    }
}

/// A file with our headers; a text that is a number is written as a number, except the code.
fn file(rows: &[[&str; 6]]) -> Vec<u8> {
    let mut book = Workbook::new();
    let sheet = book.add_worksheet();
    for (col, header) in (0..).zip(HEADERS) {
        sheet.write_string(0, col, header).unwrap();
    }
    for (line, row) in (1..).zip(rows) {
        for (col, value) in (0..).zip(*row) {
            match value.parse::<f64>() {
                Ok(number) if col > 0 => sheet.write_number(line, col, number).unwrap(),
                _ => sheet.write_string(line, col, value).unwrap(),
            };
        }
    }
    book.save_to_buffer().unwrap()
}

/// Every cell of a sheet as text.
fn cells(book: &EntryWorkbook, sheet: &str) -> Vec<Vec<String>> {
    let mut book: Xlsx<_> = Xlsx::new(Cursor::new(book.bytes.clone())).unwrap();
    book.worksheet_range(sheet)
        .unwrap()
        .rows()
        .map(|row| row.iter().map(Data::to_string).collect())
        .collect()
}

async fn check_as(w: &World, who: &Principal, file: &[u8]) -> Result<EntryFileCheck, AppError> {
    entry_import::check(&w.module, &caller(who), w.run, file.to_vec()).await
}

async fn check(w: &World, file: &[u8]) -> EntryFileCheck {
    check_as(w, &w.hr, file).await.unwrap()
}

async fn save(w: &World, file: &[u8], check: &str) -> Result<EntryFileSaved, AppError> {
    entry_import::save(
        &w.module,
        &caller(&w.hr),
        &meta(),
        w.run,
        file.to_vec(),
        check,
    )
    .await
}

async fn refused(w: &World, file: &[u8]) -> Result<EntryWorkbook, AppError> {
    entry_import::refused(&w.module, &caller(&w.hr), w.run, file.to_vec()).await
}

async fn template(w: &World, who: &Principal) -> Result<EntryWorkbook, AppError> {
    entry_import::template(&w.module, &caller(who), &meta(), w.run).await
}

/// By employee, then amount: the entries of one file are saved at the same moment.
async fn entries(w: &World) -> Vec<RunEntry> {
    let mut items = payroll::runs::list_entries(&w.module, &caller(&w.hr), w.run)
        .await
        .unwrap()
        .items;
    let place = |e: &RunEntry| w.people.iter().position(|p| *p == e.employee_id);
    items.sort_by_key(|e| (place(e), e.amount));
    items
}

async fn add(w: &World, employee_id: Uuid, name: &str, amount: i64, note: &str) -> RunEntry {
    let input = RunEntryInput {
        employee_id,
        kind: EntryKind::Deduction,
        code: None,
        name_ar: Some(name.to_owned()),
        name_en: None,
        amount: Some(Money::from_halalas(amount)),
        overtime_minutes: None,
        days: None,
        note: Some(note.to_owned()),
        idempotency_key: None,
        consent_on: None,
        reason: None,
        payment_way: None,
    };
    payroll::runs::add_entry(&w.module, &caller(&w.hr), &meta(), w.run, &input)
        .await
        .unwrap()
}

async fn number(w: &World, statement: &'static str) -> i64 {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let count = sqlx::query_scalar(statement)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    count
}

async fn remembered(w: &World) -> i64 {
    number(w, "SELECT count(*) FROM payroll_entry_names").await
}

/// Audit rows of the company that hold `text` anywhere.
async fn audited(w: &World, text: &str) -> i64 {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let count = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events a WHERE position($1 IN to_jsonb(a)::text) > 0",
    )
    .bind(text)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    count
}

fn problem(error: &AppError) -> (ErrorCode, String) {
    let detail = error
        .details
        .first()
        .map(|d| format!("{}:{}", d.field, d.code))
        .unwrap_or_default();
    (error.code, detail)
}

fn statuses(check: &EntryFileCheck) -> Vec<EntryRowStatus> {
    check.rows.iter().map(|row| row.status).collect()
}

/// The whole way: what the check shows is what is saved, the refused rows come back with a reason, and
/// their corrected file adds only them.
#[tokio::test]
async fn the_rows_shown_are_saved_and_the_refused_ones_are_corrected_alone() {
    let w = world().await;
    let upload = file(&[
        ["E001", "إضافة", "مكافأة", "500", "", ""],
        ["e002", "حسم", NAME, "١٥٠٫٥٠", "", NOTE],
        ["0003", "وقت إضافي", "", "", "90", ""],
        ["9999", "حسم", NAME, "10", "", ""],
        ["E001", "حسم", "=1+1", "-5", "", ""],
        ["E002", "", "", "", "", ""],
    ]);
    let shown = check(&w, &upload).await;
    assert_eq!(statuses(&shown), [Ready, Ready, Ready, Refused, Refused]);
    assert_eq!((shown.ready, shown.refused, shown.already_saved), (3, 2, 0));
    assert_eq!(shown.ready_additions, Money::from_halalas(50_000));
    assert_eq!(shown.ready_deductions, Money::from_halalas(15_050));
    assert_eq!(shown.ready_overtime_minutes, 90);
    assert!(!shown.rows[0].new_name && shown.rows[1].new_name);
    assert_eq!(shown.rows[1].row, 3);
    assert_eq!(shown.rows[1].employee_id, Some(w.people[1]));
    assert_eq!(shown.rows[3].employee_id, None);
    assert_eq!(shown.rows[3].problems[0].code, "NOT_IN_RUN");
    assert_eq!(shown.rows[4].problems[0].code, "OUT_OF_RANGE");
    // The check wrote nothing.
    assert!(entries(&w).await.is_empty());
    assert_eq!(remembered(&w).await, 0);

    let token = shown.check.unwrap();
    let saved = save(&w, &upload, &token).await.unwrap();
    assert_eq!((saved.saved, saved.refused, saved.already_saved), (3, 2, 0));
    let stored = entries(&w).await;
    let facts: Vec<_> = stored
        .iter()
        .map(|e| {
            (
                e.employee_id,
                e.kind,
                e.amount.map(Money::halalas),
                e.overtime_minutes,
                e.name_ar.as_deref(),
                e.note.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        facts,
        [
            (
                w.people[0],
                EntryKind::Addition,
                Some(50_000),
                None,
                None,
                None
            ),
            (
                w.people[1],
                EntryKind::Deduction,
                Some(15_050),
                None,
                Some(NAME),
                Some(NOTE)
            ),
            (w.people[2], EntryKind::Overtime, None, Some(90), None, None),
        ]
    );
    assert_eq!(stored[0].code, "BONUS");
    assert_eq!(remembered(&w).await, 1);
    // One audit row per entry and one for the file; no name and no note in any.
    assert_eq!(audited(&w, "payroll.entry.create").await, 3);
    // T-0244 S3: each says it came from an Excel file.
    assert_eq!(audited(&w, r#""source": "EXCEL""#).await, 3);
    // T-0278: and so does the history of the person.
    let history = payroll::entry_history::of_person(&w.module, &caller(&w.hr), w.run, w.people[1])
        .await
        .unwrap();
    assert_eq!(history.entries.len(), 1);
    let events = &history.entries[0].events;
    assert_eq!(events.len(), 1);
    assert_eq!(
        (events[0].source, events[0].reason.as_deref()),
        (Some(payroll::runs::EntrySource::Excel), None)
    );
    let after = events[0].after.as_ref().unwrap();
    assert_eq!(after.amount, Some(Money::from_halalas(15_050)));
    assert_eq!(after.name_ar.as_deref(), Some(NAME));
    assert_eq!(audited(&w, "payroll.entry_file.save").await, 1);
    assert_eq!(audited(&w, NAME).await + audited(&w, NOTE).await, 0);

    // The refused rows as typed, with the reason; text that looks like a formula is still text.
    let book = refused(&w, &upload).await.unwrap();
    assert_eq!(book.file_name, "payroll-entries-2026-11-refused.xlsx");
    let rows = cells(&book, "البنود");
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0][8], "سبب الرفض");
    assert_eq!(rows[1][0], "9999");
    assert!(rows[1][8].contains("لا يوجد"));
    assert_eq!(rows[2][3], "=1+1");
    assert_eq!(rows[2][4], "-5");

    // Corrected and sent alone: only those two are new. They may carry a name known by now.
    let corrected = file(&[
        ["E001", "حسم", NAME, "10", "", ""],
        ["E001", "حسم", "=1+1", "5", "", ""],
    ]);
    let shown = check(&w, &corrected).await;
    assert_eq!(statuses(&shown), [Ready, Ready]);
    assert!(!shown.rows[0].new_name);
    let saved = save(&w, &corrected, &shown.check.unwrap()).await.unwrap();
    assert_eq!(saved.saved, 2);
    assert_eq!(entries(&w).await.len(), 5);
    w.db.drop_database().await;
}

/// The same file again, the same rows in another file, and two clicks at once never double an amount.
#[tokio::test]
async fn the_same_rows_are_saved_once() {
    let w = world().await;
    let rows = [
        ["E001", "حسم", NAME, "150", "", NOTE],
        ["E002", "حسم", NAME, "150", "", NOTE],
        ["0003", "وقت إضافي", "", "", "60", ""],
    ];
    let upload = file(&rows);
    let token = check(&w, &upload).await.check.unwrap();
    let (first, second) = tokio::join!(save(&w, &upload, &token), save(&w, &upload, &token));
    let mut saved = [first.unwrap().saved, second.unwrap().saved];
    saved.sort_unstable();
    assert_eq!(saved, [0, 3]);
    assert_eq!(entries(&w).await.len(), 3);

    // Sorted again, the name in another spelling, the amount as text.
    let again = file(&[
        rows[2],
        ["E002", "خصم", "كسر  جهاز تجريبى", "١٥٠", "", NOTE],
        rows[0],
    ]);
    let shown = check(&w, &again).await;
    assert_eq!(statuses(&shown), [AlreadySaved; 3]);
    assert_eq!(shown.check, None);
    assert_eq!(save(&w, &again, "").await.unwrap().saved, 0);
    assert_eq!(entries(&w).await.len(), 3);

    // Another amount for the same name is one more entry, with a warning; a row twice is refused.
    let more = file(&[
        rows[0],
        ["E001", "حسم", NAME, "40", "", NOTE],
        ["E001", "حسم", NAME, "40", "", NOTE],
    ]);
    let shown = check(&w, &more).await;
    assert_eq!(statuses(&shown), [AlreadySaved, Ready, Refused]);
    assert!(shown.rows[1].same_name_in_run);
    assert_eq!(shown.rows[2].problems[0].code, "REPEATED_IN_FILE");
    let saved = save(&w, &more, &shown.check.unwrap()).await.unwrap();
    assert_eq!((saved.saved, saved.already_saved, saved.refused), (1, 1, 1));
    assert_eq!(entries(&w).await.len(), 4);

    // An entry that was deleted (E001, 150) is not in the run any more: its row can be saved again.
    let deleted = entries(&w).await.swap_remove(1);
    payroll::runs::delete_entry(
        &w.module,
        &caller(&w.hr),
        &meta(),
        w.run,
        deleted.id,
        deleted.version,
    )
    .await
    .unwrap();
    assert_eq!(check(&w, &upload).await.ready, 1);
    w.db.drop_database().await;
}

/// A file with the old name of a joined pair: the rows saved before are known again, new ones take the name
/// that stayed, and the template offers that one only.
#[tokio::test]
async fn a_file_with_a_joined_name_finds_the_name_that_stayed() {
    const STAYS: &str = "تلف جهاز تجريبي";
    let w = world().await;
    let upload = file(&[["E001", "حسم", NAME, "150", "", NOTE]]);
    let token = check(&w, &upload).await.check.unwrap();
    save(&w, &upload, &token).await.unwrap();
    let from = entries(&w).await[0].code.clone();
    let into = add(&w, w.people[1], STAYS, 100, NOTE).await.code;
    let hr = caller(&w.hr);
    let shown = payroll::name_join::preview(&w.module, &hr, &from, &into)
        .await
        .unwrap();
    let join = payroll::name_join::EntryNameJoinInput {
        into: into.clone(),
        check: shown.check,
    };
    payroll::name_join::join(&w.module, &hr, &meta(), &from, &join)
        .await
        .unwrap();

    let again = file(&[
        ["E001", "حسم", NAME, "150", "", NOTE],
        ["E001", "حسم", STAYS, "150", "", NOTE],
        ["0003", "حسم", NAME, "20", "", NOTE],
    ]);
    let shown = check(&w, &again).await;
    // Both names say the same entry now, so the second row repeats the first.
    assert_eq!(statuses(&shown), [AlreadySaved, Refused, Ready]);
    assert_eq!(shown.rows[1].problems[0].code, "REPEATED_IN_FILE");
    assert_eq!(shown.rows[2].name_ar, STAYS);
    assert!(!shown.rows[2].new_name);
    save(&w, &again, &shown.check.unwrap()).await.unwrap();
    let stored = entries(&w).await;
    assert_eq!(stored.len(), 3);
    assert!(stored.iter().all(|e| e.code == into));
    let book = template(&w, &w.hr).await.unwrap();
    let names: Vec<String> = cells(&book, "الأسماء").into_iter().flatten().collect();
    assert!(names.iter().any(|name| name == STAYS));
    assert!(names.iter().all(|name| name != NAME));
    w.db.drop_database().await;
}

/// The company's own name that is also the name of a ready type: the file finds the company's, and once that is
/// stopped the row is refused. It never becomes the ready type.
#[tokio::test]
async fn the_own_name_in_a_file_comes_before_the_ready_type() {
    const OWN: &str = "خصم آخر";
    let w = world().await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let code: String = sqlx::query_scalar(
        "INSERT INTO payroll_entry_names (tenant_id, kind, name_ar, match_key) VALUES ($1, 'DEDUCTION', $2, $3) \
         RETURNING code",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(OWN)
    .bind(payroll::entry_names::match_key(OWN))
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let upload = file(&[
        ["E001", "خصم", OWN, "150", "", NOTE],
        ["E002", "خصم", "حسم آخر", "20", "", NOTE],
    ]);
    let shown = check(&w, &upload).await;
    assert_eq!(statuses(&shown), [Ready, Ready]);
    assert!(!shown.rows[0].new_name);
    assert_eq!(shown.rows[0].name_ar, OWN);
    save(&w, &upload, &shown.check.unwrap()).await.unwrap();
    let codes: Vec<String> = entries(&w).await.into_iter().map(|e| e.code).collect();
    assert_eq!(codes, [code.as_str(), "OTHER_DEDUCTION"]);

    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE payroll_entry_names SET stopped_at = now() WHERE code = $1")
        .bind(&code)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let again = file(&[
        ["0003", "خصم", OWN, "30", "", NOTE],
        ["0003", "خصم", "حسم آخر", "40", "", NOTE],
    ]);
    let shown = check(&w, &again).await;
    assert_eq!(statuses(&shown), [Refused, Ready]);
    assert_eq!(
        (
            shown.rows[0].problems[0].field.as_str(),
            shown.rows[0].problems[0].code.as_str()
        ),
        ("name", "NAME_STOPPED")
    );
    save(&w, &again, &shown.check.unwrap()).await.unwrap();
    let stored = entries(&w).await;
    assert_eq!(stored.len(), 3);
    assert_eq!(stored.iter().filter(|e| e.code == code).count(), 1);
    w.db.drop_database().await;
}

/// T-0280 S3l: absence in a file is an item of the company with a warning, and the company's own penalty is found with either word
/// for a deduction, before the ready one.
#[tokio::test]
async fn a_file_with_absence_and_an_own_penalty() {
    const OWN: &str = "حسم جزائي";
    let w = world().await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let own: String = sqlx::query_scalar(
        "INSERT INTO payroll_entry_names (tenant_id, kind, name_ar, match_key) VALUES ($1, 'DEDUCTION', $2, $3) \
         RETURNING code",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(OWN)
    .bind(payroll::entry_names::match_key(OWN))
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let upload = file(&[
        ["E001", "خصم", "الغياب", "150", "", NOTE],
        ["E002", "خصم", "خصم جزائي", "20", "", NOTE],
    ]);
    let shown = check(&w, &upload).await;
    assert_eq!(statuses(&shown), [Ready, Ready]);
    let (absence, penalty) = (&shown.rows[0], &shown.rows[1]);
    assert!(absence.new_name && !penalty.new_name);
    assert_eq!(absence.also_taken_by_system.as_deref(), Some("ABSENCE"));
    assert_eq!(penalty.name_ar, OWN);
    assert_eq!(
        penalty.also_taken_by_system.as_deref(),
        Some("DISCIPLINARY_DEDUCTION")
    );
    save(&w, &upload, &shown.check.unwrap()).await.unwrap();
    let stored = entries(&w).await;
    assert_eq!(stored.len(), 2);
    assert!(stored[0].code.starts_with("NAME_") && stored[0].code != own);
    assert_eq!(stored[0].also_taken_by_system.as_deref(), Some("ABSENCE"));
    assert_eq!(stored[1].code, own);
    // The same file again adds nothing.
    assert_eq!(
        statuses(&check(&w, &upload).await),
        [AlreadySaved, AlreadySaved]
    );
    w.db.drop_database().await;
}

/// T-0280 S3f: the file has no column for the way, so each addition takes the default of its item, and the check shows it. A
/// default that changed since is a change of what was shown.
#[tokio::test]
async fn an_addition_in_a_file_takes_the_way_of_its_item() {
    use payroll::entry_ways::EntryPaymentWay::{InRun, OutsideRun};
    use payroll::item_settings::{self, PayItemSettingInput, PaymentWay};
    use payroll::pay_items::PayItemKind;
    let w = world().await;
    let set = async |version: i32, way: PaymentWay| {
        let input = PayItemSettingInput {
            expected_version: version,
            enabled: Some(Some(true)),
            payment_way: Some(way),
            ..Default::default()
        };
        let item = (PayItemKind::Addition, "BONUS");
        item_settings::set(&w.module, &caller(&w.hr), &meta(), item, None, &input)
            .await
            .unwrap()
    };
    let upload = file(&[
        ["E001", "إضافة", "مكافأة", "150", "", NOTE],
        ["E002", "إضافة", "عمولة", "20", "", NOTE],
    ]);
    let old = check(&w, &upload).await;
    assert_eq!(old.ready_outside_run.halalas(), 0);
    set(0, PaymentWay::OutsideRun).await;
    assert!(save(&w, &upload, &old.check.unwrap()).await.is_err());
    let shown = check(&w, &upload).await;
    let ways: Vec<_> = shown.rows.iter().map(|row| row.payment_way).collect();
    assert_eq!(ways, [OutsideRun, InRun]);
    assert_eq!(
        (
            shown.ready_additions.halalas(),
            shown.ready_outside_run.halalas()
        ),
        (17_000, 15_000)
    );
    save(&w, &upload, &shown.check.unwrap()).await.unwrap();
    let saved: Vec<_> = entries(&w).await.iter().map(|e| e.payment_way).collect();
    assert_eq!(saved, [OutsideRun, InRun]);
    w.db.drop_database().await;
}

/// q1017-1 and q1017-4: an addition of the company from before the ready one of its English name. The English name in a file is
/// the company's item, with its way and its switch; a file that was saved before is known again; its row shows the way it was
/// saved with.
#[tokio::test]
async fn the_english_name_of_an_own_addition_comes_before_the_ready_one() {
    use payroll::entry_ways::EntryPaymentWay::{InRun, OutsideRun};
    use payroll::item_settings::{self, PayItemSettingInput, PaymentWay};
    use payroll::pay_items::PayItemKind;
    let w = world().await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let own: String = sqlx::query_scalar(
        "INSERT INTO payroll_entry_names (tenant_id, kind, name_ar, name_en, match_key, match_key_en) \
         VALUES ($1, 'ADDITION', 'عيدية', 'Eid bonus', $2, $3) RETURNING code",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(payroll::entry_names::match_key("عيدية"))
    .bind(payroll::entry_names::match_key("Eid bonus"))
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    // As the release before saved the first row of the file below.
    sqlx::query(
        "INSERT INTO payroll_run_entries (tenant_id, run_id, employee_id, kind, code, name_ar, name_en, amount, note) \
         VALUES ($1, $2, $3, 'ADDITION', $4, 'عيدية', 'Eid bonus', 15000, $5)",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.run)
    .bind(w.people[0])
    .bind(&own)
    .bind(NOTE)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let way = PayItemSettingInput {
        expected_version: 0,
        enabled: Some(Some(true)),
        payment_way: Some(PaymentWay::OutsideRun),
        ..Default::default()
    };
    let item = (PayItemKind::Addition, own.as_str());
    item_settings::set(&w.module, &caller(&w.hr), &meta(), item, None, &way)
        .await
        .unwrap();

    let upload = file(&[
        ["E001", "إضافة", "Eid bonus", "150", "", NOTE],
        ["E002", "إضافة", "EID  bonus", "20", "", NOTE],
    ]);
    let shown = check(&w, &upload).await;
    assert_eq!(statuses(&shown), [AlreadySaved, Ready]);
    let seen: Vec<_> = shown
        .rows
        .iter()
        .map(|row| (row.name_ar.as_str(), row.payment_way))
        .collect();
    assert_eq!(seen, [("عيدية", InRun), ("عيدية", OutsideRun)]);
    save(&w, &upload, &shown.check.unwrap()).await.unwrap();
    let saved: Vec<_> = entries(&w)
        .await
        .into_iter()
        .map(|entry| (entry.code, entry.payment_way))
        .collect();
    assert_eq!(saved, [(own.clone(), InRun), (own.clone(), OutsideRun)]);

    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE payroll_entry_names SET stopped_at = now() WHERE code = $1")
        .bind(&own)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let again = file(&[["0003", "إضافة", "Eid bonus", "30", "", NOTE]]);
    let shown = check(&w, &again).await;
    assert_eq!(statuses(&shown), [Refused]);
    assert_eq!(shown.rows[0].problems[0].code, "NAME_STOPPED");
    w.db.drop_database().await;
}

/// Between the check and the confirmation something changed: nothing is saved, and it says so.
#[tokio::test]
async fn only_what_was_shown_is_saved() {
    let w = world().await;
    let upload = file(&[
        ["E001", "حسم", NAME, "150", "", NOTE],
        ["E002", "حسم", NAME, "150", "", NOTE],
    ]);
    let token = check(&w, &upload).await.check.unwrap();
    add(&w, w.people[0], NAME, 15_000, NOTE).await;
    let error = save(&w, &upload, &token).await.unwrap_err();
    assert_eq!(
        problem(&error),
        (ErrorCode::Conflict, "check:CHANGED".to_owned())
    );
    assert_eq!(entries(&w).await.len(), 1);
    // Another file with the token of this one.
    let other = file(&[["E001", "حسم", NAME, "1500", "", NOTE]]);
    let error = save(&w, &other, &token).await.unwrap_err();
    assert_eq!(problem(&error).1, "check:CHANGED");
    assert_eq!(entries(&w).await.len(), 1);

    let all_wrong = file(&[["9999", "حسم", NAME, "150", "", NOTE]]);
    let error = save(&w, &all_wrong, &token).await.unwrap_err();
    assert_eq!(
        problem(&error),
        (
            ErrorCode::ValidationFailed,
            "file:NOTHING_TO_SAVE".to_owned()
        )
    );
    let fine = file(&[["0003", "حسم", NAME, "1", "", ""]]);
    let error = refused(&w, &fine).await.unwrap_err();
    assert_eq!(problem(&error).1, "file:NOTHING_REFUSED");
    assert_eq!(audited(&w, "payroll.entry_file.save").await, 0);
    w.db.drop_database().await;
}

/// The run's employees and the names in use; untouched it has nothing to save.
#[tokio::test]
async fn the_template_holds_the_runs_employees_and_the_names() {
    let w = world().await;
    add(&w, w.people[0], NAME, 100, NOTE).await;
    let book = template(&w, &w.hr).await.unwrap();
    let rows = cells(&book, "البنود");
    let codes: Vec<&str> = rows.iter().skip(1).map(|row| row[0].as_str()).collect();
    assert_eq!(codes, ["0003", "E001", "E002"]);
    assert!(rows[1][1].contains("تجريبي"));
    // T-0226: overtime in hours, beside the minutes of older files.
    assert!(rows[0][5].contains("2:30") && rows[0][6].contains("دقائق"));
    let names: Vec<String> = cells(&book, "الأسماء").into_iter().flatten().collect();
    assert!(names.iter().any(|name| name == NAME));
    assert!(names.iter().any(|name| name == "مخالفة مرورية"));
    assert_eq!(audited(&w, "payroll.entry_file.template").await, 1);
    let error = check_as(&w, &w.hr, &book.bytes).await.unwrap_err();
    assert_eq!(
        problem(&error),
        (ErrorCode::ValidationFailed, "file:EMPTY_FILE".to_owned())
    );
    w.db.drop_database().await;
}

/// A calculated run asks for a new calculation; a run sent for approval takes no file.
#[tokio::test]
async fn a_closed_run_takes_no_file() {
    let w = world().await;
    let hr = caller(&w.hr);
    payroll::runs::calculate_run(&w.module, &hr, &meta(), w.run)
        .await
        .unwrap();
    let upload = file(&[
        ["E001", "إضافة", "مكافأة", "500", "", ""],
        ["9999", "إضافة", "مكافأة", "500", "", ""],
    ]);
    let token = check(&w, &upload).await.check.unwrap();
    save(&w, &upload, &token).await.unwrap();
    let run = payroll::runs::get(&w.module, &hr, w.run).await.unwrap();
    assert_eq!(
        (run.status, run.needs_recalculation),
        (RunStatus::Calculated, true)
    );
    // The same file again leaves a calculated run as it is.
    payroll::runs::calculate_run(&w.module, &hr, &meta(), w.run)
        .await
        .unwrap();
    assert_eq!(save(&w, &upload, &token).await.unwrap().saved, 0);
    let run = payroll::runs::get(&w.module, &hr, w.run).await.unwrap();
    assert!(!run.needs_recalculation);
    let refusals = kept(&w, w.run).await;
    assert_eq!(refusals.items.len(), 1);

    payroll::runs::review(&w.module, &hr, &meta(), w.run)
        .await
        .unwrap();
    // Nobody corrects a row of a run that was sent; when and how many stays on the run.
    let closed_rows = kept(&w, w.run).await;
    assert_eq!((closed_rows.at, closed_rows.items.len()), (refusals.at, 0));
    let closed = (ErrorCode::Conflict, "status:RUN_NOT_OPEN".to_owned());
    let errors = [
        template(&w, &w.hr).await.unwrap_err(),
        check_as(&w, &w.hr, &upload).await.unwrap_err(),
        save(&w, &upload, &token).await.unwrap_err(),
        refused(&w, &upload).await.unwrap_err(),
        entry_import::begin(&w.module, &hr, w.run)
            .await
            .unwrap_err(),
    ];
    for error in &errors {
        assert_eq!(problem(error), closed);
    }
    assert_eq!(entries(&w).await.len(), 1);
    w.db.drop_database().await;
}

#[tokio::test]
async fn another_right_or_company_gets_nothing() {
    let w = world().await;
    let upload = file(&[["E001", "إضافة", "مكافأة", "500", "", ""]]);
    let token = check(&w, &upload).await.check.unwrap();
    let (migrator, app) = (w.db.migrator(), w.db.app_user());
    let officer = member_with_role(migrator, app, w.tenant, DefaultRole::HrOfficer).await;
    let other = tenant_with_roles(migrator, app, &REGISTRY).await;
    let stranger = member_with_role(migrator, app, other, DefaultRole::Owner).await;
    for (who, expected) in [
        (officer, ErrorCode::Forbidden),
        (stranger, ErrorCode::NotFound),
    ] {
        let as_him = caller(&who);
        let errors = [
            template(&w, &who).await.unwrap_err(),
            check_as(&w, &who, &upload).await.unwrap_err(),
            entry_import::save(&w.module, &as_him, &meta(), w.run, upload.clone(), &token)
                .await
                .unwrap_err(),
            entry_import::refused(&w.module, &as_him, w.run, upload.clone())
                .await
                .unwrap_err(),
            entry_import::begin(&w.module, &as_him, w.run)
                .await
                .unwrap_err(),
        ];
        for error in &errors {
            assert_eq!(error.code, expected);
        }
    }
    assert!(entries(&w).await.is_empty());
    w.db.drop_database().await;
}

async fn kept(w: &World, run: Uuid) -> payroll::entry_file_record::EntryFileRefusals {
    payroll::entry_file_record::refusals(&w.module, &caller(&w.hr), run)
        .await
        .unwrap()
}

/// T-0280 S5: the run tells of its last file; the refused rows are kept without amounts and names, and only as long as somebody can
/// correct them.
#[tokio::test]
async fn the_run_tells_of_its_last_file_and_keeps_why_rows_were_refused() {
    let w = world().await;
    let hr = caller(&w.hr);
    let run = async || payroll::runs::get(&w.module, &hr, w.run).await.unwrap();
    assert_eq!(run().await.last_entry_file, None);
    let none = kept(&w, w.run).await;
    assert!(none.at.is_none() && none.items.is_empty());

    let first = file(&[
        ["E001", "إضافة", "مكافأة", "500", "", NOTE],
        ["9999", "إضافة", "مكافأة", "777.77", "", NOTE],
        ["Somebody Synthetic", "إضافة", "مكافأة", "500", "", ""],
        ["E002", "إضافة", "مكافأة", "nothing", "", ""],
    ]);
    let shown = check(&w, &first).await;
    assert_eq!(run().await.last_entry_file, None, "a check writes nothing");
    save(&w, &first, shown.check.as_deref().unwrap())
        .await
        .unwrap();
    let told = run().await.last_entry_file.unwrap();
    assert_eq!((told.saved, told.already_saved, told.refused), (1, 0, 3));
    assert_eq!(told.by, None, "this user has no employee record");
    let refusals = kept(&w, w.run).await;
    assert_eq!(refusals.at, Some(told.at));
    let rows: Vec<(i64, Option<&str>)> = refusals
        .items
        .iter()
        .map(|row| (row.row, row.employee_code.as_deref()))
        .collect();
    assert_eq!(rows, [(3, Some("9999")), (4, None), (5, Some("E002"))]);
    for (row, kept) in shown
        .rows
        .iter()
        .filter(|row| row.status == Refused)
        .zip(&refusals.items)
    {
        assert_eq!(row.problems, kept.problems);
    }
    let held = async |text: &'static str| {
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        let found: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM payroll_run_entry_files f WHERE position($1 IN to_jsonb(f)::text) > 0",
        )
        .bind(text)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        tx.rollback().await.unwrap();
        found
    };
    assert_eq!(held("9999").await, 1);
    for text in ["777.77", "77777", "nothing", "Somebody", NOTE, "مكافأة"] {
        assert_eq!(held(text).await, 0, "{text}");
    }

    // Sent again it saves nothing and changes nothing; the next file takes its place.
    let again = shown.check.unwrap();
    assert_eq!(save(&w, &first, &again).await.unwrap().saved, 0);
    assert_eq!(run().await.last_entry_file, Some(told));
    let second = file(&[
        ["E002", "إضافة", "مكافأة", "500", "", ""],
        ["8888", "إضافة", "مكافأة", "500", "", ""],
    ]);
    let token = check(&w, &second).await.check.unwrap();
    save(&w, &second, &token).await.unwrap();
    let told = run().await.last_entry_file.unwrap();
    assert_eq!((told.saved, told.refused), (1, 1));
    let refusals = kept(&w, w.run).await;
    assert_eq!(refusals.items.len(), 1);
    assert_eq!(refusals.items[0].employee_code.as_deref(), Some("8888"));

    // 30 days later the rows are emptied. The job of the first file leaves those of the second.
    let mut registry = jobs::Registry::new();
    registry
        .register_job(
            payroll::entry_file_record::EXPIRE_JOB,
            payroll::entry_file_record::ExpireHandler,
            jobs::JobOptions::default(),
        )
        .unwrap();
    let config = jobs::WorkerConfig::new("entry-file-rows");
    let worker = jobs::Worker::new(w.db.app_worker().clone(), registry, config).unwrap();
    assert_eq!(worker.run_once().await.unwrap(), 0, "not before its day");
    let admin = w.db.admin_pool().await;
    let days: f64 = sqlx::query_scalar(
        "SELECT (extract(epoch FROM max(run_at) - now()) / 86400)::float8 FROM job_claims \
         WHERE kind = 'payroll.run.refused_rows_expire'",
    )
    .fetch_one(&admin)
    .await
    .unwrap();
    assert!((29.9..=30.0).contains(&days), "{days}");
    let next_is_due = async || {
        let moved = sqlx::query(
            "UPDATE job_claims SET run_at = now() - interval '1 second' WHERE job_id = (SELECT job_id FROM job_claims \
             WHERE kind = 'payroll.run.refused_rows_expire' AND status = 'queued' ORDER BY run_at LIMIT 1)",
        )
        .execute(&admin)
        .await
        .unwrap();
        assert_eq!(moved.rows_affected(), 1);
        assert_eq!(worker.run_once().await.unwrap(), 1);
    };
    next_is_due().await;
    assert_eq!(kept(&w, w.run).await, refusals);
    next_is_due().await;
    let emptied = kept(&w, w.run).await;
    assert!(emptied.items.is_empty());
    assert_eq!(emptied.at, Some(told.at));
    assert_eq!(run().await.last_entry_file, Some(told), "the counts stay");
    admin.close().await;

    // Who may not upload does not read them, and another company finds no run.
    let (migrator, app) = (w.db.migrator(), w.db.app_user());
    let officer = member_with_role(migrator, app, w.tenant, DefaultRole::HrOfficer).await;
    let other = tenant_with_roles(migrator, app, &REGISTRY).await;
    let stranger = member_with_role(migrator, app, other, DefaultRole::Owner).await;
    for (who, expected) in [
        (officer, ErrorCode::Forbidden),
        (stranger, ErrorCode::NotFound),
    ] {
        let answer = payroll::entry_file_record::refusals(&w.module, &caller(&who), w.run).await;
        assert_eq!(answer.unwrap_err().code, expected);
    }

    // Deleting the run deletes the record.
    payroll::run_delete::delete(&w.module, &hr, &meta(), w.run)
        .await
        .unwrap();
    assert_eq!(
        number(&w, "SELECT count(*) FROM payroll_run_entry_files").await,
        0
    );
    w.db.drop_database().await;
}
