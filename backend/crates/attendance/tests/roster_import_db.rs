//! T-0262 S2 against a real PostgreSQL (TestDb): the roster from an Excel file. Synthetic data only.
//!
//! 1. A mixed file: the good rows are one-day DRAFT changes (seen by the publish preview and its conflict
//!    check), the bad rows come back with their reasons, in the JSON and as a file; nothing is published.
//!    The same file again replaces its own drafts.
//! 2. A wrong type and a workbook with a macro are refused as a whole; nothing is written.
//! 3. Reach: an employee outside the caller's grant is rejected like an unknown code; no right, no file.
//! 4. Isolation: another company's employees and patterns are not found from here, and the other way.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;
use std::io::{Cursor, Read, Write};
use std::sync::Arc;

use access::testing::{member, member_with_role, tenant_with_roles};
use access::{Caller, DataScope, DefaultRole, Principal, Registry, RoleAccess};
use attendance::compute::PatternKind;
use attendance::patterns::{PatternPeriodInput, WorkPattern, WorkPatternInput};
use attendance::roster::RosterScopeInput;
use attendance::roster_check::RosterConflictCode;
use attendance::roster_import::{RosterImportResult, RosterImportRowStatus};
use attendance::{AbsenceCalendar, Attendance, CalendarFuture, LeaveSpan};
use audit::RequestMeta;
use calamine::{Data, Reader, Xlsx};
use chrono::{NaiveDate, TimeZone, Utc};
use db::TenantTx;
use db::testing::TestDb;
use kernel::{AppError, CivilDate, ErrorCode, FakeClock, TenantContext};
use rust_xlsxwriter::{ExcelDateTime, Format, Workbook};
use uuid::Uuid;

static ACCESS: RoleAccess = RoleAccess;
const REGISTRY: Registry = Registry::new(&[
    access::PERMISSIONS,
    tenancy::PERMISSIONS,
    approvals::PERMISSIONS,
    people::PERMISSIONS,
    attendance::PERMISSIONS,
]);

fn ymd(d: u32) -> NaiveDate {
    // December 2026; today is Fri 11.
    NaiveDate::from_ymd_opt(2026, 12, d).unwrap()
}

fn caller(principal: &Principal) -> Caller<'_> {
    Caller {
        principal: *principal,
        access: &ACCESS,
    }
}

/// Approved leave given by the test; no holidays.
struct TestCalendar {
    leave: Vec<LeaveSpan>,
}

impl AbsenceCalendar for TestCalendar {
    fn holidays<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _from: NaiveDate,
        _to: NaiveDate,
    ) -> CalendarFuture<'a, BTreeSet<NaiveDate>> {
        Box::pin(async move { Ok(BTreeSet::new()) })
    }

    fn approved_leave<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        employees: &'a [Uuid],
        from: NaiveDate,
        to: NaiveDate,
    ) -> CalendarFuture<'a, Vec<LeaveSpan>> {
        Box::pin(async move {
            Ok(self
                .leave
                .iter()
                .filter(|l| employees.contains(&l.employee_id) && l.start <= to && from <= l.end)
                .cloned()
                .collect())
        })
    }
}

fn module(db: &TestDb, leave: Vec<LeaveSpan>) -> Attendance {
    let clock = Arc::new(FakeClock::new(
        Utc.with_ymd_and_hms(2026, 12, 11, 9, 0, 0).unwrap(),
    ));
    Attendance::new(
        db.app_user().clone(),
        clock,
        Arc::new(TestCalendar { leave }),
    )
}

/// One company: an owner, an org unit, employees by code (in the unit or not), and the pattern "Office".
struct Company {
    tenant: TenantContext,
    owner: Principal,
    unit: Uuid,
    office: WorkPattern,
    employees: Vec<Uuid>,
}

async fn company(db: &TestDb, codes: &[(&str, bool)]) -> Company {
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let owner = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::Owner).await;
    let t = *tenant.tenant_id.as_uuid();
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'Synthetic') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let unit: Uuid = sqlx::query_scalar(
        "INSERT INTO org_units (tenant_id, name_ar, name_en) VALUES ($1, 'المستودع', 'Warehouse') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let mut employees = Vec::new();
    for (code, in_unit) in codes {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
             family_name_en, nationality, gender, hire_date, legal_entity_id, org_unit_id) \
             VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2020-01-01', $3, $4) \
             RETURNING id",
        )
        .bind(t)
        .bind(*code)
        .bind(entity)
        .bind(in_unit.then_some(unit))
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        employees.push(id);
    }
    attendance::ensure_setup(&mut tx).await.unwrap();
    tx.commit().await.unwrap();
    let office = attendance::patterns::create(
        &module(db, Vec::new()),
        &caller(&owner),
        &RequestMeta::default(),
        &office_pattern(),
    )
    .await
    .unwrap();
    Company {
        tenant,
        owner,
        unit,
        office,
        employees,
    }
}

