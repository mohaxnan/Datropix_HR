//! T-0111 F3: the files of a one-off entry, with the real `files` service, the real owner
//! ([`payroll::entry_files::EntryFiles`]) and a real PostgreSQL; the object store is in memory. Who
//! may attach, open and remove, until when, and what a deleted entry leaves behind. Invented data
//! only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member, member_with_role, tenant_with_roles};
use access::{Caller, DataScope, DefaultRole, Principal, Registry, RoleAccess};
use audit::RequestMeta;
use chrono::{TimeZone, Utc};
use db::testing::TestDb;
use files::content::sha256_of;
use files::scan::{SAMPLE_PDF, harmless_test_marker};
use files::{Backend, FileRecord, FileStatus, Files, NewFileInput, Owners, Storage, StorageError};
use jobs::{JobOptions, Registry as JobRegistry, Worker, WorkerConfig};
use kernel::{AppError, ErrorCode, FakeClock, Money, TenantContext};
use payroll::Payroll;
use payroll::entry_files::{ENTRY_OWNER_TYPE, EntryFiles};
use payroll::runs::{
    EntryKind, PayrollRunInput, RunEntry, RunEntryInput, RunEntryUpdate, RunStatus,
};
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
    access::PERMISSIONS,
    tenancy::PERMISSIONS,
    approvals::PERMISSIONS,
    people::PERMISSIONS,
    leave::PERMISSIONS,
    attendance::PERMISSIONS,
    payroll::PERMISSIONS,
]);

struct World {
    db: TestDb,
    tenant: TenantContext,
    module: Payroll,
    files: Files,
    storage: Storage,
    keyring: Arc<Keyring>,
    /// Reads and changes runs.
    hr: Principal,
    /// Reads runs only.
    officer: Principal,
    /// The employee the entry is about: no right on runs.
    staff: Principal,
    /// The HR admin of another company.
    foreigner: Principal,
    employee: Uuid,
    run: Uuid,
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

fn reason(error: &AppError) -> (ErrorCode, &str) {
    let detail = error.details.first().map_or("", |d| d.code.as_str());
    (error.code, detail)
}

async fn world() -> World {
    let db = TestDb::create().await;
    let (pool, app) = (db.migrator(), db.app_user());
    let tenant = tenant_with_roles(pool, app, &REGISTRY).await;
    let other = tenant_with_roles(pool, app, &REGISTRY).await;
    // Approves the runs; without an owner a run cannot be sent.
    member_with_role(pool, app, tenant, DefaultRole::Owner).await;
    let hr = member_with_role(pool, app, tenant, DefaultRole::HrAdmin).await;
    let officer = member_with_role(pool, app, tenant, DefaultRole::HrOfficer).await;
    let staff = member(pool, app, tenant, &[("employee", DataScope::OwnSelf)]).await;
    let foreigner = member_with_role(pool, app, other, DefaultRole::HrAdmin).await;

    let mut tx = app.begin_tenant(&tenant).await.unwrap();
    let t = *tenant.tenant_id.as_uuid();
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'Synthetic') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    // The month is paid from live attendance: the confirmed sheet has its own tests (T-0149).
    sqlx::query(
        "INSERT INTO tenant_settings (tenant_id, key, value_type, value) \
         VALUES ($1, 'payroll.attendance_source', 'string', '\"LIVE\"')",
    )
    .bind(t)
    .execute(&mut *tx)
    .await
    .unwrap();
    let employee: Uuid = sqlx::query_scalar(
        "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
         family_name_en, nationality, gender, hire_date, legal_entity_id) \
         VALUES ($1, 'SYN01', 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2020-01-01', $2) \
         RETURNING id",
    )
    .bind(t)
    .bind(entity)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, weekly_hours, basic_salary, \
         housing_allowance, other_allowances) VALUES ($1, $2, 'INDEFINITE', DATE '2020-01-01', 40, 900000, 0, 0)",
    )
    .bind(t)
    .bind(employee)
    .execute(&mut *tx)
    .await
    .unwrap();
    people::directory::seed_user_link(&mut tx, employee, staff.membership_id)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let keyring = Arc::new(Keyring::new(Arc::new(LocalKek::for_tests(7))));
    let module = Payroll::new(
        app.clone(),
        Arc::new(FakeClock::new(
            Utc.with_ymd_and_hms(2026, 12, 11, 9, 0, 0).unwrap(),
        )),
        Arc::new(leave::calendar::LeaveCalendar),
        Some(keyring.clone()),
    );
    let storage = Storage::in_memory();
    let files = Files::new(
        app.clone(),
        Owners::none().with(Arc::new(EntryFiles)),
        Some(Backend {
            storage: storage.clone(),
            keyring: keyring.clone(),
        }),
    );
    let run = create_run(
        &module,
        &caller(&hr),
        &meta(),
        &PayrollRunInput {
            legal_entity_id: entity,
            month: "2026-11".into(),
        },
    )
    .await
    .unwrap()
    .id;
    World {
        tenant,
        module,
        files,
        storage,
        keyring,
        hr,
        officer,
        staff,
        foreigner,
        employee,
        run,
        db,
    }
}

