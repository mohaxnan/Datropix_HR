//! T-0111 F1: one uploaded file end to end, against a real PostgreSQL (TestDb), an in-memory object
//! store and the test scanner. Another company, another person, no owning module, wrong type, too
//! large, wrong checksum, quarantine, a harmful file, an expired link, storage down, removal,
//! retention, legal hold and abandoned uploads. Invented files only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member_with_role, tenant_with_roles};
use access::{AccessDenied, Caller, DefaultRole, Principal, Registry, RoleAccess};
use audit::{Actor, RequestMeta};
use chrono::{Days, TimeDelta, Utc};
use db::TenantTx;
use db::testing::TestDb;
use files::content::sha256_of;
use files::scan::{SAMPLE_JPEG, SAMPLE_PDF, harmless_test_marker};
use files::{
    Backend, FileAction, FileOwner, FileRecord, FileStatus, Files, MAX_FILES_PER_RECORD,
    MAX_UNSENT_PER_PERSON, NewFileInput, OwnerFuture, Owners, S3Settings, ScannerKind, Storage,
    StorageError, UNSENT, lifecycle,
};
use jobs::{JobOptions, NewJob, Registry as JobRegistry, Retry, Worker, WorkerConfig};
use kernel::{AppError, ErrorCode, TenantContext};
use secrets::{Keyring, LocalKek};
use serde_json::json;
use uuid::Uuid;

static ACCESS: RoleAccess = RoleAccess;
const PERMISSIONS: Registry = Registry::new(&[access::PERMISSIONS]);
const RECORD: &str = "synthetic_record";

/// An invented owning module: `editor` may do everything, `reader` may only open, and a record
/// with the id `locked` (a closed month) takes no change. Everybody else is refused.
struct SyntheticOwner {
    editor: Uuid,
    reader: Uuid,
    locked: Uuid,
}

impl FileOwner for SyntheticOwner {
    fn owner_type(&self) -> &'static str {
        RECORD
    }

    fn authorize<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        caller: &'a Caller<'a>,
        owner_id: Uuid,
        action: FileAction,
    ) -> OwnerFuture<'a> {
        Box::pin(async move {
            let who = caller.principal.membership_id;
            let allowed = who == self.editor || (who == self.reader && action == FileAction::Open);
            if !allowed {
                return Err(AccessDenied.into());
            }
            if owner_id == self.locked && action == FileAction::Remove {
                return Err(AppError::new(ErrorCode::Conflict, "The month is locked."));
            }
            Ok(())
        })
    }
}

struct World {
    db: TestDb,
    tenant: TenantContext,
    storage: Storage,
    keyring: Arc<Keyring>,
    files: Files,
    editor: Principal,
    reader: Principal,
    stranger: Principal,
    /// The editor's twin in another company, registered as an editor there.
    foreigner: Principal,
    locked: Uuid,
}

async fn world() -> World {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &PERMISSIONS).await;
    let other = tenant_with_roles(db.migrator(), db.app_user(), &PERMISSIONS).await;
    let mut people = Vec::new();
    for company in [tenant, tenant, tenant, other] {
        people.push(
            member_with_role(
                db.migrator(),
                db.app_user(),
                company,
                DefaultRole::HrOfficer,
            )
            .await,
        );
    }
    let locked = Uuid::now_v7();
    let storage = Storage::in_memory();
    let keyring = Arc::new(Keyring::new(Arc::new(LocalKek::for_tests(5))));
    let owners = Owners::none().with(Arc::new(SyntheticOwner {
        editor: people[0].membership_id,
        reader: people[1].membership_id,
        locked,
    }));
    let files = Files::new(
        db.app_user().clone(),
        owners,
        Some(Backend {
            storage: storage.clone(),
            keyring: keyring.clone(),
        }),
    );
    World {
        tenant,
        storage,
        keyring,
        files,
        editor: people[0],
        reader: people[1],
        stranger: people[2],
        foreigner: people[3],
        locked,
        db,
    }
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

