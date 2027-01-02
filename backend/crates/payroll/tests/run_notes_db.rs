//! T-0280 S5 against a real PostgreSQL: the notes of the payroll team on a person in a run, who reads and who writes them, and
//! what becomes of them. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod group_world;

use access::testing::{member_with_role, tenant_with_roles};
use access::{DefaultRole, Principal};
use group_world::{World, caller, forbidden, locked, member, meta, refused, world};
use kernel::{AppError, ErrorCode};
use payroll::group_rights::{GroupRight, GroupRole};
use payroll::month_order::PayrollRunSkipInput;
use payroll::payslip_pdf::PayslipLanguage;
use payroll::run_note_files;
use payroll::run_notes::{
    self, NotePlace, PayrollRunNote, PayrollRunNoteInput, PayrollRunNoteList, PayrollRunNotePatch,
};
use uuid::Uuid;

const TEXT: &str = "Synthetic note: check the amount";

fn place(w: &World, run: Uuid, person: usize) -> NotePlace {
    NotePlace {
        run_id: run,
        employee_id: w.people[person],
    }
}

async fn read(w: &World, who: &Principal, at: NotePlace) -> Result<PayrollRunNoteList, AppError> {
    run_notes::list(&w.module, &caller(who), at).await
}

async fn write(
    w: &World,
    who: &Principal,
    at: NotePlace,
    text: &str,
) -> Result<PayrollRunNote, AppError> {
    let input = PayrollRunNoteInput { text: text.into() };
    run_notes::create(&w.module, &caller(who), &meta(), at, &input).await
}

async fn change(
    w: &World,
    who: &Principal,
    at: NotePlace,
    note: &PayrollRunNote,
    text: &str,
) -> Result<PayrollRunNote, AppError> {
    let patch = PayrollRunNotePatch {
        expected_version: note.version,
        text: text.into(),
    };
    run_notes::update(&w.module, &caller(who), &meta(), at, note.id, &patch).await
}

async fn delete(
    w: &World,
    who: &Principal,
    at: NotePlace,
    note: &PayrollRunNote,
) -> Result<(), AppError> {
    run_notes::delete(&w.module, &caller(who), &meta(), at, note.id, note.version).await
}

/// The note count of each person in the table, in the order of `people`.
async fn counts(w: &World, run: Uuid) -> Vec<i64> {
    let columns = payroll::columns::run_columns(&w.module, &caller(&w.hr), run)
        .await
        .unwrap();
    columns.rows.iter().map(|row| row.note_count).collect()
}

async fn stored(w: &World) -> i64 {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query_scalar("SELECT count(*) FROM payroll_run_notes")
        .fetch_one(&mut *tx)
        .await
        .unwrap()
}

async fn group_member(w: &World, group: Uuid, role: GroupRole) -> Principal {
    let who = member(w, DefaultRole::Manager).await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO payroll_pay_group_managers (tenant_id, pay_group_id, membership_id, role, created_by_membership_id) \
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(group)
    .bind(who.membership_id)
    .bind(role.as_db())
    .bind(w.owner.membership_id)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    who
}