/// A FIXED pattern, Sunday to Thursday, 08:00–16:00.
fn office_pattern() -> WorkPatternInput {
    WorkPatternInput {
        name_ar: "مكتب".into(),
        name_en: "Office".into(),
        kind: PatternKind::Fixed,
        color: None,
        note: None,
        work_days: None,
        periods: Some(
            [7, 1, 2, 3, 4]
                .iter()
                .map(|d| PatternPeriodInput {
                    weekday: *d,
                    start_time: "08:00".into(),
                    end_time: "16:00".into(),
                    unpaid_break_minutes: None,
                })
                .collect(),
        ),
        ramadan_periods: None,
        late_grace_minutes: None,
        early_leave_grace_minutes: None,
        late_counts_from: None,
        check_in_opens_before: None,
        check_in_closes_after: None,
        check_out_closes_after: None,
        check_out_opens_before: None,
        flexible_start_minutes: None,
        missing_out_rule: None,
        open_mode: None,
        open_required_minutes: None,
        open_earliest: None,
        open_latest: None,
        ot_mode: None,
        ot_min_minutes: None,
        ot_needs_assignment: None,
        daily_cap_minutes: None,
        is_default: None,
        apply_from: None,
    }
}

/// A value of a test row: text, or a real date cell of Excel.
enum Value<'a> {
    Text(&'a str),
    Date(u32),
}