fn declaration(owner_id: Uuid, bytes: &[u8]) -> NewFileInput {
    NewFileInput {
        owner_type: RECORD.into(),
        owner_id,
        file_name: "إيصال تجريبي.pdf".into(),
        content_type: "application/pdf".into(),
        size_bytes: i64::try_from(bytes.len()).unwrap(),
        sha256: sha256_of(bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect(),
    }
}

fn reason(error: &AppError) -> (ErrorCode, &str) {
    let detail = error.details.first().map_or("", |d| d.code.as_str());
    (error.code, detail)
}

/// The settings of a server that does not answer (nothing listens on port 1).
fn storage_down() -> Storage {
    Storage::s3(&S3Settings {
        endpoint: Some("http://127.0.0.1:1".into()),
        region: "us-east-1".into(),
        bucket: "synthetic".into(),
        access_key: Some(("synthetic-id".into(), "synthetic-secret".into())),
        container_credentials: None,
    })
    .unwrap()
}

impl World {
    async fn upload(&self, owner_id: Uuid, bytes: &[u8]) -> FileRecord {
        let editor = caller(&self.editor);
        let record = self
            .files
            .register(&editor, &meta(), &declaration(owner_id, bytes))
            .await
            .unwrap();
        assert_eq!(record.status, FileStatus::AwaitingUpload);
        self.send(record.id, bytes).await.unwrap()
    }

    async fn send(&self, file_id: Uuid, bytes: &[u8]) -> Result<FileRecord, AppError> {
        let editor = caller(&self.editor);
        let pending = self.files.begin_upload(&editor, file_id).await?;
        self.files
            .finish_upload(&editor, &meta(), pending, bytes)
            .await
    }

    /// Runs every job that is due, with `storage` behind the handlers.
    async fn run_jobs(&self, storage: &Storage) {
        let mut registry = JobRegistry::new();
        let scan = files::jobs::ScanHandler {
            backend: Backend {
                storage: storage.clone(),
                keyring: self.keyring.clone(),
            },
            scanner: ScannerKind::Test.build(),
        };
        let sweep = files::jobs::SweepHandler {
            storage: storage.clone(),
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
            WorkerConfig::new("files-test"),
        )
        .unwrap();
        for _ in 0..30 {
            if worker.run_once().await.unwrap() == 0 {
                return;
            }
        }
        panic!("the queue did not drain");
    }

    async fn enqueue_once(&self, kind: jobs::JobKind, file_id: Uuid) {
        let mut tx = self.db.app_user().begin_tenant(&self.tenant).await.unwrap();
        let job = NewJob::new(kind, json!({ "file_id": file_id })).retry(Retry::Never);
        jobs::enqueue(&mut tx, job).await.unwrap();
        tx.commit().await.unwrap();
    }

    async fn clean_file(&self, owner_id: Uuid) -> FileRecord {
        let record = self.upload(owner_id, SAMPLE_PDF).await;
        self.run_jobs(&self.storage).await;
        self.files
            .get(&caller(&self.editor), record.id)
            .await
            .unwrap()
    }

    async fn token(&self, who: &Principal, file_id: Uuid) -> String {
        let link = self.files.create_link(&caller(who), file_id).await.unwrap();
        link.url
            .strip_prefix("/v1/files/links/")
            .unwrap()
            .to_owned()
    }

    async fn status(&self, file_id: Uuid) -> (String, bool, bool) {
        let mut tx = self.db.app_user().begin_tenant(&self.tenant).await.unwrap();
        sqlx::query_as(
            "SELECT status, purge_started_at IS NOT NULL, purged_at IS NOT NULL FROM files \
             WHERE tenant_id = $1 AND id = $2",
        )
        .bind(self.tenant.tenant_id.as_uuid())
        .bind(file_id)
        .fetch_one(&mut *tx)
        .await
        .unwrap()
    }

    /// Times somebody asked for another check of this file.
    async fn scans_asked(&self, file_id: Uuid) -> i64 {
        let mut tx = self.db.app_user().begin_tenant(&self.tenant).await.unwrap();
        sqlx::query_scalar(
            "SELECT count(*) FROM audit_events WHERE tenant_id = $1 AND entity_id = $2 \
             AND action = 'files.file.check_again'",
        )
        .bind(self.tenant.tenant_id.as_uuid())
        .bind(file_id)
        .fetch_one(&mut *tx)
        .await
        .unwrap()
    }

    /// Makes a file 25 hours old. The trigger forbids changing created_at; only a superuser can.
    async fn make_old(&self, file_id: Uuid) {
        let admin = self.db.admin_pool().await;
        let mut tx = admin.begin().await.unwrap();
        sqlx::query("SET LOCAL session_replication_role = replica")
            .execute(&mut *tx)
            .await
            .unwrap();
        sqlx::query("UPDATE files SET created_at = now() - interval '25 hours' WHERE id = $1")
            .bind(file_id)
            .execute(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        admin.close().await;
    }

    /// The same service, and two people who may send a file before its record exists.
    async fn with_senders(&self) -> (Files, Principal, Principal) {
        let files = Files::new(
            self.db.app_user().clone(),
            Owners::none()
                .with(Arc::new(SyntheticOwner {
                    editor: self.editor.membership_id,
                    reader: self.reader.membership_id,
                    locked: self.locked,
                }))
                .with_unsent(&[access::ROLE_READ]),
            Some(Backend {
                storage: self.storage.clone(),
                keyring: self.keyring.clone(),
            }),
        );
        let sender = || {
            member_with_role(
                self.db.migrator(),
                self.db.app_user(),
                self.tenant,
                DefaultRole::HrAdmin,
            )
        };
        (files, sender().await, sender().await)
    }

    /// [`lifecycle::set_of_record`] as an owning module calls it.
    async fn set_of_record(
        &self,
        sender: &Principal,
        record: Uuid,
        file_ids: &[Uuid],
    ) -> Vec<(Uuid, &'static str)> {
        let mut tx = self.db.app_user().begin_tenant(&self.tenant).await.unwrap();
        let refused = lifecycle::set_of_record(&mut tx, sender, &meta(), RECORD, record, file_ids)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        refused
            .into_iter()
            .map(|file| (file.file_id, file.reason))
            .collect()
    }

    async fn stored(&self, file_id: Uuid) -> bool {
        match self.storage.get(self.tenant.tenant_id, file_id).await {
            Ok(_) => true,
            Err(error) => {
                assert_eq!(error, StorageError::NotFound);
                false
            }
        }
    }
}

#[tokio::test]
async fn a_file_is_received_checked_opened_and_removed() {
    let w = world().await;
    let (editor, reader) = (caller(&w.editor), caller(&w.reader));
    let owner_id = Uuid::now_v7();
    let received = w.upload(owner_id, SAMPLE_PDF).await;
    assert_eq!(received.status, FileStatus::Quarantined);
    assert!(received.uploaded_at.is_some());

    // What is stored is not the file: it is encrypted.
    let sealed = w
        .storage
        .get(w.tenant.tenant_id, received.id)
        .await
        .unwrap();
    assert!(sealed.len() > SAMPLE_PDF.len());
    assert!(!sealed.windows(8).any(|part| part == b"%PDF-1.4"));

    // In quarantine nobody opens it.
    let early = w.files.create_link(&editor, received.id).await.unwrap_err();
    assert_eq!(reason(&early), (ErrorCode::Conflict, "BEING_CHECKED"));
    // The bytes are taken once.
    let again = w.send(received.id, SAMPLE_PDF).await.unwrap_err();
    assert_eq!(reason(&again), (ErrorCode::Conflict, "ALREADY_UPLOADED"));

    w.run_jobs(&w.storage).await;
    let list = w.files.list(&reader, RECORD, owner_id).await.unwrap();
    assert_eq!(list.items.len(), 1);
    assert_eq!(list.items[0].status, FileStatus::Clean);

    let token = w.token(&w.reader, received.id).await;
    let opened = w.files.open_link(&reader, &meta(), &token).await.unwrap();
    assert_eq!(opened.bytes, SAMPLE_PDF);
    assert_eq!(opened.file_name, "إيصال تجريبي.pdf");

    // Who may only open gets the module's own "not allowed".
    let refused = w
        .files
        .remove(&reader, &meta(), received.id)
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::Forbidden);

    w.files.remove(&editor, &meta(), received.id).await.unwrap();
    for gone in [
        w.files.get(&editor, received.id).await.unwrap_err(),
        w.files.create_link(&editor, received.id).await.unwrap_err(),
        w.files
            .open_link(&reader, &meta(), &token)
            .await
            .unwrap_err(),
        w.files
            .remove(&editor, &meta(), received.id)
            .await
            .unwrap_err(),
    ] {
        assert_eq!(gone.code, ErrorCode::NotFound);
    }
    let list = w.files.list(&editor, RECORD, owner_id).await.unwrap();
    assert!(list.items.is_empty());
    w.run_jobs(&w.storage).await;
    assert!(!w.stored(received.id).await);
    assert_eq!(w.status(received.id).await, ("REMOVED".into(), true, true));

    // The trail has every step, and neither the name nor the hash.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let trail: Vec<(String, String)> = sqlx::query_as(
        "SELECT action, coalesce(before_data::text, '') || coalesce(after_data::text, '') \
         FROM audit_events WHERE tenant_id = $1 AND entity_id = $2 ORDER BY occurred_at, id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(received.id)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    let mut actions: Vec<&str> = trail.iter().map(|(action, _)| action.as_str()).collect();
    actions.sort_unstable();
    assert_eq!(
        actions,
        [
            "files.file.open",
            "files.file.purge",
            "files.file.register",
            "files.file.remove",
            "files.file.scan",
            "files.file.upload",
        ]
    );
    let hash = declaration(owner_id, SAMPLE_PDF).sha256;
    for (_, values) in &trail {
        assert!(!values.contains("تجريبي") && !values.contains(&hash));
    }
}

#[tokio::test]
async fn another_company_and_a_person_without_the_right_find_nothing() {
    let w = world().await;
    let owner_id = Uuid::now_v7();
    let file = w.clean_file(owner_id).await;
    let token = w.token(&w.editor, file.id).await;
    for who in [&w.foreigner, &w.stranger] {
        let who = caller(who);
        for error in [
            w.files.get(&who, file.id).await.unwrap_err(),
            w.files.create_link(&who, file.id).await.unwrap_err(),
            w.files.begin_upload(&who, file.id).await.unwrap_err(),
            w.files.remove(&who, &meta(), file.id).await.unwrap_err(),
            w.files
                .check_again(&who, &meta(), file.id)
                .await
                .unwrap_err(),
            w.files.open_link(&who, &meta(), &token).await.unwrap_err(),
        ] {
            assert_eq!(error, AppError::not_found());
        }
        let list = w.files.list(&who, RECORD, owner_id).await.unwrap_err();
        assert_eq!(list.code, ErrorCode::Forbidden);
        let register = w
            .files
            .register(&who, &meta(), &declaration(owner_id, SAMPLE_PDF))
            .await
            .unwrap_err();
        assert_eq!(register.code, ErrorCode::Forbidden);
    }
    // The link is for the person who asked, even when a colleague may open the same file.
    let colleague = w
        .files
        .open_link(&caller(&w.reader), &meta(), &token)
        .await
        .unwrap_err();
    assert_eq!(colleague, AppError::not_found());
    assert!(
        w.files
            .open_link(&caller(&w.editor), &meta(), &token)
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn without_an_owning_module_every_access_is_refused() {
    let w = world().await;
    let owner_id = Uuid::now_v7();
    let file = w.clean_file(owner_id).await;
    let token = w.token(&w.editor, file.id).await;
    let nobody = Files::new(
        w.db.app_user().clone(),
        Owners::none(),
        Some(Backend {
            storage: w.storage.clone(),
            keyring: w.keyring.clone(),
        }),
    );
    let editor = caller(&w.editor);
    let register = nobody
        .register(&editor, &meta(), &declaration(owner_id, SAMPLE_PDF))
        .await
        .unwrap_err();
    assert_eq!(register.code, ErrorCode::Forbidden);
    let list = nobody.list(&editor, RECORD, owner_id).await.unwrap_err();
    assert_eq!(list.code, ErrorCode::Forbidden);
    for error in [
        nobody.get(&editor, file.id).await.unwrap_err(),
        nobody.create_link(&editor, file.id).await.unwrap_err(),
        nobody
            .open_link(&editor, &meta(), &token)
            .await
            .unwrap_err(),
        nobody.remove(&editor, &meta(), file.id).await.unwrap_err(),
    ] {
        assert_eq!(error, AppError::not_found());
    }
}

#[tokio::test]
async fn wrong_declarations_and_wrong_bytes_are_refused() {
    let w = world().await;
    let editor = caller(&w.editor);
    let owner_id = Uuid::now_v7();
    let register = |change: fn(&mut NewFileInput)| {
        let mut input = declaration(owner_id, SAMPLE_PDF);
        change(&mut input);
        let files = w.files.clone();
        let editor = caller(&w.editor);
        async move { files.register(&editor, &meta(), &input).await }
    };
    let html = register(|input| input.content_type = "text/html".into())
        .await
        .unwrap_err();
    assert_eq!(
        reason(&html),
        (ErrorCode::UnsupportedMediaType, "TYPE_NOT_ALLOWED")
    );
    let large = register(|input| input.size_bytes = 10 * 1024 * 1024 + 1)
        .await
        .unwrap_err();
    assert_eq!(
        reason(&large),
        (ErrorCode::PayloadTooLarge, "FILE_TOO_LARGE")
    );

    // A photo that is declared as a PDF, with the right size and hash.
    let disguised = w
        .files
        .register(&editor, &meta(), &declaration(owner_id, SAMPLE_JPEG))
        .await
        .unwrap();
    let error = w.send(disguised.id, SAMPLE_JPEG).await.unwrap_err();
    assert_eq!(
        reason(&error),
        (ErrorCode::UnsupportedMediaType, "CONTENT_TYPE_MISMATCH")
    );

    let file = register(|_| {}).await.unwrap();
    let mut changed = SAMPLE_PDF.to_vec();
    changed[20] ^= 1;
    let error = w.send(file.id, &changed).await.unwrap_err();
    assert_eq!(
        reason(&error),
        (ErrorCode::ValidationFailed, "CHECKSUM_MISMATCH")
    );
    let error = w.send(file.id, &SAMPLE_PDF[..100]).await.unwrap_err();
    assert_eq!(
        reason(&error),
        (ErrorCode::ValidationFailed, "SIZE_MISMATCH")
    );
    assert!(!w.stored(file.id).await);
    // A broken transfer is not the end: the same file can be sent again.
    let received = w.send(file.id, SAMPLE_PDF).await.unwrap();
    assert_eq!(received.status, FileStatus::Quarantined);
}

#[tokio::test]
async fn the_hash_is_shown_only_to_the_uploader_and_only_until_the_bytes_arrive() {
    let w = world().await;
    let (editor, reader) = (caller(&w.editor), caller(&w.reader));
    let owner_id = Uuid::now_v7();
    let input = declaration(owner_id, SAMPLE_PDF);
    let file = w.files.register(&editor, &meta(), &input).await.unwrap();
    assert_eq!(file.sha256.as_ref(), Some(&input.sha256));
    let mine = w.files.list(&editor, RECORD, owner_id).await.unwrap();
    assert_eq!(mine.items[0].sha256.as_ref(), Some(&input.sha256));
    let theirs = w.files.list(&reader, RECORD, owner_id).await.unwrap();
    assert_eq!(theirs.items[0].sha256, None);
    assert_eq!(w.send(file.id, SAMPLE_PDF).await.unwrap().sha256, None);
    assert_eq!(w.files.get(&editor, file.id).await.unwrap().sha256, None);
}

#[tokio::test]
async fn a_record_holds_a_limited_number_of_files() {
    let w = world().await;
    let editor = caller(&w.editor);
    let owner_id = Uuid::now_v7();
    let input = declaration(owner_id, SAMPLE_PDF);
    let mut last = None;
    for _ in 0..MAX_FILES_PER_RECORD {
        last = Some(w.files.register(&editor, &meta(), &input).await.unwrap().id);
    }
    let full = w
        .files
        .register(&editor, &meta(), &input)
        .await
        .unwrap_err();
    assert_eq!(reason(&full), (ErrorCode::Conflict, "TOO_MANY_FILES"));
    w.files
        .remove(&editor, &meta(), last.unwrap())
        .await
        .unwrap();
    assert!(w.files.register(&editor, &meta(), &input).await.is_ok());
}

#[tokio::test]
async fn a_harmful_file_never_opens_and_an_unknown_one_stays_closed() {
    let w = world().await;
    let editor = caller(&w.editor);
    let mut harmful = SAMPLE_PDF.to_vec();
    harmful.extend(harmless_test_marker().bytes());
    let mut unknown = SAMPLE_PDF.to_vec();
    unknown.push(b'\n');
    let harmful = w.upload(Uuid::now_v7(), &harmful).await;
    let unknown = w.upload(Uuid::now_v7(), &unknown).await;
    w.run_jobs(&w.storage).await;
    for (file, status, why) in [
        (&harmful, FileStatus::Infected, "HARMFUL"),
        (&unknown, FileStatus::ScanFailed, "CHECK_FAILED"),
    ] {
        // The uploader can still see what happened.
        let seen = w.files.get(&editor, file.id).await.unwrap();
        assert_eq!(seen.status, status);
        let error = w.files.create_link(&editor, file.id).await.unwrap_err();
        assert_eq!(reason(&error), (ErrorCode::Conflict, why));
    }
    assert!(!w.stored(harmful.id).await);
    assert!(w.stored(unknown.id).await);
}

/// T-0222: the storage or the scanner was down, the last try gave up, and later the same file is
/// checked again. It stays closed until the scanner says it is clean.
#[tokio::test]
async fn a_file_that_could_not_be_checked_is_checked_again() {
    let w = world().await;
    let (editor, reader) = (caller(&w.editor), caller(&w.reader));
    let file = w.upload(Uuid::now_v7(), SAMPLE_PDF).await;
    w.enqueue_once(files::SCAN_JOB, file.id).await;
    w.run_jobs(&storage_down()).await;
    assert_eq!(w.status(file.id).await.0, "SCAN_FAILED");

    // Who may only open it does not start a check.
    let error = w
        .files
        .check_again(&reader, &meta(), file.id)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);

    // Two presses at once and a third one: one check, and the file stays closed meanwhile.
    let before = w.scans_asked(file.id).await;
    let again = meta();
    let (first, second) = tokio::join!(
        w.files.check_again(&editor, &again, file.id),
        w.files.check_again(&editor, &again, file.id)
    );
    let third = w.files.check_again(&editor, &again, file.id).await;
    for answer in [first, second, third] {
        assert_eq!(answer.unwrap().status, FileStatus::Quarantined);
    }
    assert_eq!(w.scans_asked(file.id).await, before + 1);
    let error = w.files.create_link(&editor, file.id).await.unwrap_err();
    assert_eq!(reason(&error), (ErrorCode::Conflict, "BEING_CHECKED"));

    w.run_jobs(&w.storage).await;
    assert_eq!(w.status(file.id).await.0, "CLEAN");
    assert!(w.files.create_link(&editor, file.id).await.is_ok());
    // Pressed once more: it passed, nothing starts.
    let passed = w.files.check_again(&editor, &again, file.id).await.unwrap();
    assert_eq!(passed.status, FileStatus::Clean);
    assert_eq!(w.scans_asked(file.id).await, before + 1);
}

#[tokio::test]
async fn a_harmful_a_missing_and_a_removed_file_are_never_checked_again() {
    let w = world().await;
    let editor = caller(&w.editor);
    let mut harmful = SAMPLE_PDF.to_vec();
    harmful.extend(harmless_test_marker().bytes());
    let harmful = w.upload(Uuid::now_v7(), &harmful).await;
    w.run_jobs(&w.storage).await;
    let missing = w
        .files
        .register(&editor, &meta(), &declaration(Uuid::now_v7(), SAMPLE_PDF))
        .await
        .unwrap();
    for (file, why) in [(harmful.id, "HARMFUL"), (missing.id, "NOT_UPLOADED")] {
        let error = w
            .files
            .check_again(&editor, &meta(), file)
            .await
            .unwrap_err();
        assert_eq!(reason(&error), (ErrorCode::Conflict, why));
    }
    assert_eq!(w.status(harmful.id).await.0, "INFECTED");
    w.files.remove(&editor, &meta(), harmful.id).await.unwrap();
    let error = w
        .files
        .check_again(&editor, &meta(), harmful.id)
        .await
        .unwrap_err();
    assert_eq!(error, AppError::not_found());
}

#[tokio::test]
async fn an_expired_link_does_not_open() {
    let w = world().await;
    let file = w.clean_file(Uuid::now_v7()).await;
    let token = w.token(&w.editor, file.id).await;
    let editor = caller(&w.editor);
    assert!(w.files.open_link(&editor, &meta(), &token).await.is_ok());
    let admin = w.db.admin_pool().await;
    sqlx::query(
        "UPDATE file_links SET created_at = created_at - interval '2 minutes', \
         expires_at = expires_at - interval '2 minutes'",
    )
    .execute(&admin)
    .await
    .unwrap();
    admin.close().await;
    let error = w
        .files
        .open_link(&editor, &meta(), &token)
        .await
        .unwrap_err();
    assert_eq!(error, AppError::not_found());
    let unknown = w
        .files
        .open_link(&editor, &meta(), &"0".repeat(64))
        .await
        .unwrap_err();
    assert_eq!(unknown, error);
}

#[tokio::test]
async fn storage_that_is_down_answers_503_and_loses_nothing() {
    let w = world().await;
    let down = storage_down();
    let broken = Files::new(
        w.db.app_user().clone(),
        Owners::none().with(Arc::new(SyntheticOwner {
            editor: w.editor.membership_id,
            reader: w.reader.membership_id,
            locked: w.locked,
        })),
        Some(Backend {
            storage: down.clone(),
            keyring: w.keyring.clone(),
        }),
    );
    let editor = caller(&w.editor);
    let file = broken
        .register(&editor, &meta(), &declaration(Uuid::now_v7(), SAMPLE_PDF))
        .await
        .unwrap();
    let pending = broken.begin_upload(&editor, file.id).await.unwrap();
    let error = broken
        .finish_upload(&editor, &meta(), pending, SAMPLE_PDF)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::ServiceUnavailable);
    // Still "not uploaded": the person sends it again when storage is back.
    let seen = broken.get(&editor, file.id).await.unwrap();
    assert_eq!(seen.status, FileStatus::AwaitingUpload);
    w.send(file.id, SAMPLE_PDF).await.unwrap();

    // The last try of a check that cannot read the file says so instead of waiting for ever.
    w.enqueue_once(files::SCAN_JOB, file.id).await;
    w.run_jobs(&down).await;
    assert_eq!(
        w.status(file.id).await,
        ("SCAN_FAILED".into(), false, false)
    );

    // Deleting while storage is down is not forgotten.
    w.files.remove(&editor, &meta(), file.id).await.unwrap();
    w.run_jobs(&down).await;
    assert_eq!(w.status(file.id).await, ("REMOVED".into(), true, false));
    assert!(w.stored(file.id).await);
    w.enqueue_once(files::SWEEP_JOB, file.id).await;
    w.run_jobs(&w.storage).await;
    assert_eq!(w.status(file.id).await, ("REMOVED".into(), true, true));
    assert!(!w.stored(file.id).await);
}

#[tokio::test]
async fn not_set_up_means_503_on_every_call() {
    let w = world().await;
    let off = Files::new(w.db.app_user().clone(), Owners::none(), None);
    let editor = caller(&w.editor);
    for code in [
        off.get(&editor, Uuid::now_v7()).await.unwrap_err().code,
        off.list(&editor, RECORD, Uuid::now_v7())
            .await
            .unwrap_err()
            .code,
        off.register(&editor, &meta(), &declaration(Uuid::now_v7(), SAMPLE_PDF))
            .await
            .unwrap_err()
            .code,
    ] {
        assert_eq!(code, ErrorCode::ServiceUnavailable);
    }
}

#[tokio::test]
async fn a_locked_record_keeps_its_file_and_it_still_opens() {
    let w = world().await;
    let file = w.clean_file(w.locked).await;
    let editor = caller(&w.editor);
    let error = w.files.remove(&editor, &meta(), file.id).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    let token = w.token(&w.editor, file.id).await;
    assert!(w.files.open_link(&editor, &meta(), &token).await.is_ok());
}

#[tokio::test]
async fn retention_and_legal_hold_keep_the_bytes() {
    let w = world().await;
    let editor = caller(&w.editor);
    let actor = Actor::from_principal(&w.editor);
    let held = w.clean_file(Uuid::now_v7()).await;
    let record = Uuid::now_v7();
    let retained = w.clean_file(record).await;
    let saudi_today = (Utc::now() + TimeDelta::hours(3)).date_naive();

    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    lifecycle::set_legal_hold(&mut tx, &actor, &meta(), held.id, true)
        .await
        .unwrap();
    lifecycle::set_retention(&mut tx, &actor, &meta(), retained.id, Some(saudi_today))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let error = w.files.remove(&editor, &meta(), held.id).await.unwrap_err();
    assert_eq!(reason(&error), (ErrorCode::Conflict, "LEGAL_HOLD"));

    // The owning record is deleted: its file is gone from the screen, the bytes stay today.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let removed = lifecycle::remove_of_record(
        &mut tx,
        &actor,
        Some(w.editor.membership_id),
        &meta(),
        RECORD,
        record,
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(removed, 1);
    w.run_jobs(&w.storage).await;
    assert_eq!(
        w.status(retained.id).await,
        ("REMOVED".into(), false, false)
    );
    assert!(w.stored(retained.id).await);

    // The database itself refuses to start the deletion early, whatever the code does.
    let mut tx = w.db.app_worker().begin_tenant(&w.tenant).await.unwrap();
    let early =
        sqlx::query("UPDATE files SET purge_started_at = now() WHERE tenant_id = $1 AND id = $2")
            .bind(w.tenant.tenant_id.as_uuid())
            .bind(retained.id)
            .execute(&mut *tx)
            .await
            .unwrap_err();
    let code = early
        .as_database_error()
        .and_then(|error| error.code())
        .map(|code| code.into_owned());
    assert_eq!(code.as_deref(), Some("23514"));
    drop(tx);

    // The period ends (yesterday was the last day): the bytes go.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let yesterday = saudi_today.checked_sub_days(Days::new(1));
    lifecycle::set_retention(&mut tx, &actor, &meta(), retained.id, yesterday)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    w.run_jobs(&w.storage).await;
    assert_eq!(w.status(retained.id).await, ("REMOVED".into(), true, true));
    assert!(!w.stored(retained.id).await);
    assert!(w.stored(held.id).await);
}

#[tokio::test]
async fn an_upload_that_never_arrives_is_closed_after_a_day() {
    let w = world().await;
    let editor = caller(&w.editor);
    let input = declaration(Uuid::now_v7(), SAMPLE_PDF);
    let fresh = w.files.register(&editor, &meta(), &input).await.unwrap();
    let old = w.files.register(&editor, &meta(), &input).await.unwrap();
    w.make_old(old.id).await;
    for file in [&fresh, &old] {
        w.enqueue_once(files::SWEEP_JOB, file.id).await;
    }
    w.run_jobs(&w.storage).await;
    assert_eq!(
        w.status(fresh.id).await,
        ("AWAITING_UPLOAD".into(), false, false)
    );
    assert_eq!(w.status(old.id).await, ("REMOVED".into(), true, true));
}

fn unsent(draft: Uuid) -> NewFileInput {
    NewFileInput {
        owner_type: UNSENT.into(),
        ..declaration(draft, SAMPLE_PDF)
    }
}

async fn send_unsent(files: &Files, who: &Principal, draft: Uuid) -> FileRecord {
    let who = caller(who);
    let record = files.register(&who, &meta(), &unsent(draft)).await.unwrap();
    let pending = files.begin_upload(&who, record.id).await.unwrap();
    files
        .finish_upload(&who, &meta(), pending, SAMPLE_PDF)
        .await
        .unwrap()
}

/// T-0208: a file sent before its record exists is its sender's alone, goes with the record once, and
/// is the record's from then on.
#[tokio::test]
async fn a_file_sent_before_its_record_goes_with_it_once() {
    let w = world().await;
    let (files, sender, colleague) = w.with_senders().await;
    let (draft, record) = (Uuid::now_v7(), Uuid::now_v7());
    // Without the right to send a request: no file either. Nor where nobody set the right up.
    let editor = caller(&w.editor);
    for service in [&files, &w.files] {
        let error = service
            .register(&editor, &meta(), &unsent(draft))
            .await
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::Forbidden);
    }

    let paper = send_unsent(&files, &sender, draft).await;
    let empty = files
        .register(&caller(&sender), &meta(), &unsent(draft))
        .await
        .unwrap();
    let mine = files.list(&caller(&sender), UNSENT, draft).await.unwrap();
    assert_eq!(mine.items.len(), 2);
    // Nobody else finds it, not even somebody who may send requests and knows the id.
    let other = caller(&colleague);
    let theirs = files.list(&other, UNSENT, draft).await.unwrap();
    assert!(theirs.items.is_empty());
    for error in [
        files.get(&other, paper.id).await.unwrap_err(),
        files.create_link(&other, paper.id).await.unwrap_err(),
        files.remove(&other, &meta(), paper.id).await.unwrap_err(),
        files
            .check_again(&other, &meta(), paper.id)
            .await
            .unwrap_err(),
        files.get(&editor, paper.id).await.unwrap_err(),
    ] {
        assert_eq!(error, AppError::not_found());
    }
    assert_eq!(
        w.set_of_record(&colleague, record, &[paper.id]).await,
        [(paper.id, "NOT_FOUND")]
    );
    // One file that cannot go keeps the others back too.
    let unknown = Uuid::now_v7();
    let mut refused = w
        .set_of_record(&sender, record, &[paper.id, empty.id, unknown])
        .await;
    refused.sort_unstable();
    let mut expected = [(empty.id, "NOT_UPLOADED"), (unknown, "NOT_FOUND")];
    expected.sort_unstable();
    assert_eq!(refused, expected);
    let still = files.get(&caller(&sender), paper.id).await.unwrap();
    assert_eq!(still.owner_type, UNSENT);

    // Still being checked: it goes along, closed.
    assert_eq!(w.set_of_record(&sender, record, &[paper.id]).await, []);
    let moved = files.get(&editor, paper.id).await.unwrap();
    assert_eq!(
        (moved.owner_type.as_str(), moved.owner_id),
        (RECORD, record)
    );
    assert_eq!(moved.status, FileStatus::Quarantined);
    let early = files.create_link(&editor, paper.id).await.unwrap_err();
    assert_eq!(reason(&early), (ErrorCode::Conflict, "BEING_CHECKED"));
    // Now the record decides, and the sender has no say of his own.
    let gone = files.get(&caller(&sender), paper.id).await.unwrap_err();
    assert_eq!(gone, AppError::not_found());
    // Never to a second record: not through the call, and not in the database.
    assert_eq!(
        w.set_of_record(&sender, Uuid::now_v7(), &[paper.id]).await,
        [(paper.id, "NOT_FOUND")]
    );
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let error = sqlx::query("UPDATE files SET owner_id = $3 WHERE tenant_id = $1 AND id = $2")
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(paper.id)
        .bind(Uuid::now_v7())
        .execute(&mut *tx)
        .await
        .unwrap_err();
    let code = error
        .as_database_error()
        .and_then(|error| error.code())
        .map(|code| code.into_owned());
    assert_eq!(code.as_deref(), Some("23514"));
    drop(tx);

    // The record keeps what it names again, takes the new one and lets the rest go.
    w.run_jobs(&w.storage).await;
    let second = send_unsent(&files, &sender, draft).await;
    assert_eq!(
        w.set_of_record(&sender, record, &[paper.id, second.id])
            .await,
        []
    );
    assert_eq!(w.set_of_record(&sender, record, &[second.id]).await, []);
    let left = files.list(&editor, RECORD, record).await.unwrap();
    let left: Vec<Uuid> = left.items.iter().map(|file| file.id).collect();
    assert_eq!(left, [second.id]);
    w.run_jobs(&w.storage).await;
    assert!(!w.stored(paper.id).await);
    assert!(w.stored(second.id).await);
}