/// What the audit log says about the files of the notes, the first one first.
async fn files(w: &World) -> Vec<serde_json::Value> {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query_scalar(
        "SELECT after_data FROM audit_events WHERE tenant_id = $1 AND action = 'payroll.run.download_notes' \
         ORDER BY occurred_at, id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .fetch_all(&mut *tx)
    .await
    .unwrap()
}

/// The English workbook of the notes, row by row.
fn sheet(bytes: Vec<u8>) -> Vec<Vec<String>> {
    use calamine::Reader;
    let mut book: calamine::Xlsx<_> = calamine::Xlsx::new(std::io::Cursor::new(bytes)).unwrap();
    book.worksheet_range("Notes")
        .unwrap()
        .rows()
        .map(|row| row.iter().map(ToString::to_string).collect())
        .collect()
}

/// The two files: who reads the run, every note once by employee, as text, and audited without it.
#[tokio::test]
async fn the_notes_are_taken_as_excel_and_pdf_by_who_reads_the_run() {
    let w = world().await;
    w.link(w.people[2], &w.hr).await;
    let group = w.default_group().await;
    let run = w.open(group, "2027-01").await;
    let by = caller(&w.hr);
    let (module, meta) = (&w.module, meta());
    // Before the first calculation and without a note: a file that says so.
    let empty = run_note_files::xlsx(module, &by, &meta, run, PayslipLanguage::En)
        .await
        .unwrap();
    assert_eq!(empty.file_name, "payroll-notes-2027-01.xlsx");
    // HR has an employee record, and is told the same with or without notes on him.
    assert_eq!(
        sheet(empty.bytes)[0][0],
        "Payroll run notes · January 2027 · Synthetic Main · no notes · Notes about you, if any, are not in this file."
    );
    let first = write(&w, &w.hr, place(&w, run, 0), "=1+1").await.unwrap();
    change(&w, &w.owner, place(&w, run, 0), &first, "=1+2")
        .await
        .unwrap();
    write(&w, &w.hr, place(&w, run, 0), "Second\nline")
        .await
        .unwrap();
    write(&w, &w.owner, place(&w, run, 1), TEXT).await.unwrap();

    let viewer = group_member(&w, group, GroupRole::RunViewer).await;
    let file = run_note_files::xlsx(module, &caller(&viewer), &meta, run, PayslipLanguage::En)
        .await
        .unwrap();
    let rows = sheet(file.bytes);
    assert_eq!(
        rows[0][0],
        "Payroll run notes · January 2027 · Synthetic Main · notes: 3, employees: 2"
    );
    assert_eq!(rows[1][..3], ["Employee number", "Employee", "Note"]);
    let texts: Vec<(&str, &str)> = rows[2..]
        .iter()
        .map(|row| (row[0].as_str(), row[2].as_str()))
        .collect();
    assert_eq!(
        texts,
        [("E1", "=1+2"), ("E1", "Second\nline"), ("E2", TEXT)]
    );
    assert_eq!(rows[2][3], "Synthetic Employee");
    // The owner has no employee record (q1023-2); only the first note was changed.
    let nobody = "User without an employee file";
    assert!(rows[2][5].starts_with(&format!("{nobody} · ")));
    assert!(rows[3][5].is_empty());
    assert_eq!(rows[4][3], nobody);

    for language in [PayslipLanguage::Ar, PayslipLanguage::En] {
        let pdf = run_note_files::pdf(module, &by, &meta, run, language)
            .await
            .unwrap();
        assert!(pdf.bytes.starts_with(b"%PDF"));
    }
    let audited = files(&w).await;
    assert_eq!(audited.len(), 4);
    assert_eq!(
        audited[3],
        serde_json::json!({ "format": "PDF", "language": "EN", "employee_count": 2, "note_count": 3 })
    );

    let outsider = member(&w, DefaultRole::Manager).await;
    let answer =
        run_note_files::xlsx(module, &caller(&outsider), &meta, run, PayslipLanguage::Ar).await;
    forbidden(answer, "no right and no role in the group");
    let (migrator, app) = (w.db.migrator(), w.db.app_user());
    let other = tenant_with_roles(migrator, app, &group_world::REGISTRY).await;
    let stranger = member_with_role(migrator, app, other, DefaultRole::HrAdmin).await;
    let answer =
        run_note_files::pdf(module, &caller(&stranger), &meta, run, PayslipLanguage::Ar).await;
    assert_eq!(answer.unwrap_err().code, ErrorCode::NotFound);
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_note_says_who_wrote_it_and_who_changed_it_and_stays_out_of_payslips_and_audit() {
    let w = world().await;
    w.link(w.people[2], &w.hr).await;
    let run = w.open(w.default_group().await, "2027-01").await;
    // Before the first calculation too.
    let (first, second) = (place(&w, run, 0), place(&w, run, 1));
    let note = write(&w, &w.hr, first, &format!("  {TEXT}\r\nline 2 "))
        .await
        .unwrap();
    assert_eq!(note.text, format!("{TEXT}\nline 2"));
    assert_eq!(note.created_by.as_ref().unwrap().id, w.people[2]);
    assert_eq!((&note.updated_by, &note.updated_at), (&None, &None));
    assert!(note.may_change);
    w.calculate(run).await;
    let newer = write(&w, &w.owner, first, "Second").await.unwrap();
    assert_eq!(newer.created_by, None, "the owner has no employee record");
    write(&w, &w.hr, second, "Other person").await.unwrap();
    assert_eq!(counts(&w, run).await, [2, 1, 0]);

    let list = read(&w, &w.hr, first).await.unwrap();
    assert!(list.may_add);
    let ids: Vec<Uuid> = list.items.iter().map(|note| note.id).collect();
    assert_eq!(ids, [newer.id, note.id], "newest first");
    assert!(
        read(&w, &w.owner, place(&w, run, 2))
            .await
            .unwrap()
            .items
            .is_empty()
    );

    // Somebody else's note too; the same text again changes nothing; a stale version is refused.
    let changed = change(&w, &w.hr, first, &newer, "Changed").await.unwrap();
    assert_eq!(changed.text, "Changed");
    assert_eq!(changed.created_at, newer.created_at);
    assert!(changed.updated_at.is_some() && changed.updated_by.is_some());
    let again = change(&w, &w.owner, first, &changed, " Changed ")
        .await
        .unwrap();
    assert_eq!(again, changed);
    let stale = change(&w, &w.hr, first, &newer, "Late").await;
    refused(
        stale,
        ErrorCode::Conflict,
        "expected_version",
        "STALE_VERSION",
    );
    let stale = delete(&w, &w.hr, first, &newer).await;
    refused(
        stale,
        ErrorCode::Conflict,
        "expected_version",
        "STALE_VERSION",
    );
    let empty = write(&w, &w.hr, first, " \n ").await;
    refused(empty, ErrorCode::ValidationFailed, "text", "REQUIRED");

    // A note is of its person and run only, and somebody unknown has none.
    for error in [
        change(&w, &w.hr, second, &changed, "x").await.unwrap_err(),
        delete(&w, &w.hr, second, &changed).await.unwrap_err(),
        read(&w, &w.hr, place(&w, Uuid::now_v7(), 0))
            .await
            .unwrap_err(),
    ] {
        assert_eq!(error.code, ErrorCode::NotFound);
    }
    let nobody = NotePlace {
        run_id: run,
        employee_id: Uuid::now_v7(),
    };
    assert_eq!(
        read(&w, &w.hr, nobody).await.unwrap_err().code,
        ErrorCode::NotFound
    );
    assert_eq!(
        write(&w, &w.hr, nobody, TEXT).await.unwrap_err().code,
        ErrorCode::NotFound
    );

    delete(&w, &w.hr, first, &changed).await.unwrap();
    assert_eq!(counts(&w, run).await, [1, 1, 0]);

    // A calculation keeps the notes; no payslip and no audit row has a word of them.
    w.calculate(run).await;
    assert_eq!(counts(&w, run).await, [1, 1, 0]);
    let slip = payroll::payslips::get(&w.module, &caller(&w.hr), run, w.people[0])
        .await
        .unwrap();
    assert!(
        !serde_json::to_string(&slip)
            .unwrap()
            .contains("Synthetic note")
    );
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT action, concat(before_data, after_data) FROM audit_events \
         WHERE action LIKE 'payroll.run_note.%' ORDER BY occurred_at, id",
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    drop(tx);
    let actions: Vec<&str> = rows
        .iter()
        .map(|(action, _)| action.trim_start_matches("payroll.run_note."))
        .collect();
    assert_eq!(actions, ["create", "create", "create", "update", "delete"]);
    for (action, data) in &rows {
        assert!(data.contains(&run.to_string()), "{action}");
        for text in ["Synthetic", "Second", "Changed", "Other"] {
            assert!(!data.contains(text), "{action}");
        }
    }
    w.db.drop_database().await;
}

#[tokio::test]
async fn who_reads_the_run_reads_them_and_who_edits_amounts_writes_them() {
    let w = world().await;
    let group = w.default_group().await;
    let other_group = group_world::group(&w, "مجموعة أخرى").await;
    let run = w.open(group, "2027-01").await;
    w.calculate(run).await;
    let at = place(&w, run, 0);
    let note = write(&w, &w.hr, at, TEXT).await.unwrap();
    for role in GroupRole::ALL {
        let who = group_member(&w, group, role).await;
        let list = read(&w, &who, at).await.unwrap();
        let writes = role.gives(GroupRight::EditAmounts);
        assert_eq!(list.items.len(), 1);
        assert_eq!((list.may_add, list.items[0].may_change), (writes, writes));
        if writes {
            let own = write(&w, &who, at, "Synthetic").await.unwrap();
            let own = change(&w, &who, at, &own, "Synthetic 2").await.unwrap();
            delete(&w, &who, at, &own).await.unwrap();
        } else {
            forbidden(write(&w, &who, at, TEXT).await, role.as_db());
            forbidden(change(&w, &who, at, &note, "x").await, role.as_db());
            forbidden(delete(&w, &who, at, &note).await, role.as_db());
        }
        let elsewhere = group_member(&w, other_group, role).await;
        forbidden(read(&w, &elsewhere, at).await, "another group");
        forbidden(write(&w, &elsewhere, at, TEXT).await, "another group");
    }
    // The person himself, with no right on payroll.
    let himself = member(&w, DefaultRole::Employee).await;
    w.link(w.people[0], &himself).await;
    forbidden(read(&w, &himself, at).await, "the employee");
    forbidden(write(&w, &himself, at, TEXT).await, "the employee");

    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &group_world::REGISTRY).await;
    let stranger =
        member_with_role(w.db.migrator(), w.db.app_user(), other, DefaultRole::Owner).await;
    for error in [
        read(&w, &stranger, at).await.unwrap_err(),
        write(&w, &stranger, at, TEXT).await.unwrap_err(),
        change(&w, &stranger, at, &note, "x").await.unwrap_err(),
        delete(&w, &stranger, at, &note).await.unwrap_err(),
    ] {
        assert_eq!(error.code, ErrorCode::NotFound);
    }
    assert_eq!(read(&w, &w.hr, at).await.unwrap().items, [note]);
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_sent_or_locked_run_keeps_its_notes_as_they_are() {
    let w = world().await;
    let run = w.open(w.default_group().await, "2027-01").await;
    let at = place(&w, run, 0);
    let note = write(&w, &w.hr, at, TEXT).await.unwrap();
    w.calculate(run).await;
    let closed = async || {
        let list = read(&w, &w.hr, at).await.unwrap();
        assert_eq!(list.items.len(), 1);
        assert!(!list.may_add && !list.items[0].may_change);
        for answer in [
            write(&w, &w.hr, at, TEXT).await.map(|_| ()),
            change(&w, &w.hr, at, &note, "x").await.map(|_| ()),
            delete(&w, &w.hr, at, &note).await,
        ] {
            refused(answer, ErrorCode::Conflict, "status", "RUN_NOT_OPEN");
        }
        assert_eq!(counts(&w, run).await, [1, 0, 0]);
    };
    payroll::runs::review(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
    closed().await;
    w.db.drop_database().await;

    let w = world().await;
    let run = w.open(w.default_group().await, "2027-01").await;
    let at = place(&w, run, 0);
    write(&w, &w.hr, at, TEXT).await.unwrap();
    locked(&w, run).await;
    let list = read(&w, &w.hr, at).await.unwrap();
    assert_eq!((list.items.len(), list.may_add), (1, false));
    let late = write(&w, &w.hr, at, TEXT).await;
    refused(late, ErrorCode::Conflict, "status", "RUN_NOT_OPEN");
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_deleted_or_skipped_run_takes_its_notes_with_it() {
    let w = world().await;
    let group = w.default_group().await;
    let run = w.open(group, "2027-01").await;
    w.calculate(run).await;
    write(&w, &w.hr, place(&w, run, 0), TEXT).await.unwrap();
    assert_eq!(stored(&w).await, 1);
    payroll::run_delete::delete(&w.module, &caller(&w.hr), &meta(), run)
        .await
        .unwrap();
    assert_eq!(stored(&w).await, 0);
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let removed: Option<i64> = sqlx::query_scalar(
        "SELECT (before_data ->> 'notes_removed')::bigint FROM audit_events \
         WHERE entity_id = $1 AND action = 'payroll.run.delete'",
    )
    .bind(run)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    drop(tx);
    assert_eq!(removed, Some(1));

    let run = w.open(group, "2027-01").await;
    w.calculate(run).await;
    write(&w, &w.hr, place(&w, run, 0), TEXT).await.unwrap();
    let input = PayrollRunSkipInput {
        reason: "synthetic: paid elsewhere".into(),
        wages_paid_outside: true,
    };
    payroll::month_order::skip(&w.module, &caller(&w.hr), &meta(), run, &input)
        .await
        .unwrap();
    assert_eq!(stored(&w).await, 0);
    w.db.drop_database().await;
}

/// q1022-1: whatever his right, nobody reads, writes or counts the notes on himself, or gets them in a file.
#[tokio::test]
async fn nobody_reaches_the_notes_on_himself() {
    let w = world().await;
    let group = w.default_group().await;
    let run = w.open(group, "2027-01").await;
    w.calculate(run).await;
    w.link(w.people[0], &w.hr).await;
    let admin = group_member(&w, group, GroupRole::PayrollAdmin).await;
    w.link(w.people[1], &admin).await;
    for (who, person, seen) in [(&w.hr, 0, [0, 1, 0]), (&admin, 1, [1, 0, 0])] {
        let at = place(&w, run, person);
        let note = write(&w, &w.owner, at, TEXT).await.unwrap();
        if person == 0 {
            write(&w, &w.owner, place(&w, run, 1), TEXT).await.unwrap();
        } else {
            let others = place(&w, run, 0);
            assert_eq!(read(&w, who, others).await.unwrap().items.len(), 1);
        }
        for answer in [
            read(&w, who, at).await.map(|_| ()),
            write(&w, who, at, TEXT).await.map(|_| ()),
            change(&w, who, at, &note, "x").await.map(|_| ()),
            delete(&w, who, at, &note).await,
        ] {
            refused(answer, ErrorCode::Forbidden, "employee_id", "OWN_PAYSLIP");
        }
        let columns = payroll::columns::run_columns(&w.module, &caller(who), run)
            .await
            .unwrap();
        let counted: Vec<i64> = columns.rows.iter().map(|row| row.note_count).collect();
        assert_eq!(counted, seen);
    }
    assert_eq!(stored(&w).await, 3);
    // One note on HR (E1), two on the admin (E2): each gets the other's only, in both files.
    let meta = meta();
    for (who, theirs) in [(&w.hr, &["E2", "E2"][..]), (&admin, &["E1"][..])] {
        let by = caller(who);
        let file = run_note_files::xlsx(&w.module, &by, &meta, run, PayslipLanguage::En)
            .await
            .unwrap();
        let rows = sheet(file.bytes);
        assert!(rows[0][0].ends_with("· Notes about you, if any, are not in this file."));
        let codes: Vec<&str> = rows[2..].iter().map(|row| row[0].as_str()).collect();
        assert_eq!(codes, theirs);
        run_note_files::pdf(&w.module, &by, &meta, run, PayslipLanguage::Ar)
            .await
            .unwrap();
    }
    let counted: Vec<_> = files(&w)
        .await
        .iter()
        .map(|one| (one["format"].clone(), one["note_count"].clone()))
        .collect();
    let expected = [("XLSX", 2), ("PDF", 2), ("XLSX", 1), ("PDF", 1)];
    assert_eq!(
        counted,
        expected.map(|(format, n)| (format.into(), n.into()))
    );
    w.db.drop_database().await;
}