fn declaration(entry_id: Uuid, bytes: &[u8]) -> NewFileInput {
    NewFileInput {
        owner_type: ENTRY_OWNER_TYPE.into(),
        owner_id: entry_id,
        file_name: "synthetic-fine.pdf".into(),
        content_type: "application/pdf".into(),
        size_bytes: i64::try_from(bytes.len()).unwrap(),
        sha256: sha256_of(bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect(),
    }
}

impl World {
    async fn entry(&self) -> RunEntry {
        payroll::runs::add_entry(
            &self.module,
            &caller(&self.hr),
            &meta(),
            self.run,
            &RunEntryInput {
                employee_id: self.employee,
                kind: EntryKind::Deduction,
                code: Some("TRAFFIC_FINE".into()),
                name_ar: None,
                name_en: None,
                amount: Some(Money::from_halalas(15_000)),
                overtime_minutes: None,
                days: None,
                note: None,
                idempotency_key: None,
                consent_on: None,
                reason: None,
                payment_way: None,
            },
        )
        .await
        .unwrap()
    }

    async fn register(&self, who: &Principal, entry_id: Uuid) -> Result<FileRecord, AppError> {
        self.files
            .register(&caller(who), &meta(), &declaration(entry_id, SAMPLE_PDF))
            .await
    }

    /// A checked file of the entry, sent by HR.
    async fn clean_file(&self, entry_id: Uuid) -> Uuid {
        let hr = caller(&self.hr);
        let id = self.register(&self.hr, entry_id).await.unwrap().id;
        let pending = self.files.begin_upload(&hr, id).await.unwrap();
        self.files
            .finish_upload(&hr, &meta(), pending, SAMPLE_PDF)
            .await
            .unwrap();
        self.run_jobs().await;
        assert_eq!(
            self.files.get(&hr, id).await.unwrap().status,
            FileStatus::Clean
        );
        id
    }

    /// The worker's side of the files module.
    async fn run_jobs(&self) {
        let mut registry = JobRegistry::new();
        let scan = files::jobs::ScanHandler {
            backend: Backend {
                storage: self.storage.clone(),
                keyring: self.keyring.clone(),
            },
            scanner: files::ScannerKind::Test.build(),
        };
        let sweep = files::jobs::SweepHandler {
            storage: self.storage.clone(),
        };
        registry
            .register_job(files::SCAN_JOB, scan, JobOptions::default())
            .unwrap();
        registry
            .register_job(files::SWEEP_JOB, sweep, JobOptions::default())
            .unwrap();
        let worker = Worker::new(
            self.db.app_worker().clone(),
            registry,
            WorkerConfig::new("entry-files-test"),
        )
        .unwrap();
        for _ in 0..30 {
            if worker.run_once().await.unwrap() == 0 {
                return;
            }
        }
        panic!("the queue did not drain");
    }

    /// Calculates the run and sends it for approval: it is no longer editable.
    async fn send_for_approval(&self) {
        let hr = caller(&self.hr);
        payroll::runs::calculate_run(&self.module, &hr, &meta(), self.run)
            .await
            .unwrap();
        let run = payroll::runs::review(&self.module, &hr, &meta(), self.run)
            .await
            .unwrap();
        assert_eq!(run.status, RunStatus::Reviewed);
    }

    async fn set_status(&self, statement: &'static str) {
        let mut tx = self.db.app_user().begin_tenant(&self.tenant).await.unwrap();
        sqlx::query(statement)
            .bind(self.tenant.tenant_id.as_uuid())
            .bind(self.run)
            .execute(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    async fn delete(&self, entry: &RunEntry) {
        payroll::runs::delete_entry(
            &self.module,
            &caller(&self.hr),
            &meta(),
            self.run,
            entry.id,
            entry.version,
        )
        .await
        .unwrap();
    }

    async fn listed_count(&self) -> i64 {
        self.listed_counts().await.0
    }

    /// (files that can be used, files that cannot) of the only entry.
    async fn listed_counts(&self) -> (i64, i64) {
        let list = payroll::runs::list_entries(&self.module, &caller(&self.officer), self.run)
            .await
            .unwrap();
        assert_eq!(list.items.len(), 1);
        (list.items[0].file_count, list.items[0].unusable_file_count)
    }

    /// (status, bytes deleted) of a file, whoever may see it.
    async fn row(&self, file_id: Uuid) -> (String, bool) {
        let mut tx = self.db.app_user().begin_tenant(&self.tenant).await.unwrap();
        sqlx::query_as(
            "SELECT status, purged_at IS NOT NULL FROM files WHERE tenant_id = $1 AND id = $2",
        )
        .bind(self.tenant.tenant_id.as_uuid())
        .bind(file_id)
        .fetch_one(&mut *tx)
        .await
        .unwrap()
    }

    async fn bytes_gone(&self, file_id: Uuid) -> bool {
        matches!(
            self.storage.get(self.tenant.tenant_id, file_id).await,
            Err(StorageError::NotFound)
        )
    }

    async fn token(&self, who: &Principal, file_id: Uuid) -> String {
        let link = self.files.create_link(&caller(who), file_id).await.unwrap();
        link.url.rsplit('/').next().unwrap().to_owned()
    }
}

#[tokio::test]
async fn the_rights_of_the_entry_are_the_rights_of_its_files() {
    let w = world().await;
    let entry = w.entry().await;
    assert_eq!(entry.file_count, 0);
    let file = w.clean_file(entry.id).await;

    // Who reads the run's entries opens the file and sees that it is there, but changes nothing.
    let officer = caller(&w.officer);
    let list = w.files.list(&officer, ENTRY_OWNER_TYPE, entry.id).await;
    assert_eq!(list.unwrap().items.len(), 1);
    assert_eq!(w.listed_count().await, 1);
    let history = payroll::history::pay_history(&w.module, &officer, w.employee, Some(2026))
        .await
        .unwrap();
    assert_eq!(history.months[0].entries[0].file_count, 1);
    // A corrected entry keeps its files, and its answer says so (T-0198).
    let change = RunEntryUpdate {
        expected_version: entry.version,
        amount: Some(Money::from_halalas(20_000)),
        ..RunEntryUpdate::default()
    };
    let hr = caller(&w.hr);
    for _ in 0..2 {
        let changed =
            payroll::runs::update_entry(&w.module, &hr, &meta(), w.run, entry.id, &change)
                .await
                .unwrap();
        assert_eq!((changed.version, changed.file_count), (2, 1));
    }
    assert_eq!(w.listed_count().await, 1);
    let token = w.token(&w.officer, file).await;
    let opened = w.files.open_link(&officer, &meta(), &token).await.unwrap();
    assert_eq!(opened.bytes, SAMPLE_PDF);
    let attach = w.register(&w.officer, entry.id).await.unwrap_err();
    assert_eq!(attach.code, ErrorCode::Forbidden);
    let remove = w.files.remove(&officer, &meta(), file).await.unwrap_err();
    assert_eq!(remove.code, ErrorCode::Forbidden);

    // The employee himself and the HR admin of another company learn nothing.
    for who in [&w.staff, &w.foreigner] {
        let as_who = caller(who);
        for error in [
            w.files
                .list(&as_who, ENTRY_OWNER_TYPE, entry.id)
                .await
                .unwrap_err(),
            w.register(who, entry.id).await.unwrap_err(),
            w.files.get(&as_who, file).await.unwrap_err(),
            w.files.create_link(&as_who, file).await.unwrap_err(),
            w.files.begin_upload(&as_who, file).await.unwrap_err(),
            w.files
                .open_link(&as_who, &meta(), &token)
                .await
                .unwrap_err(),
            w.files.remove(&as_who, &meta(), file).await.unwrap_err(),
            w.files
                .check_again(&as_who, &meta(), file)
                .await
                .unwrap_err(),
        ] {
            assert_eq!(error, AppError::not_found());
        }
    }

    // An entry that does not exist.
    let unknown = w.register(&w.hr, Uuid::now_v7()).await.unwrap_err();
    assert_eq!(unknown, AppError::not_found());

    // HR removes it: gone from the list at once.
    w.files.remove(&caller(&w.hr), &meta(), file).await.unwrap();
    assert_eq!(w.listed_count().await, 0);
}

/// A name that needs the employee's written consent asks for its paper until a file is on the entry.
#[tokio::test]
async fn the_paper_of_a_written_consent_is_a_file_of_the_entry() {
    use payroll::company_names::{CompanyEntryNamePatch, DeductionBasis, LegalGap};

    let w = world().await;
    let hr = caller(&w.hr);
    let input = RunEntryInput {
        employee_id: w.employee,
        kind: EntryKind::Deduction,
        code: None,
        name_ar: Some("عجز الصندوق".into()),
        name_en: None,
        amount: Some(Money::from_halalas(5_000)),
        overtime_minutes: None,
        days: None,
        note: None,
        idempotency_key: None,
        consent_on: None,
        reason: None,
        payment_way: None,
    };
    let entry = payroll::runs::add_entry(&w.module, &hr, &meta(), w.run, &input)
        .await
        .unwrap();
    let consent = CompanyEntryNamePatch {
        legal_basis: Some(Some(DeductionBasis::WrittenConsent)),
        ..CompanyEntryNamePatch::default()
    };
    payroll::company_names::update(&w.module, &hr, &meta(), &entry.code, &consent)
        .await
        .unwrap();
    let gaps = async || -> Vec<LegalGap> {
        let list = payroll::runs::list_entries(&w.module, &hr, w.run)
            .await
            .unwrap();
        list.legal_warnings.iter().map(|w| w.gap).collect()
    };
    assert_eq!(gaps().await, [LegalGap::ConsentFileMissing]);
    w.clean_file(entry.id).await;
    assert!(gaps().await.is_empty());
}

#[tokio::test]
async fn a_file_that_did_not_arrive_is_not_counted() {
    let w = world().await;
    let entry = w.entry().await;
    w.register(&w.hr, entry.id).await.unwrap();
    assert_eq!(w.listed_count().await, 0);
}

#[tokio::test]
async fn a_file_that_failed_the_check_is_not_counted_but_listed() {
    let w = world().await;
    let hr = caller(&w.hr);
    let entry = w.entry().await;
    let mut harmful = SAMPLE_PDF.to_vec();
    harmful.extend(harmless_test_marker().bytes());
    let mut unknown = SAMPLE_PDF.to_vec();
    unknown.push(b'\n');
    for bytes in [harmful.as_slice(), unknown.as_slice(), SAMPLE_PDF] {
        let file = w
            .files
            .register(&hr, &meta(), &declaration(entry.id, bytes))
            .await
            .unwrap();
        let pending = w.files.begin_upload(&hr, file.id).await.unwrap();
        w.files
            .finish_upload(&hr, &meta(), pending, bytes)
            .await
            .unwrap();
    }
    // Still being checked: each of them may become usable.
    assert_eq!(w.listed_counts().await, (3, 0));
    w.run_jobs().await;
    // T-0222: the two that nobody can open have their own number.
    assert_eq!(w.listed_counts().await, (1, 2));
    let history =
        payroll::history::pay_history(&w.module, &caller(&w.officer), w.employee, Some(2026))
            .await
            .unwrap();
    let stored = &history.months[0].entries[0];
    assert_eq!((stored.file_count, stored.unusable_file_count), (1, 2));
    let list = w.files.list(&hr, ENTRY_OWNER_TYPE, entry.id).await.unwrap();
    assert_eq!(list.items.len(), 3);
    for status in [
        FileStatus::Infected,
        FileStatus::ScanFailed,
        FileStatus::Clean,
    ] {
        assert!(
            list.items.iter().any(|file| file.status == status),
            "{status:?} is missing in the list"
        );
    }
    // Another check of the one nobody could judge: meanwhile it may become usable. The other stays out.
    for file in &list.items {
        let again = w.files.check_again(&hr, &meta(), file.id).await;
        assert_eq!(again.is_err(), file.status == FileStatus::Infected);
    }
    assert_eq!(w.listed_counts().await, (2, 1));
    w.run_jobs().await;
    assert_eq!(w.listed_counts().await, (1, 2));
}

#[tokio::test]
async fn files_are_read_only_once_the_run_is_not_open() {
    let w = world().await;
    let entry = w.entry().await;
    let file = w.clean_file(entry.id).await;
    let hr = caller(&w.hr);
    // Registered while the run is open; one is also already on its way.
    let waiting = w.register(&w.hr, entry.id).await.unwrap().id;
    let late = w.register(&w.hr, entry.id).await.unwrap().id;
    let on_its_way = w.files.begin_upload(&hr, late).await.unwrap();
    w.send_for_approval().await;

    let finish = w
        .files
        .finish_upload(&hr, &meta(), on_its_way, SAMPLE_PDF)
        .await
        .unwrap_err();
    assert_eq!(reason(&finish), (ErrorCode::Conflict, "RUN_NOT_OPEN"));
    assert_eq!(w.row(late).await, ("AWAITING_UPLOAD".into(), false));

    for statement in [
        None,
        Some(
            "UPDATE payroll_runs SET status = 'APPROVED', approved_at = now() WHERE tenant_id = $1 AND id = $2",
        ),
        Some(
            "UPDATE payroll_runs SET status = 'LOCKED', locked_at = now() WHERE tenant_id = $1 AND id = $2",
        ),
    ] {
        if let Some(statement) = statement {
            w.set_status(statement).await;
        }
        for refused in [
            w.register(&w.hr, entry.id).await.unwrap_err(),
            w.files.begin_upload(&hr, waiting).await.unwrap_err(),
            w.files.remove(&hr, &meta(), file).await.unwrap_err(),
            w.files.check_again(&hr, &meta(), file).await.unwrap_err(),
        ] {
            assert_eq!(reason(&refused), (ErrorCode::Conflict, "RUN_NOT_OPEN"));
        }
        // Reading goes on.
        let token = w.token(&w.officer, file).await;
        let opened = w
            .files
            .open_link(&caller(&w.officer), &meta(), &token)
            .await
            .unwrap();
        assert_eq!(opened.bytes, SAMPLE_PDF);
    }
    assert_eq!(w.listed_count().await, 1);
}

/// T-0226: a deleted run takes the files of its entries with it; looking first changes nothing.
#[tokio::test]
async fn a_deleted_run_takes_the_files_of_its_entries_with_it() {
    let w = world().await;
    let entry = w.entry().await;
    let file = w.clean_file(entry.id).await;
    let seen = payroll::run_delete::preview(&w.module, &caller(&w.hr), w.run)
        .await
        .unwrap();
    assert_eq!((seen.people, seen.entries, seen.files), (0, 1, 1));
    assert_eq!(w.row(file).await, ("CLEAN".into(), false));
    payroll::run_delete::delete(&w.module, &caller(&w.hr), &meta(), w.run)
        .await
        .unwrap();
    let gone = w.files.get(&caller(&w.hr), file).await.unwrap_err();
    assert_eq!(gone, AppError::not_found());
    w.run_jobs().await;
    assert_eq!(w.row(file).await, ("REMOVED".into(), true));
    assert!(w.bytes_gone(file).await);
}

#[tokio::test]
async fn a_deleted_entry_takes_its_files_with_it() {
    let w = world().await;
    let hr = caller(&w.hr);
    let entry = w.entry().await;
    let kept = w.entry().await;
    let file = w.clean_file(entry.id).await;
    let neighbour = w.clean_file(kept.id).await;
    let token = w.token(&w.hr, file).await;
    let waiting = w.register(&w.hr, entry.id).await.unwrap().id;
    let late = w.register(&w.hr, entry.id).await.unwrap().id;
    let on_its_way = w.files.begin_upload(&hr, late).await.unwrap();

    w.delete(&entry).await;
    for error in [
        w.files.get(&hr, file).await.unwrap_err(),
        w.files.open_link(&hr, &meta(), &token).await.unwrap_err(),
        w.files.begin_upload(&hr, waiting).await.unwrap_err(),
        w.files
            .list(&hr, ENTRY_OWNER_TYPE, entry.id)
            .await
            .unwrap_err(),
        w.register(&w.hr, entry.id).await.unwrap_err(),
    ] {
        assert_eq!(error, AppError::not_found());
    }
    w.run_jobs().await;
    for id in [file, waiting, late] {
        assert_eq!(w.row(id).await, ("REMOVED".into(), true));
        assert!(w.bytes_gone(id).await);
    }

    // The bytes that were on their way reach the storage after all that. They are deleted too.
    let finish = w
        .files
        .finish_upload(&hr, &meta(), on_its_way, SAMPLE_PDF)
        .await
        .unwrap_err();
    assert_eq!(finish, AppError::not_found());
    w.run_jobs().await;
    assert!(w.bytes_gone(late).await);

    // The file of the other entry is untouched.
    assert_eq!(
        w.files.get(&hr, neighbour).await.unwrap().status,
        FileStatus::Clean
    );
    assert_eq!(w.listed_count().await, 1);
}