/// T-0208: the request was never sent. After a day its files are gone, bytes and all; a file that went
/// with a request stays however old it is.
#[tokio::test]
async fn a_file_no_record_took_is_removed_after_a_day() {
    let w = world().await;
    let (files, sender, _) = w.with_senders().await;
    let draft = Uuid::now_v7();
    let abandoned = send_unsent(&files, &sender, draft).await;
    let fresh = send_unsent(&files, &sender, draft).await;
    let taken = send_unsent(&files, &sender, draft).await;
    w.run_jobs(&w.storage).await;
    assert_eq!(
        w.set_of_record(&sender, Uuid::now_v7(), &[taken.id]).await,
        []
    );
    for old in [&abandoned, &taken] {
        w.make_old(old.id).await;
    }
    for file in [&abandoned, &fresh, &taken] {
        w.enqueue_once(files::SWEEP_JOB, file.id).await;
    }
    w.run_jobs(&w.storage).await;
    assert_eq!(w.status(abandoned.id).await, ("REMOVED".into(), true, true));
    assert!(!w.stored(abandoned.id).await);
    for kept in [&fresh, &taken] {
        assert_eq!(w.status(kept.id).await, ("CLEAN".into(), false, false));
        assert!(w.stored(kept.id).await);
    }
    // Too late to send it.
    assert_eq!(
        w.set_of_record(&sender, Uuid::now_v7(), &[abandoned.id])
            .await,
        [(abandoned.id, "NOT_FOUND")]
    );
}

#[tokio::test]
async fn one_person_has_a_limited_number_of_unsent_files() {
    let w = world().await;
    let (files, sender, colleague) = w.with_senders().await;
    for _ in 0..MAX_UNSENT_PER_PERSON {
        files
            .register(&caller(&sender), &meta(), &unsent(Uuid::now_v7()))
            .await
            .unwrap();
    }
    let full = files
        .register(&caller(&sender), &meta(), &unsent(Uuid::now_v7()))
        .await
        .unwrap_err();
    assert_eq!(reason(&full), (ErrorCode::Conflict, "TOO_MANY_UNSENT"));
    assert!(
        files
            .register(&caller(&colleague), &meta(), &unsent(Uuid::now_v7()))
            .await
            .is_ok()
    );
}