/// A workbook with the English headers (the template has the Arabic ones; both are understood).
fn workbook(rows: &[[Value<'_>; 3]]) -> Vec<u8> {
    let mut book = Workbook::new();
    let sheet = book.add_worksheet();
    let date_format = Format::new().set_num_format("yyyy-mm-dd");
    for (col, header) in ["Employee", "Date", "Pattern"].iter().enumerate() {
        sheet.write_string(0, col as u16, *header).unwrap();
    }
    for (line, row) in rows.iter().enumerate() {
        let line = line as u32 + 1;
        for (col, value) in row.iter().enumerate() {
            match value {
                Value::Text(text) => {
                    sheet.write_string(line, col as u16, *text).unwrap();
                }
                Value::Date(day) => {
                    let date = ExcelDateTime::from_ymd(2026, 12, *day as u8).unwrap();
                    sheet
                        .write_datetime_with_format(line, col as u16, &date, &date_format)
                        .unwrap();
                }
            }
        }
    }
    book.save_to_buffer().unwrap()
}

fn problems(result: &RosterImportResult, row: i64) -> Vec<String> {
    result
        .rows
        .iter()
        .find(|r| r.row == row)
        .unwrap()
        .problems
        .iter()
        .map(|p| format!("{}:{}", p.field, p.code))
        .collect()
}

/// The data rows of a downloaded workbook's first sheet, as text.
fn read_back(bytes: &[u8]) -> Vec<Vec<String>> {
    let mut book: Xlsx<_> = Xlsx::new(Cursor::new(bytes.to_vec())).unwrap();
    let range = book.worksheet_range_at(0).unwrap().unwrap();
    range
        .rows()
        .map(|row| {
            row.iter()
                .map(|cell| match cell {
                    Data::Empty => String::new(),
                    other => other.to_string(),
                })
                .collect()
        })
        .collect()
}

async fn count(db: &TestDb, tenant: &TenantContext, status: &str) -> i64 {
    let mut tx = db.app_user().begin_tenant(tenant).await.unwrap();
    let n: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM time_shift_assignments WHERE tenant_id = $1 AND status::text = $2",
    )
    .bind(tenant.tenant_id.as_uuid())
    .bind(status)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    n
}

fn detail(error: &AppError) -> (ErrorCode, String) {
    let first = error.details.first().unwrap();
    (error.code, format!("{}:{}", first.field, first.code))
}

#[tokio::test]
async fn a_mixed_file_drafts_the_good_rows_and_returns_the_bad_ones() {
    let db = TestDb::create().await;
    let w = company(&db, &[("A1", true), ("B1", true), ("C1", false)]).await;
    let (a, b, c) = (w.employees[0], w.employees[1], w.employees[2]);
    // A1 is on approved leave on the 15th: the conflict check must see the imported shift.
    let leave = vec![LeaveSpan {
        employee_id: a,
        start: ymd(15),
        end: ymd(15),
        leave_type_code: "annual".into(),
        half: None,
    }];
    let module = module(&db, leave);
    let owner = caller(&w.owner);
    let meta = RequestMeta::default();
    let code = w.office.code.as_str();
    let file = workbook(&[
        [
            Value::Text("A1"),
            Value::Text("2026-12-15"),
            Value::Text(code),
        ],
        [Value::Text("B1"), Value::Date(16), Value::Text("office")],
        [
            Value::Text("C1"),
            Value::Text("2026-12-17"),
            Value::Text("راحة"),
        ],
        [
            Value::Text("ZZ9"),
            Value::Text("2026-12-15"),
            Value::Text(code),
        ],
        [
            Value::Text("A1"),
            Value::Text("2026-12-10"),
            Value::Text(code),
        ],
    ]);

    let result = attendance::roster_import::import(&module, &owner, &meta, file.clone())
        .await
        .unwrap();
    assert_eq!(
        (result.drafted, result.rejected, result.replaced),
        (3, 2, 0)
    );
    let statuses: Vec<_> = result.rows.iter().map(|r| (r.row, r.status)).collect();
    assert_eq!(
        statuses,
        vec![
            (2, RosterImportRowStatus::Drafted),
            (3, RosterImportRowStatus::Drafted),
            (4, RosterImportRowStatus::Drafted),
            (5, RosterImportRowStatus::Rejected),
            (6, RosterImportRowStatus::Rejected),
        ]
    );
    assert_eq!(problems(&result, 5), vec!["employee_code:NOT_FOUND"]);
    assert_eq!(problems(&result, 6), vec!["date:PAST_DATE"]);
    let rest = result.rows.iter().find(|r| r.row == 4).unwrap();
    assert!(rest.rest_day && rest.shift_id.is_none());
    assert_eq!(
        result.rows[1].shift_id,
        Some(w.office.id),
        "a name finds its pattern"
    );

    // Drafts only: nothing is published, and the publish preview with its conflict check sees them.
    assert_eq!(count(&db, &w.tenant, "PUBLISHED").await, 0);
    assert_eq!(count(&db, &w.tenant, "DRAFT").await, 3);
    let scope = RosterScopeInput {
        from: CivilDate::from_naive(ymd(13)),
        to: CivilDate::from_naive(ymd(19)),
        legal_entity_id: None,
        org_unit_id: None,
        shift_id: None,
        employee_ids: None,
        work_location_id: None,
        unassigned: None,
    };
    let preview = attendance::roster::preview(&module, &owner, &scope)
        .await
        .unwrap();
    let mut drafted: Vec<Uuid> = preview
        .changes
        .iter()
        .filter_map(|ch| ch.employee_id)
        .collect();
    drafted.sort();
    let mut expected = vec![a, b, c];
    expected.sort();
    assert_eq!(drafted, expected);
    assert!(preview.conflicts.iter().any(|conflict| {
        conflict.employee_id == a
            && conflict.date == CivilDate::from_naive(ymd(15))
            && conflict.code == RosterConflictCode::ShiftOnLeave
    }));

    // The rejected rows as a file: as typed, with the reason as the last column.
    let rejected = attendance::roster_import::rejected(&module, &owner, file.clone())
        .await
        .unwrap();
    assert!(rejected.file_name.ends_with(".xlsx"));
    let rows = read_back(&rejected.bytes);
    assert_eq!(rows.len(), 3, "the headers and two rows");
    assert_eq!(rows[0].len(), 4);
    assert_eq!(rows[0][3], "سبب الرفض");
    assert_eq!(rows[1][0], "ZZ9");
    assert_eq!(rows[2][1], "2026-12-10");
    assert!(rows[1][3].contains("لا يوجد موظف"));
    assert!(rows[2][3].contains("مضى"));

    // The same file again: its own one-day drafts are replaced, not doubled.
    let again = attendance::roster_import::import(&module, &owner, &meta, file)
        .await
        .unwrap();
    assert_eq!((again.drafted, again.rejected, again.replaced), (3, 2, 3));
    assert_eq!(count(&db, &w.tenant, "DRAFT").await, 3);

    // Repeated in the file, an unknown pattern, and a draft of several days that covers the date.
    attendance::roster::create_changes(
        &module,
        &owner,
        &meta,
        &attendance::roster::RosterChangeInput {
            employee_ids: Some(vec![c]),
            org_unit_id: None,
            kind: attendance::book::AssignmentKind::Temporary,
            shift_id: Some(w.office.id),
            custom_periods: None,
            rest_day: None,
            from: CivilDate::from_naive(ymd(20)),
            to: Some(CivilDate::from_naive(ymd(22))),
            weekdays: None,
            note: None,
            replace_overlaps: None,
            change_reason: None,
            work_location_id: None,
        },
    )
    .await
    .unwrap();
    let file = workbook(&[
        [
            Value::Text("B1"),
            Value::Text("2026-12-21"),
            Value::Text(code),
        ],
        [
            Value::Text("B1"),
            Value::Text("2026-12-21"),
            Value::Text(code),
        ],
        [
            Value::Text("B1"),
            Value::Text("2026-12-22"),
            Value::Text("Night"),
        ],
        [
            Value::Text("C1"),
            Value::Text("2026-12-21"),
            Value::Text(code),
        ],
        [
            Value::Text("C1"),
            Value::Text("2028-01-01"),
            Value::Text(code),
        ],
    ]);
    let result = attendance::roster_import::import(&module, &owner, &meta, file)
        .await
        .unwrap();
    assert_eq!((result.drafted, result.rejected), (1, 4));
    assert_eq!(problems(&result, 3), vec!["row:REPEATED_IN_FILE"]);
    assert_eq!(problems(&result, 4), vec!["pattern:NOT_FOUND"]);
    assert_eq!(problems(&result, 5), vec!["row:DRAFT_EXISTS"]);
    assert_eq!(problems(&result, 6), vec!["date:OUT_OF_RANGE"]);
    db.drop_database().await;
}

/// `bytes` with one more part.
fn with_part(bytes: &[u8], name: &str, content: &[u8]) -> Vec<u8> {
    let mut source = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut target = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    for index in 0..source.len() {
        let mut part = source.by_index(index).unwrap();
        let part_name = part.name().unwrap().into_owned();
        let mut data = Vec::new();
        part.read_to_end(&mut data).unwrap();
        target.start_file(part_name, options).unwrap();
        target.write_all(&data).unwrap();
    }
    target.start_file(name, options).unwrap();
    target.write_all(content).unwrap();
    target.finish().unwrap().into_inner()
}

#[tokio::test]
async fn a_wrong_type_or_a_macro_is_refused_and_nothing_is_written() {
    let db = TestDb::create().await;
    let w = company(&db, &[("A1", true)]).await;
    let module = module(&db, Vec::new());
    let owner = caller(&w.owner);
    let meta = RequestMeta::default();
    let good = workbook(&[[
        Value::Text("A1"),
        Value::Text("2026-12-15"),
        Value::Text(w.office.code.as_str()),
    ]]);
    let macro_book = with_part(&good, "xl/vbaProject.bin", b"\xD0\xCF\x11\xE0 not run");
    let refused = [
        (
            b"employee,date,pattern\nA1,2026-12-15,X\n".to_vec(),
            (ErrorCode::UnsupportedMediaType, "file:NOT_XLSX"),
        ),
        (
            b"%PDF-1.7\n".to_vec(),
            (ErrorCode::UnsupportedMediaType, "file:NOT_XLSX"),
        ),
        (
            macro_book,
            (ErrorCode::UnsupportedMediaType, "file:MACROS_NOT_ALLOWED"),
        ),
        (Vec::new(), (ErrorCode::ValidationFailed, "file:EMPTY_FILE")),
        (
            vec![b'P'; attendance::roster_import::max_file() + 1],
            (ErrorCode::PayloadTooLarge, "file:TOO_LARGE"),
        ),
    ];
    for (bytes, (code, what)) in refused {
        let error = attendance::roster_import::import(&module, &owner, &meta, bytes.clone())
            .await
            .unwrap_err();
        assert_eq!(detail(&error), (code, what.to_owned()));
        let error = attendance::roster_import::rejected(&module, &owner, bytes)
            .await
            .unwrap_err();
        assert_eq!(detail(&error), (code, what.to_owned()));
    }
    assert_eq!(count(&db, &w.tenant, "DRAFT").await, 0);

    // The template itself passes the gate: it is a plain workbook with the three columns.
    let template = attendance::roster_import::template(&module, &owner)
        .await
        .unwrap();
    let rows = read_back(&template.bytes);
    assert_eq!(rows.len(), 1, "headers only");
    assert_eq!(rows[0].len(), 3);
    let error = attendance::roster_import::import(&module, &owner, &meta, template.bytes)
        .await
        .unwrap_err();
    assert_eq!(
        detail(&error),
        (ErrorCode::ValidationFailed, "file:EMPTY_FILE".to_owned())
    );
    db.drop_database().await;
}

#[tokio::test]
async fn an_employee_out_of_reach_is_rejected_like_an_unknown_one() {
    let db = TestDb::create().await;
    let w = company(&db, &[("A1", true), ("C1", false)]).await;
    let module = module(&db, Vec::new());
    let meta = RequestMeta::default();
    let code = w.office.code.as_str();
    let of_unit = member(
        db.migrator(),
        db.app_user(),
        w.tenant,
        &[("hr_officer", DataScope::OrgUnit(w.unit))],
    )
    .await;
    let file = workbook(&[
        [
            Value::Text("A1"),
            Value::Text("2026-12-15"),
            Value::Text(code),
        ],
        [
            Value::Text("C1"),
            Value::Text("2026-12-15"),
            Value::Text(code),
        ],
        [
            Value::Text("NO1"),
            Value::Text("2026-12-15"),
            Value::Text(code),
        ],
    ]);
    let result = attendance::roster_import::import(&module, &caller(&of_unit), &meta, file.clone())
        .await
        .unwrap();
    assert_eq!((result.drafted, result.rejected), (1, 2));
    assert_eq!(result.rows[0].employee_id, Some(w.employees[0]));
    assert_eq!(problems(&result, 3), problems(&result, 4));
    assert_eq!(problems(&result, 3), vec!["employee_code:NOT_FOUND"]);
    assert_eq!(result.rows[1].employee_id, None);

    // No right to change the roster: 403 before the file is read, and nothing is written.
    let staff = member_with_role(
        db.migrator(),
        db.app_user(),
        w.tenant,
        DefaultRole::Employee,
    )
    .await;
    let error = attendance::roster_import::begin(&module, &caller(&staff))
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    for error in [
        attendance::roster_import::import(&module, &caller(&staff), &meta, file.clone())
            .await
            .unwrap_err(),
        attendance::roster_import::rejected(&module, &caller(&staff), file)
            .await
            .unwrap_err(),
        attendance::roster_import::template(&module, &caller(&staff))
            .await
            .unwrap_err(),
    ] {
        assert_eq!(error.code, ErrorCode::Forbidden);
    }
    assert_eq!(count(&db, &w.tenant, "DRAFT").await, 1);
    db.drop_database().await;
}

#[tokio::test]
async fn another_companys_employees_and_patterns_are_not_found() {
    let db = TestDb::create().await;
    let ours = company(&db, &[("A1", true)]).await;
    let theirs = company(&db, &[("X1", true)]).await;
    let module = module(&db, Vec::new());
    let meta = RequestMeta::default();

    // Their employee and their pattern code, from our side.
    let file = workbook(&[
        [
            Value::Text("X1"),
            Value::Text("2026-12-15"),
            Value::Text(ours.office.code.as_str()),
        ],
        [
            Value::Text("A1"),
            Value::Text("2026-12-15"),
            Value::Text(theirs.office.id.to_string().as_str()),
        ],
    ]);
    let result = attendance::roster_import::import(&module, &caller(&ours.owner), &meta, file)
        .await
        .unwrap();
    assert_eq!((result.drafted, result.rejected), (0, 2));
    assert_eq!(problems(&result, 2), vec!["employee_code:NOT_FOUND"]);
    assert_eq!(problems(&result, 3), vec!["pattern:NOT_FOUND"]);

    // Our employee from their side (both companies have a pattern named Office); and our draft is not
    // replaced by their upload.
    let file = workbook(&[[
        Value::Text("A1"),
        Value::Text("2026-12-16"),
        Value::Text("Office"),
    ]]);
    let mine =
        attendance::roster_import::import(&module, &caller(&ours.owner), &meta, file.clone())
            .await
            .unwrap();
    assert_eq!(mine.drafted, 1);
    let result = attendance::roster_import::import(&module, &caller(&theirs.owner), &meta, file)
        .await
        .unwrap();
    assert_eq!((result.drafted, result.rejected), (0, 1));
    assert_eq!(problems(&result, 2), vec!["employee_code:NOT_FOUND"]);
    assert_eq!(count(&db, &ours.tenant, "DRAFT").await, 1);
    assert_eq!(count(&db, &theirs.tenant, "DRAFT").await, 0);
    db.drop_database().await;
}
