//! T-0173 slice 2 against a real PostgreSQL (TestDb): the collector (one mail per person and minute,
//! counts per kind, the person's mode and muted kinds, mandatory kinds), once per notice also after a
//! restart, every E10 path of the delivery with a recording fake SMTP client (sent, retried per D1,
//! failed, suppressed, paused, outcome unknown), a member who left (SKIPPED), the E1 marker test from
//! real notification rows, the HR log (list, resend, summary, suppressions) and tenant isolation.
//! Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use access::testing::{member, member_with_role, set_membership_status, tenant_with_roles};
use access::{Caller, DataScope, DefaultRole, Principal, Registry, RoleAccess};
use alerts::email::MailPolicy;
use alerts::email::collect::{Collected, NOTICES_PER_RUN, collect_once};
use alerts::email::deliver::DeliverHandler;
use alerts::email::digest::{DigestWindows, Digested, company_zone, digest_once};
use alerts::email::failing;
use alerts::email::log::{self, EmailLogFilter, EmailSuppressionInput, NoMemberNames};
use alerts::email::outbox::{DELIVER_JOB, EmailPurpose, EmailStatus};
use alerts::email::preferences::{self, EmailMode, MyEmailPreferencesUpdate};
use alerts::email::settings::{self, EmailSettingsUpdate, TransportState};
use alerts::email::smtp::{
    EnhancedStatus, MailTransport, OutgoingMail, SendOutcome, SmtpPhase, SmtpTarget,
};
use alerts::email::test_mail;
use alerts::{EntityType, Notice, NotificationKind, NotificationParams};
use audit::RequestMeta;
use chrono::{DateTime, Duration, Utc};
use db::testing::TestDb;
use jobs::{BoxFuture, Registry as JobRegistry, Worker, WorkerConfig};
use kernel::{CivilDate, ErrorCode, PageRequest, TenantContext};
use secrets::{Keyring, LocalKek};
use uuid::Uuid;

static ACCESS: RoleAccess = RoleAccess;
const REGISTRY: Registry = Registry::new(&[
    access::PERMISSIONS,
    tenancy::PERMISSIONS,
    alerts::PERMISSIONS,
]);

/// The demo policy: `localhost` resolves to a loopback address, which only the local catcher may use.
const LOCAL: MailPolicy = MailPolicy {
    allow_local_catcher: true,
};

fn caller(principal: &Principal) -> Caller<'_> {
    Caller {
        principal: *principal,
        access: &ACCESS,
    }
}

/// A fake SMTP client: answers the scripted outcomes in order (then "accepted") and records each mail.
#[derive(Default)]
struct Script {
    outcomes: Mutex<VecDeque<SendOutcome>>,
    sent: Mutex<Vec<OutgoingMail>>,
}

impl Script {
    fn answering(outcomes: &[SendOutcome]) -> Arc<Self> {
        Arc::new(Script {
            outcomes: Mutex::new(outcomes.iter().copied().collect()),
            sent: Mutex::new(Vec::new()),
        })
    }

    fn sent(&self) -> Vec<OutgoingMail> {
        self.sent.lock().unwrap().clone()
    }
}

impl MailTransport for Script {
    fn send<'a>(
        &'a self,
        _target: &'a SmtpTarget,
        mail: &'a OutgoingMail,
    ) -> BoxFuture<'a, SendOutcome> {
        self.sent.lock().unwrap().push(mail.clone());
        let outcome = self
            .outcomes
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or(SendOutcome::Accepted);
        Box::pin(async move { outcome })
    }
}

struct World {
    db: TestDb,
    tenant: TenantContext,
    keyring: Arc<Keyring>,
    hr: Principal,
    staff: Principal,
    /// From here on notices are mailed (`since` of the collector).
    since: DateTime<Utc>,
}

async fn staff(db: &TestDb, tenant: TenantContext) -> Principal {
    member(
        db.migrator(),
        db.app_user(),
        tenant,
        &[("employee", DataScope::OwnSelf)],
    )
    .await
}

async fn world() -> World {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let hr = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
    let staff = staff(&db, tenant).await;
    let w = World {
        db,
        tenant,
        keyring: Arc::new(Keyring::new(Arc::new(LocalKek::for_tests(9)))),
        hr,
        staff,
        since: Utc::now() - Duration::hours(1),
    };
    enable(&w, &w.hr, true).await;
    w
}

fn settings_body(enabled: bool) -> EmailSettingsUpdate {
    serde_json::from_value(serde_json::json!({
        "enabled": enabled,
        "transport": "COMPANY",
        "smtp": {
            "host": "localhost",
            "port": 2525,
            "security": "STARTTLS",
            "username": "mailer",
            "password": "synthetic-smtp-pass",
            "from_address": "hr@example.test",
            "from_name_ar": "الموارد البشرية",
            "from_name_en": "HR",
        },
        "kinds": [
            { "kind": "APPROVAL_WAITING", "enabled": true },
            { "kind": "LETTER_READY", "enabled": true },
            { "kind": "REQUEST_APPROVED", "enabled": true },
            { "kind": "TASK_OVERDUE", "enabled": false },
        ],
        "digest_hour": 7,
        "weekly_day": 0,
    }))
    .unwrap()
}

async fn enable(w: &World, who: &Principal, enabled: bool) {
    settings::update(
        w.db.app_user(),
        Some(&w.keyring),
        LOCAL,
        &caller(who),
        &RequestMeta::default(),
        &settings_body(enabled),
    )
    .await
    .unwrap();
}

/// Marker values in every place a notification carries data: params, entity, employee, dedupe key.
const MARKERS: [&str; 5] = [
    "mkrreqtype7",
    "MKRLETTER",
    "MKRDOC",
    "TSK-2026-424242",
    "mkrdisc9",
];

fn marked_params() -> NotificationParams {
    NotificationParams {
        request_type_code: Some(MARKERS[0].to_owned()),
        letter_type: Some(MARKERS[1].to_owned()),
        document_type: Some(MARKERS[2].to_owned()),
        task_number: Some(MARKERS[3].to_owned()),
        due_date: CivilDate::from_ymd(2031, 7, 19),
        threshold_days: Some(317),
        pending_days: Some(4_271),
        period: Some("2031-07".to_owned()),
        run_id: Some(Uuid::from_u128(0x5151_5151)),
        ..NotificationParams::default()
    }
}

/// Writes one notice of `kind` for `to` (a new entity each time) and returns its entity and employee.
async fn notice(w: &World, kind: NotificationKind, to: &Principal) -> (Uuid, Uuid) {
    let entity = Uuid::now_v7();
    let employee = Uuid::now_v7();
    let notice = Notice::new(kind, EntityType::ApprovalRequest, entity)
        .about(Some(employee))
        .with(marked_params())
        .once_per(format!("{}-{}", MARKERS[4], entity.simple()));
    let mut tx = w.db.app_worker().begin_tenant(&w.tenant).await.unwrap();
    assert_eq!(
        alerts::notify(&mut tx, &notice, &[to.membership_id])
            .await
            .unwrap(),
        1
    );
    tx.commit().await.unwrap();
    (entity, employee)
}

async fn collect(w: &World) -> Collected {
    let mut tx = w.db.app_worker().begin_tenant(&w.tenant).await.unwrap();
    let done = collect_once(&mut tx, w.since).await.unwrap();
    tx.commit().await.unwrap();
    done
}

/// Runs every due delivery job with `script` as the mail server.
async fn deliver(w: &World, script: &Arc<Script>) {
    let mut registry = JobRegistry::new();
    registry
        .register_job(
            DELIVER_JOB,
            DeliverHandler {
                keyring: Some(w.keyring.clone()),
                transport: script.clone(),
                policy: LOCAL,
                web_origin: "https://hr.example".to_owned(),
            },
            jobs::JobOptions::default(),
        )
        .unwrap();
    let worker = Worker::new(
        w.db.app_worker().clone(),
        registry,
        WorkerConfig::new("email-outbox-test"),
    )
    .unwrap();
    for _ in 0..20 {
        if worker.run_once().await.unwrap() == 0 {
            break;
        }
    }
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct Row {
    id: Uuid,
    membership_id: Uuid,
    purpose: String,
    status: String,
    attempts: i16,
    last_result: Option<String>,
    smtp_code: Option<i16>,
    kind_counts: serde_json::Value,
    language: Option<String>,
    retry_in: Option<f64>,
    sent: bool,
}

async fn rows(w: &World, tenant: &TenantContext) -> Vec<Row> {
    let mut tx = w.db.app_worker().begin_tenant(tenant).await.unwrap();
    let rows = sqlx::query_as(
        "SELECT id, membership_id, purpose, status, attempts, last_result, smtp_code, kind_counts, language, \
           extract(epoch FROM next_attempt_at - now())::float8 AS retry_in, sent_at IS NOT NULL AS sent \
         FROM email_outbox WHERE tenant_id = $1 ORDER BY created_at, id",
    )
    .bind(tenant.tenant_id.as_uuid())
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    rows
}

async fn row(w: &World, id: Uuid) -> Row {
    rows(w, &w.tenant)
        .await
        .into_iter()
        .find(|row| row.id == id)
        .unwrap()
}

async fn last_row(w: &World) -> Row {
    rows(w, &w.tenant).await.pop().unwrap()
}

/// A statement as the worker (the role that owns the delivery state).
async fn as_worker(w: &World, sql: &'static str, id: Uuid) {
    let mut tx = w.db.app_worker().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(sql)
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(id)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

async fn address_of(w: &World, who: &Principal) -> String {
    let mut tx = w.db.app_worker().begin_tenant(&w.tenant).await.unwrap();
    let email: Option<String> = sqlx::query_scalar("SELECT alerts_member_email($1)")
        .bind(who.membership_id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    email.unwrap()
}

fn refused(phase: SmtpPhase, code: u16) -> SendOutcome {
    SendOutcome::Refused {
        phase,
        code: Some(code),
        permanent: code >= 500,
        enhanced: None,
    }
}

/// A refusal whose reply starts with an RFC 3463 enhanced status (`5.1.1 …`).
fn refused_with(phase: SmtpPhase, code: u16, reply: &str) -> SendOutcome {
    SendOutcome::Refused {
        phase,
        code: Some(code),
        permanent: code >= 500,
        enhanced: EnhancedStatus::parse_prefix(reply),
    }
}

/// E5 + E1: ten approvals in one minute are ONE mail with the count 10; a second person gets his own
/// mail. Built from real notification rows whose params, entity, employee and dedupe key carry marker
/// values (q727-2): none of them, nor the recipient's address, appears in the subject, text or HTML.
#[tokio::test]
async fn ten_approvals_in_a_minute_are_one_mail_and_no_private_value_reaches_it() {
    let w = world().await;
    let mut private: Vec<String> = MARKERS.iter().map(|m| m.to_lowercase()).collect();
    for _ in 0..10 {
        let (entity, employee) = notice(&w, NotificationKind::ApprovalWaiting, &w.hr).await;
        private.push(entity.to_string());
        private.push(entity.simple().to_string());
        private.push(employee.to_string());
    }
    let (entity, employee) = notice(&w, NotificationKind::LetterReady, &w.staff).await;
    private.extend([entity.to_string(), employee.to_string()]);
    for value in ["2031-07-19", "2031-07", "317", "4271", "51515151"] {
        private.push(value.to_owned());
    }
    for who in [&w.hr, &w.staff] {
        let address = address_of(&w, who).await;
        private.push(address.split('@').next().unwrap().to_owned());
        private.push(address);
    }

    let done = collect(&w).await;
    assert_eq!((done.mails, done.notices), (2, 11));
    let queued = rows(&w, &w.tenant).await;
    let to_hr = queued
        .iter()
        .find(|row| row.membership_id == w.hr.membership_id)
        .unwrap();
    assert_eq!(
        to_hr.kind_counts,
        serde_json::json!({"APPROVAL_WAITING": 10})
    );
    assert_eq!(to_hr.purpose, "NOTICE");

    let script = Script::answering(&[]);
    deliver(&w, &script).await;
    let sent = script.sent();
    assert_eq!(sent.len(), 2);
    // The links may hold the company id and a notification id (E6); they are taken out before the
    // check, so a marker number cannot match inside one of them by chance.
    let mut allowed: Vec<String> = vec![w.tenant.tenant_id.as_uuid().to_string()];
    let mut tx = w.db.app_worker().begin_tenant(&w.tenant).await.unwrap();
    let ids: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM notifications WHERE tenant_id = $1")
        .bind(w.tenant.tenant_id.as_uuid())
        .fetch_all(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    allowed.extend(ids.iter().map(Uuid::to_string));
    for mail in &sent {
        for part in [
            &mail.rendered.subject,
            &mail.rendered.text,
            &mail.rendered.html,
        ] {
            let mut lower = part.to_lowercase();
            for id in &allowed {
                lower = lower.replace(id.as_str(), "");
            }
            for value in &private {
                assert!(!lower.contains(value), "{value} leaked into a mail part");
            }
        }
    }
    let to_hr_mail = sent
        .iter()
        .find(|mail| mail.message_id.contains(&to_hr.id.to_string()))
        .unwrap();
    assert!(
        to_hr_mail.rendered.text.contains("10"),
        "the count is shown"
    );
    // Grouped: the link opens the list, not one notice.
    assert!(to_hr_mail.rendered.text.contains("/notifications?company="));
    // One notice: the link opens it (an id, not personal data).
    let to_staff = sent
        .iter()
        .find(|mail| !mail.message_id.contains(&to_hr.id.to_string()))
        .unwrap();
    assert!(to_staff.rendered.text.contains("/open/notifications/"));
    for row in rows(&w, &w.tenant).await {
        assert_eq!(row.status, "SENT");
        assert!(row.sent);
        assert_eq!(row.attempts, 1);
        // No own choice: the company's language (Arabic by default).
        assert_eq!(row.language.as_deref(), Some("AR"));
    }
}

/// E2: once per notice — a second collect after a "crash" between collect and deliver adds nothing,
/// a duplicate delivery job sends nothing, a lost job is queued again, and a send that died with its
/// worker becomes OUTCOME_UNKNOWN and is never sent by the system.
#[tokio::test]
async fn a_restart_never_mails_a_notice_twice() {
    let w = world().await;
    notice(&w, NotificationKind::ApprovalWaiting, &w.hr).await;
    assert_eq!(collect(&w).await.mails, 1);
    // The worker stopped before delivering: the next run (after the restart) finds nothing new.
    assert_eq!(collect(&w).await, Collected::default());
    let first = last_row(&w).await;
    // A second job for the same row (a re-queued duplicate).
    let mut tx = w.db.app_worker().begin_tenant(&w.tenant).await.unwrap();
    jobs::enqueue(
        &mut tx,
        jobs::NewJob::new(DELIVER_JOB, serde_json::json!({ "outbox_id": first.id })),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let script = Script::answering(&[]);
    deliver(&w, &script).await;
    assert_eq!(script.sent().len(), 1, "two jobs, one mail");
    assert_eq!(row(&w, first.id).await.status, "SENT");

    // A lost job: the row waits far past its time; the collector queues it again, once.
    notice(&w, NotificationKind::ApprovalWaiting, &w.hr).await;
    collect(&w).await;
    let waiting = last_row(&w).await;
    as_worker(
        &w,
        "UPDATE email_outbox SET next_attempt_at = now() - interval '20 minutes' WHERE tenant_id = $1 AND id = $2",
        waiting.id,
    )
    .await;
    assert_eq!(collect(&w).await.requeued, 1);
    let script = Script::answering(&[]);
    deliver(&w, &script).await;
    assert_eq!(
        script.sent().len(),
        1,
        "the original job and the new one: one mail"
    );

    // The worker died mid-send: the row stays SENDING until the sweep says "may have been sent".
    notice(&w, NotificationKind::ApprovalWaiting, &w.hr).await;
    collect(&w).await;
    let stuck = last_row(&w).await;
    as_worker(
        &w,
        "UPDATE email_outbox SET status = 'SENDING', sending_since = now() - interval '20 minutes' \
         WHERE tenant_id = $1 AND id = $2",
        stuck.id,
    )
    .await;
    assert_eq!(collect(&w).await.stale, 1);
    let script = Script::answering(&[]);
    deliver(&w, &script).await;
    assert!(script.sent().is_empty(), "never sent again by the system");
    let stuck = row(&w, stuck.id).await;
    assert_eq!(stuck.status, "OUTCOME_UNKNOWN");
    assert_eq!(stuck.last_result.as_deref(), Some("WORKER_STOPPED"));
}

/// E10 + D1, one row per SMTP phase and reply class: the state, the code, whether it is tried again
/// (and when), with the in-app notice untouched.
#[tokio::test]
async fn every_delivery_outcome_ends_in_its_e10_state() {
    let w = world().await;
    struct Case {
        outcome: SendOutcome,
        status: &'static str,
        result: Option<&'static str>,
        code: Option<i16>,
        retry_in_seconds: Option<f64>,
    }
    let case = |outcome, status, result, code, retry_in_seconds| Case {
        outcome,
        status,
        result,
        code,
        retry_in_seconds,
    };
    let connect = SendOutcome::Refused {
        phase: SmtpPhase::Connect,
        code: None,
        permanent: false,
        enhanced: None,
    };
    let tls = SendOutcome::Refused {
        phase: SmtpPhase::Tls,
        code: None,
        permanent: false,
        enhanced: None,
    };
    let table = [
        case(SendOutcome::Accepted, "SENT", None, None, None),
        case(connect, "QUEUED", Some("CONNECT_FAILED"), None, Some(60.0)),
        case(tls, "QUEUED", Some("TLS_FAILED"), None, Some(60.0)),
        case(
            refused(SmtpPhase::Auth, 454),
            "QUEUED",
            Some("TEMPORARY_REFUSAL"),
            Some(454),
            Some(60.0),
        ),
        case(
            refused(SmtpPhase::Mail, 451),
            "QUEUED",
            Some("TEMPORARY_REFUSAL"),
            Some(451),
            Some(60.0),
        ),
        case(
            refused(SmtpPhase::Rcpt, 450),
            "QUEUED",
            Some("TEMPORARY_REFUSAL"),
            Some(450),
            Some(60.0),
        ),
        case(
            refused(SmtpPhase::Data, 421),
            "QUEUED",
            Some("TEMPORARY_REFUSAL"),
            Some(421),
            Some(60.0),
        ),
        case(
            refused(SmtpPhase::Mail, 550),
            "FAILED",
            Some("SENDER_REFUSED"),
            Some(550),
            None,
        ),
        case(
            refused(SmtpPhase::Data, 554),
            "FAILED",
            Some("MESSAGE_REFUSED"),
            Some(554),
            None,
        ),
        // The server had the content and answered "not now": definite, but not tried again (D1).
        case(
            refused(SmtpPhase::Content, 451),
            "FAILED",
            Some("TEMPORARY_REFUSAL"),
            Some(451),
            None,
        ),
        case(
            refused(SmtpPhase::Content, 552),
            "FAILED",
            Some("MESSAGE_REFUSED"),
            Some(552),
            None,
        ),
        case(
            SendOutcome::OutcomeUnknown,
            "OUTCOME_UNKNOWN",
            Some("CONNECTION_LOST"),
            None,
            None,
        ),
    ];
    for case in table {
        notice(&w, NotificationKind::ApprovalWaiting, &w.hr).await;
        collect(&w).await;
        let script = Script::answering(&[case.outcome]);
        deliver(&w, &script).await;
        assert_eq!(script.sent().len(), 1);
        let row = last_row(&w).await;
        let label = format!("{:?}", case.outcome);
        assert_eq!(row.status, case.status, "{label}");
        assert_eq!(row.last_result.as_deref(), case.result, "{label}");
        assert_eq!(row.smtp_code, case.code, "{label}");
        assert_eq!(row.attempts, 1, "{label}");
        match case.retry_in_seconds {
            Some(wait) => {
                let retry_in = row.retry_in.unwrap();
                assert!(
                    (wait - 5.0..=wait).contains(&retry_in),
                    "{label}: {retry_in}"
                );
            }
            None => assert_eq!(row.retry_in, None, "{label}"),
        }
        assert_eq!(row.sent, case.status == "SENT", "{label}");
    }
    // The in-app notices are all there, whatever the mail did.
    let mut tx = w.db.app_worker().begin_tenant(&w.tenant).await.unwrap();
    let notices: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM notifications WHERE tenant_id = $1 AND recipient_membership_id = $2 \
           AND kind <> 'EMAIL_DELIVERY_FAILING'",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.hr.membership_id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(notices, 12);
}

/// D1 end to end: a refused connect waits, the next attempt is sent; after the sixth refusal the mail
/// is FAILED; a forbidden address is final at once.
#[tokio::test]
async fn a_refusal_before_the_content_is_tried_again_until_the_last_wait() {
    let w = world().await;
    let connect = SendOutcome::Refused {
        phase: SmtpPhase::Connect,
        code: None,
        permanent: false,
        enhanced: None,
    };
    notice(&w, NotificationKind::LetterReady, &w.staff).await;
    collect(&w).await;
    deliver(&w, &Script::answering(&[connect])).await;
    let first = last_row(&w).await;
    assert_eq!((first.status.as_str(), first.attempts), ("QUEUED", 1));
    // Its time comes (the queued retry job is in the future, so the lost-job sweep stands in for it).
    as_worker(
        &w,
        "UPDATE email_outbox SET next_attempt_at = now() - interval '20 minutes' WHERE tenant_id = $1 AND id = $2",
        first.id,
    )
    .await;
    collect(&w).await;
    let script = Script::answering(&[]);
    deliver(&w, &script).await;
    let again = row(&w, first.id).await;
    assert_eq!((again.status.as_str(), again.attempts), ("SENT", 2));
    assert_eq!(script.sent().len(), 1);

    // The sixth attempt is the last: FAILED, no next one.
    notice(&w, NotificationKind::LetterReady, &w.staff).await;
    collect(&w).await;
    let last = last_row(&w).await;
    as_worker(
        &w,
        "UPDATE email_outbox SET attempts = 5 WHERE tenant_id = $1 AND id = $2",
        last.id,
    )
    .await;
    deliver(&w, &Script::answering(&[connect])).await;
    let last = row(&w, last.id).await;
    assert_eq!((last.status.as_str(), last.attempts), ("FAILED", 6));
    assert_eq!(last.last_result.as_deref(), Some("CONNECT_FAILED"));
    assert_eq!(last.retry_in, None);
}

/// q752-3: a second job for a row that waits for its next attempt (a re-queued duplicate, or the job left
/// over after an early claim) does not claim it: no attempt is used and no D1 wait is skipped.
#[tokio::test]
async fn a_duplicate_job_leaves_a_waiting_row_until_its_time() {
    let w = world().await;
    let connect = SendOutcome::Refused {
        phase: SmtpPhase::Connect,
        code: None,
        permanent: false,
        enhanced: None,
    };
    notice(&w, NotificationKind::LetterReady, &w.staff).await;
    collect(&w).await;
    deliver(&w, &Script::answering(&[connect])).await;
    let first = last_row(&w).await;
    assert_eq!((first.status.as_str(), first.attempts), ("QUEUED", 1));
    assert!(first.retry_in.is_some_and(|wait| wait > 30.0), "{first:?}");
    let mut tx = w.db.app_worker().begin_tenant(&w.tenant).await.unwrap();
    jobs::enqueue(
        &mut tx,
        jobs::NewJob::new(DELIVER_JOB, serde_json::json!({ "outbox_id": first.id })),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let script = Script::answering(&[]);
    deliver(&w, &script).await;
    assert_eq!(script.sent().len(), 0, "inside the wait nothing is sent");
    let waiting = row(&w, first.id).await;
    assert_eq!((waiting.status.as_str(), waiting.attempts), ("QUEUED", 1));
    assert!(
        waiting.retry_in.is_some_and(|wait| wait > 0.0),
        "{waiting:?}"
    );

    // Its time comes: the next job sends it as the second attempt.
    as_worker(
        &w,
        "UPDATE email_outbox SET next_attempt_at = now() - interval '20 minutes' WHERE tenant_id = $1 AND id = $2",
        first.id,
    )
    .await;
    collect(&w).await;
    let script = Script::answering(&[]);
    deliver(&w, &script).await;
    let sent = row(&w, first.id).await;
    assert_eq!((sent.status.as_str(), sent.attempts), ("SENT", 2));
    assert_eq!(script.sent().len(), 1);
}

/// s752-4: the member's choice is read again when the mail goes out. Who switched e-mail off or muted the
/// kind between the collector and the send gets no optional notice (SKIPPED KIND_OFF); a mandatory kind
/// still goes, and a member who moved to a digest still gets the notice already queued for him.
#[tokio::test]
async fn a_choice_made_after_the_collector_is_followed_at_the_send() {
    let w = world().await;
    let off = staff(&w.db, w.tenant).await;
    let muting = staff(&w.db, w.tenant).await;
    let daily = staff(&w.db, w.tenant).await;
    let both = staff(&w.db, w.tenant).await;
    for who in [&off, &muting, &daily] {
        notice(&w, NotificationKind::LetterReady, who).await;
    }
    notice(&w, NotificationKind::ApprovalWaiting, &off).await;
    notice(&w, NotificationKind::ApprovalWaiting, &both).await;
    notice(&w, NotificationKind::LetterReady, &both).await;
    assert_eq!(collect(&w).await.mails, 4);
    choose(&w, &off, EmailMode::Off, &[], "AR").await;
    choose(&w, &muting, EmailMode::Instant, &["LETTER_READY"], "AR").await;
    choose(&w, &daily, EmailMode::Daily, &[], "AR").await;
    choose(&w, &both, EmailMode::Instant, &["LETTER_READY"], "AR").await;
    let script = Script::answering(&[]);
    deliver(&w, &script).await;
    let after = rows(&w, &w.tenant).await;
    let of = |who: &Principal| {
        after
            .iter()
            .find(|row| row.membership_id == who.membership_id)
            .map(|row| (row.status.clone(), row.last_result.clone()))
            .unwrap()
    };
    // OFF keeps the mandatory kind of his mail: it is sent, without the letter.
    assert_eq!(of(&off).0, "SENT");
    assert_eq!(
        of(&muting),
        ("SKIPPED".to_owned(), Some("KIND_OFF".to_owned()))
    );
    assert_eq!(of(&daily).0, "SENT");
    assert_eq!(of(&both).0, "SENT");
    assert_eq!(script.sent().len(), 3);

    // All of an OFF member's mail was optional: nothing goes.
    choose(&w, &off, EmailMode::Instant, &[], "AR").await;
    notice(&w, NotificationKind::LetterReady, &off).await;
    collect(&w).await;
    choose(&w, &off, EmailMode::Off, &[], "AR").await;
    let script = Script::answering(&[]);
    deliver(&w, &script).await;
    assert_eq!(script.sent().len(), 0);
    let skipped = last_row(&w).await;
    assert_eq!(skipped.membership_id, off.membership_id);
    assert_eq!(
        (skipped.status.as_str(), skipped.last_result.as_deref()),
        ("SKIPPED", Some("KIND_OFF"))
    );
}

/// E10 + s752-1: a server-wide refusal at RCPT (5.7.1 relaying denied, or a 550 without an enhanced
/// status) fails the mail and suppresses nothing; a 5xx about the mailbox itself (5.1.1) fails it and
/// suppresses the address: the next mail to the member is SUPPRESSED without a connection; HR clears
/// it and he is mailed again. HR can also mark a member.
#[tokio::test]
async fn a_permanent_refusal_of_the_address_suppresses_it_until_hr_clears_it() {
    let w = world().await;
    let hr = caller(&w.hr);
    for policy in [
        refused_with(SmtpPhase::Rcpt, 550, "5.7.1 Relaying denied"),
        refused(SmtpPhase::Rcpt, 550),
    ] {
        notice(&w, NotificationKind::LetterReady, &w.staff).await;
        collect(&w).await;
        deliver(&w, &Script::answering(&[policy])).await;
        let failed = last_row(&w).await;
        assert_eq!(failed.status, "FAILED");
        assert_eq!(failed.last_result.as_deref(), Some("RECIPIENT_REFUSED"));
        let listed = log::suppressions(w.db.app_user(), &NoMemberNames, &hr)
            .await
            .unwrap();
        assert!(listed.items.is_empty(), "{policy:?} suppressed nothing");
    }

    notice(&w, NotificationKind::LetterReady, &w.staff).await;
    collect(&w).await;
    deliver(
        &w,
        &Script::answering(&[refused_with(
            SmtpPhase::Rcpt,
            550,
            "5.1.1 <user>: no such user",
        )]),
    )
    .await;
    let failed = last_row(&w).await;
    assert_eq!(failed.status, "FAILED");
    assert_eq!(failed.last_result.as_deref(), Some("RECIPIENT_REFUSED"));
    let listed = log::suppressions(w.db.app_user(), &NoMemberNames, &hr)
        .await
        .unwrap();
    assert_eq!(listed.items.len(), 1);
    assert_eq!(listed.items[0].membership_id, w.staff.membership_id);

    notice(&w, NotificationKind::LetterReady, &w.staff).await;
    collect(&w).await;
    let script = Script::answering(&[]);
    deliver(&w, &script).await;
    assert!(script.sent().is_empty());
    let suppressed = last_row(&w).await;
    assert_eq!(suppressed.status, "SUPPRESSED");
    assert_eq!(
        suppressed.last_result.as_deref(),
        Some("ADDRESS_SUPPRESSED")
    );

    let meta = RequestMeta::default();
    log::unsuppress(w.db.app_user(), &hr, &meta, w.staff.membership_id)
        .await
        .unwrap();
    let again = log::unsuppress(w.db.app_user(), &hr, &meta, w.staff.membership_id)
        .await
        .unwrap_err();
    assert_eq!(again.code, ErrorCode::NotFound);
    notice(&w, NotificationKind::LetterReady, &w.staff).await;
    collect(&w).await;
    let script = Script::answering(&[]);
    deliver(&w, &script).await;
    assert_eq!(script.sent().len(), 1);

    // HR marks him (twice: one row), the next mail is SUPPRESSED.
    let input = EmailSuppressionInput {
        membership_id: w.staff.membership_id,
    };
    for _ in 0..2 {
        let marked = log::suppress(w.db.app_user(), &NoMemberNames, &hr, &meta, input)
            .await
            .unwrap();
        assert_eq!(marked.items.len(), 1);
    }
    notice(&w, NotificationKind::LetterReady, &w.staff).await;
    collect(&w).await;
    deliver(&w, &Script::answering(&[])).await;
    assert_eq!(last_row(&w).await.status, "SUPPRESSED");
    let unknown = log::suppress(
        w.db.app_user(),
        &NoMemberNames,
        &hr,
        &meta,
        EmailSuppressionInput {
            membership_id: Uuid::now_v7(),
        },
    )
    .await
    .unwrap_err();
    assert_eq!(unknown.code, ErrorCode::NotFound);
}

/// E10: a 5xx to AUTH fails the mail and pauses the company: no new mails are collected and a queued
/// one fails without a connection, until HR saves the settings again.
#[tokio::test]
async fn a_refused_sign_in_pauses_sending_until_the_settings_are_saved_again() {
    let w = world().await;
    notice(&w, NotificationKind::ApprovalWaiting, &w.hr).await;
    notice(&w, NotificationKind::LetterReady, &w.staff).await;
    collect(&w).await;
    let script = Script::answering(&[refused(SmtpPhase::Auth, 535)]);
    deliver(&w, &script).await;
    // The first mail met the refusal; the second one found the company paused.
    assert_eq!(script.sent().len(), 1);
    let results: Vec<(String, Option<String>)> = rows(&w, &w.tenant)
        .await
        .into_iter()
        .map(|row| (row.status, row.last_result))
        .collect();
    assert!(results.contains(&("FAILED".to_owned(), Some("AUTH_FAILED".to_owned()))));
    assert!(results.contains(&("FAILED".to_owned(), Some("SENDING_PAUSED".to_owned()))));
    let state = settings::get(w.db.app_user(), &caller(&w.hr))
        .await
        .unwrap()
        .smtp
        .unwrap()
        .transport_state;
    assert_eq!(state, TransportState::AuthFailed);

    notice(&w, NotificationKind::ApprovalWaiting, &w.hr).await;
    assert_eq!(collect(&w).await.mails, 0, "paused");
    // HR saves the same server again: sending resumes with the waiting notice.
    enable(&w, &w.hr, true).await;
    let state = settings::get(w.db.app_user(), &caller(&w.hr))
        .await
        .unwrap()
        .smtp
        .unwrap()
        .transport_state;
    assert_eq!(state, TransportState::Untested);
    assert_eq!(collect(&w).await.mails, 1);
    let script = Script::answering(&[]);
    deliver(&w, &script).await;
    assert_eq!(script.sent().len(), 1);
}

/// E2 + E3: a member who left is SKIPPED (the door gives no address); OFF members get only the
/// mandatory kinds; a muted kind and a kind the company does not send stay in-app; DAILY members get
/// the mandatory kinds at once and wait for the digest for the rest; notices from before e-mail was
/// switched on are never mailed.
#[tokio::test]
async fn who_gets_which_mail() {
    let w = world().await;
    let off = staff(&w.db, w.tenant).await;
    let muting = staff(&w.db, w.tenant).await;
    let daily = staff(&w.db, w.tenant).await;
    let choose = |mode, muted: &[&str]| MyEmailPreferencesUpdate {
        language: None,
        mode,
        muted_kinds: muted.iter().map(|code| (*code).to_owned()).collect(),
    };
    for (who, input) in [
        (&off, choose(EmailMode::Off, &[])),
        (&muting, choose(EmailMode::Instant, &["LETTER_READY"])),
        (&daily, choose(EmailMode::Daily, &[])),
    ] {
        preferences::update(w.db.app_user(), &caller(who), &input)
            .await
            .unwrap();
    }
    for who in [&off, &muting, &daily] {
        notice(&w, NotificationKind::ApprovalWaiting, who).await;
        notice(&w, NotificationKind::LetterReady, who).await;
    }
    // Not sent by the company (switched off in its list), and not an e-mail kind at all.
    notice(&w, NotificationKind::TaskOverdue, &w.staff).await;
    notice(&w, NotificationKind::BankAccountChanged, &w.staff).await;
    collect(&w).await;
    let queued = rows(&w, &w.tenant).await;
    let counts_of = |who: &Principal| {
        queued
            .iter()
            .find(|row| row.membership_id == who.membership_id)
            .map(|row| row.kind_counts.clone())
    };
    assert_eq!(
        counts_of(&off),
        Some(serde_json::json!({"APPROVAL_WAITING": 1}))
    );
    assert_eq!(
        counts_of(&muting),
        Some(serde_json::json!({"APPROVAL_WAITING": 1}))
    );
    assert_eq!(
        counts_of(&daily),
        Some(serde_json::json!({"APPROVAL_WAITING": 1})),
        "the approval at once, the letter in the digest (slice 3)"
    );
    assert_eq!(counts_of(&w.staff), None);
    assert_eq!(queued.len(), 3);

    // A member who left before the mail went out.
    notice(&w, NotificationKind::LetterReady, &w.staff).await;
    collect(&w).await;
    set_membership_status(w.db.app_user(), &w.staff, "suspended").await;
    let script = Script::answering(&[]);
    deliver(&w, &script).await;
    assert_eq!(script.sent().len(), 3);
    let skipped = last_row(&w).await;
    assert_eq!(skipped.membership_id, w.staff.membership_id);
    assert_eq!(skipped.status, "SKIPPED");
    assert_eq!(skipped.last_result.as_deref(), Some("NOT_ACTIVE"));

    // Notices before `since` (e-mail switched on later) are never collected.
    let mut tx = w.db.app_worker().begin_tenant(&w.tenant).await.unwrap();
    let later = collect_once(&mut tx, Utc::now() + Duration::hours(1))
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(later.mails, 0);
}

/// The log for HR: filters, the test mail is in it, "send again" only for a failed or unknown mail and
/// once, the summary line; staff are refused; another company's ids are unknown.
#[tokio::test]
async fn the_log_lists_resends_and_sums_up_for_hr_only() {
    let w = world().await;
    let hr = caller(&w.hr);
    let meta = RequestMeta::default();
    // HR's mail is sent, the staff member's may have been (two rounds: the order is fixed).
    notice(&w, NotificationKind::ApprovalWaiting, &w.hr).await;
    collect(&w).await;
    deliver(&w, &Script::answering(&[SendOutcome::Accepted])).await;
    notice(&w, NotificationKind::LetterReady, &w.staff).await;
    collect(&w).await;
    deliver(&w, &Script::answering(&[SendOutcome::OutcomeUnknown])).await;
    let queued = test_mail::request(w.db.app_user(), &hr, &meta)
        .await
        .unwrap();
    deliver(
        &w,
        &Script::answering(&[refused_with(
            SmtpPhase::Rcpt,
            551,
            "5.1.6 mailbox has moved",
        )]),
    )
    .await;

    let page = PageRequest::new(Some(50), None).unwrap();
    let all = log::list(
        w.db.app_user(),
        &NoMemberNames,
        &hr,
        EmailLogFilter::default(),
        &page,
    )
    .await
    .unwrap();
    assert_eq!(all.items.len(), 3);
    assert_eq!(all.items[0].id, queued.outbox_id, "newest first");
    assert_eq!(all.items[0].purpose, EmailPurpose::Test);
    assert!(!all.items[0].resendable, "a test mail is not sent again");
    let only_unknown = log::list(
        w.db.app_user(),
        &NoMemberNames,
        &hr,
        EmailLogFilter {
            status: Some(EmailStatus::OutcomeUnknown),
            purpose: Some(EmailPurpose::Notice),
            ..EmailLogFilter::default()
        },
        &page,
    )
    .await
    .unwrap();
    assert_eq!(only_unknown.items.len(), 1);
    let unknown = &only_unknown.items[0];
    assert!(unknown.resendable);
    assert_eq!(unknown.last_result.as_deref(), Some("CONNECTION_LOST"));
    // Paging: one at a time, the cursor goes on.
    let one = PageRequest::new(Some(1), None).unwrap();
    let first = log::list(
        w.db.app_user(),
        &NoMemberNames,
        &hr,
        EmailLogFilter::default(),
        &one,
    )
    .await
    .unwrap();
    let next = PageRequest::new(Some(1), first.page.next_cursor().map(str::to_owned)).unwrap();
    let second = log::list(
        w.db.app_user(),
        &NoMemberNames,
        &hr,
        EmailLogFilter::default(),
        &next,
    )
    .await
    .unwrap();
    assert_eq!(second.items[0].id, all.items[1].id);
    let tomorrow = CivilDate::from_naive((Utc::now() + Duration::days(2)).date_naive());
    let none = log::list(
        w.db.app_user(),
        &NoMemberNames,
        &hr,
        EmailLogFilter {
            from: Some(tomorrow),
            ..EmailLogFilter::default()
        },
        &page,
    )
    .await
    .unwrap();
    assert!(none.items.is_empty());

    // Send again: once; a sent mail is not resendable; an unknown id is a 404.
    let resent = log::resend(w.db.app_user(), &hr, &meta, unknown.id)
        .await
        .unwrap();
    let twice = log::resend(w.db.app_user(), &hr, &meta, unknown.id)
        .await
        .unwrap_err();
    assert_eq!(twice.details[0].code, "ALREADY_RESENT");
    let sent_id = all
        .items
        .iter()
        .find(|item| item.status == EmailStatus::Sent)
        .unwrap()
        .id;
    let not = log::resend(w.db.app_user(), &hr, &meta, sent_id)
        .await
        .unwrap_err();
    assert_eq!(
        (not.code, not.details[0].code.as_str()),
        (ErrorCode::Conflict, "NOT_RESENDABLE")
    );
    let missing = log::resend(w.db.app_user(), &hr, &meta, Uuid::now_v7())
        .await
        .unwrap_err();
    assert_eq!(missing.code, ErrorCode::NotFound);
    let script = Script::answering(&[]);
    deliver(&w, &script).await;
    assert_eq!(script.sent().len(), 1);
    let again = row(&w, resent.outbox_id).await;
    assert_eq!(again.status, "SENT");
    assert!(
        script.sent()[0]
            .message_id
            .contains(&resent.outbox_id.to_string()),
        "a new Message-ID"
    );

    let summary = log::summary(w.db.app_user(), &hr).await.unwrap();
    assert_eq!(summary.members, 2);
    assert_eq!(summary.members_off, 0);
    assert_eq!(
        summary.suppressed, 1,
        "the test mail's 551 suppressed hr's address"
    );
    assert_eq!(
        (
            summary.last_24h.sent,
            summary.last_24h.failed,
            summary.last_24h.unknown
        ),
        (2, 1, 1)
    );

    // Staff may not read or change any of it.
    let staff = caller(&w.staff);
    let refused_codes = [
        log::list(
            w.db.app_user(),
            &NoMemberNames,
            &staff,
            EmailLogFilter::default(),
            &page,
        )
        .await
        .map(|_| ())
        .unwrap_err()
        .code,
        log::summary(w.db.app_user(), &staff)
            .await
            .map(|_| ())
            .unwrap_err()
            .code,
        log::suppressions(w.db.app_user(), &NoMemberNames, &staff)
            .await
            .map(|_| ())
            .unwrap_err()
            .code,
        log::resend(w.db.app_user(), &staff, &meta, unknown.id)
            .await
            .map(|_| ())
            .unwrap_err()
            .code,
        log::unsuppress(w.db.app_user(), &staff, &meta, w.hr.membership_id)
            .await
            .unwrap_err()
            .code,
    ];
    assert!(
        refused_codes
            .iter()
            .all(|code| *code == ErrorCode::Forbidden)
    );
}

/// Isolation: another company's collector never sees these notices, its HR sees none of these rows,
/// and every id of this company is unknown to it (404).
#[tokio::test]
async fn another_company_sees_and_changes_nothing() {
    let w = world().await;
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let other_hr = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        other,
        DefaultRole::HrAdmin,
    )
    .await;
    enable(&w, &other_hr, true).await;
    notice(&w, NotificationKind::LetterReady, &w.staff).await;
    collect(&w).await;
    deliver(&w, &Script::answering(&[SendOutcome::OutcomeUnknown])).await;
    let ours = last_row(&w).await;
    log::suppress(
        w.db.app_user(),
        &NoMemberNames,
        &caller(&w.hr),
        &RequestMeta::default(),
        EmailSuppressionInput {
            membership_id: w.staff.membership_id,
        },
    )
    .await
    .unwrap();

    let mut tx = w.db.app_worker().begin_tenant(&other).await.unwrap();
    assert_eq!(
        collect_once(&mut tx, w.since).await.unwrap(),
        Collected::default()
    );
    tx.commit().await.unwrap();
    assert!(rows(&w, &other).await.is_empty());

    let theirs = caller(&other_hr);
    let meta = RequestMeta::default();
    let page = PageRequest::new(Some(50), None).unwrap();
    let listed = log::list(
        w.db.app_user(),
        &NoMemberNames,
        &theirs,
        EmailLogFilter::default(),
        &page,
    )
    .await
    .unwrap();
    assert!(listed.items.is_empty());
    assert!(
        log::suppressions(w.db.app_user(), &NoMemberNames, &theirs)
            .await
            .unwrap()
            .items
            .is_empty()
    );
    assert_eq!(
        log::resend(w.db.app_user(), &theirs, &meta, ours.id)
            .await
            .unwrap_err()
            .code,
        ErrorCode::NotFound
    );
    assert_eq!(
        log::unsuppress(w.db.app_user(), &theirs, &meta, w.staff.membership_id)
            .await
            .unwrap_err()
            .code,
        ErrorCode::NotFound
    );
    assert_eq!(
        log::suppress(
            w.db.app_user(),
            &NoMemberNames,
            &theirs,
            &meta,
            EmailSuppressionInput {
                membership_id: w.staff.membership_id,
            },
        )
        .await
        .unwrap_err()
        .code,
        ErrorCode::NotFound
    );
    let summary = log::summary(w.db.app_user(), &theirs).await.unwrap();
    assert_eq!(
        (
            summary.members,
            summary.suppressed,
            summary.last_24h.unknown
        ),
        (1, 0, 0)
    );
    // Ours are untouched.
    assert_eq!(row(&w, ours.id).await.status, "OUTCOME_UNKNOWN");
}

/// Whether the company's schedule `name` is on (None = no such schedule).
async fn schedule_enabled(w: &World, name: &str) -> Option<bool> {
    let mut tx = w.db.app_worker().begin_tenant(&w.tenant).await.unwrap();
    let enabled: Option<bool> =
        sqlx::query_scalar("SELECT enabled FROM job_schedules WHERE tenant_id = $1 AND name = $2")
            .bind(w.tenant.tenant_id.as_uuid())
            .bind(name)
            .fetch_optional(&mut *tx)
            .await
            .unwrap();
    tx.commit().await.unwrap();
    enabled
}

/// Switching e-mail on creates the per-minute collector and the digest schedule, switching it off
/// disables both; a company switched on before slice 3 (no digest schedule) gets it from the collector.
#[tokio::test]
async fn the_collector_and_the_digest_follow_the_on_switch() {
    let w = world().await;
    const NAMES: [&str; 2] = ["alerts.email.collect", "alerts.email.digest"];
    for name in NAMES {
        assert_eq!(schedule_enabled(&w, name).await, Some(true), "{name}");
    }
    enable(&w, &w.hr, false).await;
    for name in NAMES {
        assert_eq!(schedule_enabled(&w, name).await, Some(false), "{name}");
    }
    enable(&w, &w.hr, true).await;
    for name in NAMES {
        assert_eq!(schedule_enabled(&w, name).await, Some(true), "{name}");
    }

    let mut owner = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    sqlx::query("DELETE FROM job_schedules WHERE tenant_id = $1 AND name = 'alerts.email.digest'")
        .bind(w.tenant.tenant_id.as_uuid())
        .execute(&mut *owner)
        .await
        .unwrap();
    owner.commit().await.unwrap();
    assert_eq!(schedule_enabled(&w, "alerts.email.digest").await, None);
    collect(&w).await;
    assert_eq!(
        schedule_enabled(&w, "alerts.email.digest").await,
        Some(true)
    );
}

// ---- Slice 3: the daily and weekly digest ----

/// The company zone of the test (`general.timezone` default) and its digest settings (07:00, Sunday).
fn windows_at(now: DateTime<Utc>) -> DigestWindows {
    DigestWindows::at(now, &company_zone("Asia/Riyadh"), 7, 0).unwrap()
}

/// Moves every notice of `who` to `at` (a notice of an earlier period). Only the table owner may.
async fn backdate(w: &World, who: &Principal, at: DateTime<Utc>) {
    let mut owner = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE notifications SET created_at = $3 WHERE tenant_id = $1 AND recipient_membership_id = $2",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(who.membership_id)
    .bind(at)
    .execute(&mut *owner)
    .await
    .unwrap();
    owner.commit().await.unwrap();
}

/// A digest run at `now`, with e-mail on for a month (so backdated notices count).
async fn digest(w: &World, now: DateTime<Utc>) -> Digested {
    let mut tx = w.db.app_worker().begin_tenant(&w.tenant).await.unwrap();
    let done = digest_once(&mut tx, now - Duration::days(30), now)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    done
}

async fn choose(w: &World, who: &Principal, mode: EmailMode, muted: &[&str], language: &str) {
    let input: MyEmailPreferencesUpdate = serde_json::from_value(serde_json::json!({
        "language": language,
        "mode": mode,
        "muted_kinds": muted,
    }))
    .unwrap();
    preferences::update(w.db.app_user(), &caller(who), &input)
        .await
        .unwrap();
}

fn digest_rows_of(rows: &[Row], who: &Principal) -> Vec<Row> {
    rows.iter()
        .filter(|row| row.membership_id == who.membership_id && row.purpose == "DIGEST")
        .cloned()
        .collect()
}

/// T-0280 S1: a notice written for the app only is in no instant mail and in no digest; the others still are.
#[tokio::test]
async fn a_notice_for_the_app_only_never_goes_by_mail() {
    let w = world().await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    for (kind, sent) in [
        (NotificationKind::LetterReady, true),
        (NotificationKind::TaskOverdue, false),
    ] {
        assert_eq!(settings::sends(&mut tx, kind).await.unwrap(), sent);
    }
    tx.commit().await.unwrap();
    let daily = staff(&w.db, w.tenant).await;
    choose(&w, &daily, EmailMode::Daily, &[], "EN").await;
    let to = [w.staff.membership_id, daily.membership_id];
    let mut tx = w.db.app_worker().begin_tenant(&w.tenant).await.unwrap();
    for by_email in [false, true] {
        let notice = Notice::new(
            NotificationKind::LetterReady,
            EntityType::ApprovalRequest,
            Uuid::now_v7(),
        )
        .by_email(by_email);
        assert_eq!(alerts::notify(&mut tx, &notice, &to).await.unwrap(), 2);
    }
    tx.commit().await.unwrap();

    let collected = collect(&w).await;
    assert_eq!((collected.mails, collected.notices), (1, 1));
    let now = Utc::now();
    backdate(&w, &daily, windows_at(now).daily.end - Duration::hours(1)).await;
    assert_eq!(
        digest(&w, now).await,
        Digested {
            mails: 1,
            notices: 1
        }
    );
    w.db.drop_database().await;
}

/// T-0236: a notice somebody asked a mail for is mailed although the company does not mail its kind, at once or in the
/// digest, as its person chose; who switched mail off or muted the kind gets none, and the company's mail switch counts.
#[tokio::test]
async fn an_asked_mail_passes_the_kinds_of_the_company_only() {
    let w = world().await;
    let mut body = settings_body(true);
    body.kinds = serde_json::from_value(serde_json::json!([
        { "kind": "REQUEST_APPROVED", "enabled": false },
    ]))
    .unwrap();
    settings::update(
        w.db.app_user(),
        Some(&w.keyring),
        LOCAL,
        &caller(&w.hr),
        &RequestMeta::default(),
        &body,
    )
    .await
    .unwrap();
    let daily = staff(&w.db, w.tenant).await;
    choose(&w, &daily, EmailMode::Daily, &[], "EN").await;
    let off = staff(&w.db, w.tenant).await;
    choose(&w, &off, EmailMode::Off, &[], "EN").await;
    let muted = staff(&w.db, w.tenant).await;
    choose(&w, &muted, EmailMode::Instant, &["REQUEST_APPROVED"], "EN").await;
    let to = [&w.staff, &daily, &off, &muted].map(|who| who.membership_id);
    let kind = NotificationKind::RequestApproved;
    let notice =
        |asked| Notice::new(kind, EntityType::ApprovalRequest, Uuid::now_v7()).mail_asked(asked);
    let (plain, asked) = (notice(false), notice(true));
    let mut tx = w.db.app_worker().begin_tenant(&w.tenant).await.unwrap();
    for one in [&plain, &asked] {
        assert_eq!(alerts::notify(&mut tx, one, &to).await.unwrap(), 4);
    }
    tx.commit().await.unwrap();

    let collected = collect(&w).await;
    assert_eq!((collected.mails, collected.notices), (1, 1));
    let script = Script::answering(&[]);
    deliver(&w, &script).await;
    assert_eq!(script.sent().len(), 1);
    assert_eq!(last_row(&w).await.status, "SENT");
    let now = Utc::now();
    backdate(&w, &daily, windows_at(now).daily.end - Duration::hours(1)).await;
    let digested = digest(&w, now).await;
    assert_eq!((digested.mails, digested.notices), (1, 1));

    // Asked for later, about the notice they have: mailed once.
    let mut tx = w.db.app_worker().begin_tenant(&w.tenant).await.unwrap();
    for _ in 0..2 {
        let told =
            alerts::notify::told_already(&mut tx, std::slice::from_ref(&plain), &to[..1], true)
                .await
                .unwrap();
        assert!(told.contains(&to[0]));
    }
    tx.commit().await.unwrap();
    assert_eq!(collect(&w).await.mails, 1);
    assert_eq!(collect(&w).await.mails, 0);

    enable(&w, &w.hr, false).await;
    let mut tx = w.db.app_worker().begin_tenant(&w.tenant).await.unwrap();
    alerts::notify(&mut tx, &notice(true), &to).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(collect(&w).await.mails, 0);
    w.db.drop_database().await;
}

/// E5 (S3): a DAILY and a WEEKLY member each get ONE digest per period with the counts of what they did
/// not get by mail yet; the approval went at once (mandatory); a second run, or a notice that arrives
/// late in the same period, adds no second digest; the next period mails the straggler; the mails say
/// their period, link the list, and hold no private value; delivery follows the outbox rules.
#[tokio::test]
async fn one_digest_per_member_and_period() {
    let w = world().await;
    let daily = staff(&w.db, w.tenant).await;
    let weekly = staff(&w.db, w.tenant).await;
    choose(&w, &daily, EmailMode::Daily, &[], "EN").await;
    choose(&w, &weekly, EmailMode::Weekly, &[], "EN").await;
    for kind in [
        NotificationKind::LetterReady,
        NotificationKind::LetterReady,
        NotificationKind::RequestApproved,
        NotificationKind::ApprovalWaiting,
    ] {
        notice(&w, kind, &daily).await;
    }
    notice(&w, NotificationKind::LetterReady, &weekly).await;
    // The approval is mandatory: it goes now, not in the digest.
    let collected = collect(&w).await;
    assert_eq!((collected.mails, collected.notices), (1, 1));

    let now = Utc::now();
    let windows = windows_at(now);
    backdate(&w, &daily, windows.daily.end - Duration::hours(1)).await;
    backdate(&w, &weekly, windows.weekly.end - Duration::hours(1)).await;

    assert_eq!(
        digest(&w, now).await,
        Digested {
            mails: 2,
            notices: 4
        }
    );
    let all = rows(&w, &w.tenant).await;
    let to_daily = digest_rows_of(&all, &daily);
    assert_eq!(to_daily.len(), 1);
    assert_eq!(
        to_daily[0].kind_counts,
        serde_json::json!({"LETTER_READY": 2, "REQUEST_APPROVED": 1})
    );
    assert_eq!(to_daily[0].status, "QUEUED");
    assert_eq!(
        digest_rows_of(&all, &weekly)[0].kind_counts,
        serde_json::json!({"LETTER_READY": 1})
    );

    // Idempotent: a second run (a retry, a restart) and a notice that arrives late in the same period
    // add nothing.
    assert_eq!(digest(&w, now).await, Digested::default());
    notice(&w, NotificationKind::LetterReady, &daily).await;
    backdate(&w, &daily, windows.daily.end - Duration::hours(1)).await;
    assert_eq!(digest(&w, now).await, Digested::default());
    // The collector leaves a digest member's optional notices alone.
    assert_eq!(collect(&w).await.mails, 0);

    let script = Script::answering(&[]);
    deliver(&w, &script).await;
    let sent = script.sent();
    let daily_mail = sent
        .iter()
        .find(|mail| mail.message_id.contains(&to_daily[0].id.to_string()))
        .unwrap();
    assert!(
        daily_mail
            .rendered
            .subject
            .starts_with("Your daily summary"),
        "{}",
        daily_mail.rendered.subject
    );
    assert!(daily_mail.rendered.text.contains("/notifications?company="));
    assert!(!daily_mail.rendered.text.contains("/open/notifications/"));
    let weekly_mail = sent
        .iter()
        .find(|mail| mail.rendered.subject.starts_with("Your weekly summary"))
        .unwrap();
    assert!(weekly_mail.rendered.text.contains("weekly summary"));
    for mail in [daily_mail, weekly_mail] {
        for part in [
            &mail.rendered.subject,
            &mail.rendered.text,
            &mail.rendered.html,
        ] {
            let lower = part.to_lowercase();
            for marker in MARKERS {
                assert!(!lower.contains(&marker.to_lowercase()), "{marker} leaked");
            }
        }
    }
    for row in digest_rows_of(&rows(&w, &w.tenant).await, &daily) {
        assert_eq!((row.status.as_str(), row.attempts), ("SENT", 1));
        assert_eq!(row.language.as_deref(), Some("EN"));
    }

    // The next period: the late notice goes in the next daily digest; the weekly member has nothing new.
    let next = digest(&w, now + Duration::days(1)).await;
    assert_eq!(
        next,
        Digested {
            mails: 1,
            notices: 1
        }
    );
    let to_daily = digest_rows_of(&rows(&w, &w.tenant).await, &daily);
    assert_eq!(to_daily.len(), 2);
    assert_eq!(
        to_daily[1].kind_counts,
        serde_json::json!({"LETTER_READY": 1})
    );
}

/// E3 + E5 (S3): the choices are read when the digest is built — a muted kind, a member who chose OFF,
/// a member back on INSTANT (the collector mails what waited) — an empty period writes nothing, a notice
/// of the current period waits for the next digest, a waiting mandatory notice goes in the digest, and a
/// member who left is SKIPPED at delivery. A paused company builds nothing.
#[tokio::test]
async fn the_digest_follows_the_choices_at_build_time() {
    let w = world().await;
    let muting = staff(&w.db, w.tenant).await;
    let gone_off = staff(&w.db, w.tenant).await;
    let back_instant = staff(&w.db, w.tenant).await;
    let late = staff(&w.db, w.tenant).await;
    let left = staff(&w.db, w.tenant).await;
    let waiting = staff(&w.db, w.tenant).await;
    for who in [&muting, &gone_off, &back_instant, &late, &left, &waiting] {
        choose(&w, who, EmailMode::Daily, &[], "AR").await;
    }
    choose(&w, &muting, EmailMode::Daily, &["LETTER_READY"], "AR").await;
    for who in [&muting, &gone_off, &back_instant, &left] {
        notice(&w, NotificationKind::LetterReady, who).await;
    }
    notice(&w, NotificationKind::ApprovalWaiting, &waiting).await;
    let now = Utc::now();
    let end = windows_at(now).daily.end;
    // Created after the period's digest time: it belongs to the next period.
    notice(&w, NotificationKind::LetterReady, &late).await;
    for who in [&muting, &gone_off, &back_instant, &left, &waiting] {
        backdate(&w, who, end - Duration::minutes(30)).await;
    }
    choose(&w, &gone_off, EmailMode::Off, &[], "AR").await;
    choose(&w, &back_instant, EmailMode::Instant, &[], "AR").await;

    // Paused (refused sign-in): nothing is built; the notices wait.
    let mut tx = w.db.app_worker().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE email_transports SET transport_state = 'AUTH_FAILED' WHERE tenant_id = $1")
        .bind(w.tenant.tenant_id.as_uuid())
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(digest(&w, now).await, Digested::default());
    enable(&w, &w.hr, true).await;

    // Back on INSTANT: the next collect mails the letter that waited (within the 24 h of the collector).
    let mut tx = w.db.app_worker().begin_tenant(&w.tenant).await.unwrap();
    let collected = collect_once(&mut tx, now - Duration::days(30))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let back_rows: Vec<Row> = rows(&w, &w.tenant)
        .await
        .into_iter()
        .filter(|row| row.membership_id == back_instant.membership_id)
        .collect();
    if now - (end - Duration::minutes(30)) < Duration::hours(24) {
        assert_eq!(collected.mails, 2, "back on INSTANT + the waiting approval");
        assert_eq!(back_rows.len(), 1);
        assert_eq!(back_rows[0].purpose, "NOTICE");
    }

    let done = digest(&w, now).await;
    let all = rows(&w, &w.tenant).await;
    // Muted kind and OFF: no row at all (an empty period sends nothing); the late notice waits.
    for who in [&muting, &gone_off, &late, &back_instant] {
        assert!(digest_rows_of(&all, who).is_empty());
    }
    assert_eq!(digest_rows_of(&all, &left).len(), 1);
    // The approval went by the collector above when it was within its 24 h; else it is in the digest.
    let waiting_digest = digest_rows_of(&all, &waiting);
    assert_eq!(done.mails, 1 + u32::try_from(waiting_digest.len()).unwrap());

    // The member left before the mail went out: SKIPPED, never sent.
    set_membership_status(w.db.app_user(), &left, "suspended").await;
    let script = Script::answering(&[]);
    deliver(&w, &script).await;
    let to_left = digest_rows_of(&rows(&w, &w.tenant).await, &left);
    assert_eq!(to_left[0].status, "SKIPPED");
    assert_eq!(to_left[0].last_result.as_deref(), Some("NOT_ACTIVE"));

    // The late notice (this period) goes in the next daily digest.
    let next = digest(&w, now + Duration::days(1)).await;
    assert_eq!(next.mails, 1);
    assert_eq!(
        digest_rows_of(&rows(&w, &w.tenant).await, &late)[0].kind_counts,
        serde_json::json!({"LETTER_READY": 1})
    );
}

/// q752-1: notices that are not mailed now (left for the digest, optional kinds of an OFF member, muted
/// kinds) never fill the collector's run limit: with more of them than one run reads, a new INSTANT notice
/// still goes out in the next run, and the skipped ones stay unmailed.
#[tokio::test]
async fn skipped_notices_never_block_a_new_instant_one() {
    let w = world().await;
    let daily = staff(&w.db, w.tenant).await;
    let off = staff(&w.db, w.tenant).await;
    let muting = staff(&w.db, w.tenant).await;
    choose(&w, &daily, EmailMode::Daily, &[], "AR").await;
    choose(&w, &off, EmailMode::Off, &[], "AR").await;
    choose(&w, &muting, EmailMode::Instant, &["LETTER_READY"], "AR").await;
    let per_member = NOTICES_PER_RUN / 3 + 1;
    let mut tx = w.db.app_worker().begin_tenant(&w.tenant).await.unwrap();
    for who in [&daily, &off, &muting] {
        sqlx::query(
            "INSERT INTO notifications (tenant_id, recipient_membership_id, kind, entity_type, entity_id, dedupe_key) \
             SELECT $1, $2, 'LETTER_READY', 'APPROVAL_REQUEST', gen_random_uuid(), 'bulk-' || g \
             FROM generate_series(1, $3) AS g",
        )
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(who.membership_id)
        .bind(per_member)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
    assert!(3 * per_member > NOTICES_PER_RUN);
    // Two runs: neither picks a skipped notice.
    assert_eq!(collect(&w).await.mails, 0);
    assert_eq!(collect(&w).await.mails, 0);

    // The new INSTANT notice is newer than every skipped one, and still goes out.
    notice(&w, NotificationKind::LetterReady, &w.staff).await;
    let done = collect(&w).await;
    assert_eq!((done.mails, done.notices), (1, 1));
    let queued = rows(&w, &w.tenant).await;
    assert_eq!(queued.len(), 1);
    assert_eq!(queued[0].membership_id, w.staff.membership_id);
}

/// The `EMAIL_DELIVERY_FAILING` notices of the transaction's company: (recipient, params, entity type,
/// entity id, employee).
async fn failing_notices(
    w: &World,
    tenant: &TenantContext,
) -> Vec<(Uuid, serde_json::Value, String, Uuid, Option<Uuid>)> {
    let mut tx = w.db.app_worker().begin_tenant(tenant).await.unwrap();
    let found = sqlx::query_as(
        "SELECT recipient_membership_id, params, entity_type, entity_id, employee_id FROM notifications \
         WHERE tenant_id = $1 AND kind = 'EMAIL_DELIVERY_FAILING' ORDER BY created_at, recipient_membership_id",
    )
    .bind(tenant.tenant_id.as_uuid())
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    found
}

async fn after_failure(w: &World, tenant: &TenantContext, now: DateTime<Utc>) -> u64 {
    let mut tx = w.db.app_worker().begin_tenant(tenant).await.unwrap();
    let told = failing::after_failure(&mut tx, now).await.unwrap();
    tx.commit().await.unwrap();
    told
}

/// A custom role holding only `alerts.email.manage`: the notice follows the right, not a role name.
async fn mail_keeper(w: &World) -> Principal {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let role_id: Uuid = sqlx::query_scalar(
        "INSERT INTO roles (tenant_id, code, name_ar, name_en) VALUES ($1, 'mail_keeper', 'دور', 'Custom') RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO role_permissions (tenant_id, role_id, permission_code) VALUES ($1, $2, 'alerts.email.manage')",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(role_id)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    member(
        w.db.migrator(),
        w.db.app_user(),
        w.tenant,
        &[("mail_keeper", DataScope::All)],
    )
    .await
}

/// Mails `count` new members one notice each in one run, and delivers them all into `outcome`.
async fn fail_mails(w: &World, count: usize, outcome: SendOutcome) {
    for _ in 0..count {
        let who = staff(&w.db, w.tenant).await;
        notice(w, NotificationKind::LetterReady, &who).await;
    }
    assert_eq!(collect(w).await.mails, u32::try_from(count).unwrap());
    deliver(w, &Script::answering(&vec![outcome; count])).await;
}

/// E10: from the fifth FAILED mail of the last 24 hours (test mails left out), every member holding
/// `alerts.email.manage` company-wide gets ONE in-app notice `state` FAILING a Saudi day (and one
/// AUTH_FAILED more when the company is paused later that day): the HR admin and a
/// custom role with only that right, never an HR officer or the employee. The notice holds the state code
/// only, is never itself mailed, and another company sees nothing.
#[tokio::test]
async fn failing_mail_tells_the_managers_once_a_day_and_only_in_app() {
    let w = world().await;
    let keeper = mail_keeper(&w).await;
    let officer = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        w.tenant,
        DefaultRole::HrOfficer,
    )
    .await;
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let other_hr = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        other,
        DefaultRole::HrAdmin,
    )
    .await;
    enable(&w, &other_hr, true).await;

    // Failed TEST mails do not count: the person on the settings page already sees their answer.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let tests: Vec<Uuid> = sqlx::query_scalar(
        "INSERT INTO email_outbox (tenant_id, membership_id, purpose) \
         SELECT $1, $2, 'TEST' FROM generate_series(1, 6) RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.hr.membership_id)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    for id in tests {
        as_worker(
            &w,
            "UPDATE email_outbox SET status = 'FAILED', last_result = 'CONNECT_FAILED' WHERE tenant_id = $1 AND id = $2",
            id,
        )
        .await;
    }
    assert_eq!(after_failure(&w, &w.tenant, Utc::now()).await, 0);

    // A 5xx to RCPT without an enhanced status: FAILED, nothing suppressed. Four are not enough.
    let refusal = refused(SmtpPhase::Rcpt, 550);
    fail_mails(&w, 4, refusal).await;
    assert!(failing_notices(&w, &w.tenant).await.is_empty());

    // The fifth tells the managers.
    fail_mails(&w, 1, refusal).await;
    let told = failing_notices(&w, &w.tenant).await;
    let mut expected = vec![w.hr.membership_id, keeper.membership_id];
    expected.sort();
    let mut recipients: Vec<Uuid> = told.iter().map(|notice| notice.0).collect();
    recipients.sort();
    assert_eq!(recipients, expected);
    assert!(!recipients.contains(&officer.membership_id));
    assert!(!recipients.contains(&w.staff.membership_id));
    for (_, params, entity_type, entity_id, employee) in &told {
        // Codes only: no address, no count of persons, no server reply.
        assert_eq!(params, &serde_json::json!({ "state": "FAILING" }));
        assert_eq!(entity_type, "EMAIL_SENDING");
        assert_eq!(entity_id, w.tenant.tenant_id.as_uuid());
        assert_eq!(employee, &None);
    }

    // More failures, a retry of the check, the same day: nothing new.
    fail_mails(&w, 2, refusal).await;
    assert_eq!(after_failure(&w, &w.tenant, Utc::now()).await, 0);
    assert_eq!(failing_notices(&w, &w.tenant).await.len(), 2);

    // Never mailed (no loop): the managers are INSTANT members, and still no mail is built for them.
    let before = rows(&w, &w.tenant).await.len();
    assert_eq!(collect(&w).await, Collected::default());
    assert_eq!(rows(&w, &w.tenant).await.len(), before);
    assert!(
        rows(&w, &w.tenant)
            .await
            .iter()
            .all(|row| row.purpose == "TEST"
                || (row.membership_id != w.hr.membership_id
                    && row.membership_id != keeper.membership_id))
    );

    // The same day the server refuses the sign-in: the pause is a new state, told once more.
    let mut tx = w.db.app_worker().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE email_transports SET transport_state = 'AUTH_FAILED' WHERE tenant_id = $1")
        .bind(w.tenant.tenant_id.as_uuid())
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let now = Utc::now();
    assert_eq!(after_failure(&w, &w.tenant, now).await, 2);
    assert_eq!(after_failure(&w, &w.tenant, now).await, 0);
    let told = failing_notices(&w, &w.tenant).await;
    assert_eq!(told.len(), 4);
    let states = |state: &str| {
        told.iter()
            .filter(|notice| notice.1 == serde_json::json!({ "state": state }))
            .count()
    };
    assert_eq!((states("FAILING"), states("AUTH_FAILED")), (2, 2));

    // The other company: nothing failed there, nothing told, and our notices are not visible to it.
    assert_eq!(after_failure(&w, &other, Utc::now()).await, 0);
    assert!(failing_notices(&w, &other).await.is_empty());
}

/// E10: a refused sign-in pauses the company and tells the managers `state` AUTH_FAILED: once a Saudi day,
/// also when the check runs again or in two workers at once; the next Saudi day tells again while the pause
/// lasts. A suspended manager is not told.
#[tokio::test]
async fn a_paused_company_tells_auth_failed_once_per_saudi_day() {
    let w = world().await;
    let away = mail_keeper(&w).await;
    set_membership_status(w.db.app_user(), &away, "suspended").await;
    notice(&w, NotificationKind::ApprovalWaiting, &w.hr).await;
    notice(&w, NotificationKind::LetterReady, &w.staff).await;
    collect(&w).await;
    // The first mail meets the refusal; the second one fails as SENDING_PAUSED: still one notice.
    deliver(&w, &Script::answering(&[refused(SmtpPhase::Auth, 535)])).await;
    let told = failing_notices(&w, &w.tenant).await;
    assert_eq!(told.len(), 1);
    assert_eq!(told[0].0, w.hr.membership_id);
    assert_eq!(told[0].1, serde_json::json!({ "state": "AUTH_FAILED" }));

    // Two workers ask at the same moment: still one.
    let now = Utc::now();
    let (a, b) = tokio::join!(
        after_failure(&w, &w.tenant, now),
        after_failure(&w, &w.tenant, now)
    );
    assert_eq!(a + b, 0);
    // The next Saudi day, still paused: told again, once.
    let tomorrow = now + Duration::days(1);
    let (a, b) = tokio::join!(
        after_failure(&w, &w.tenant, tomorrow),
        after_failure(&w, &w.tenant, tomorrow)
    );
    assert_eq!(a + b, 1);
    assert_eq!(failing_notices(&w, &w.tenant).await.len(), 2);
    assert_eq!(
        failing::saudi_day(tomorrow),
        failing::saudi_day(now + Duration::hours(24))
    );
    assert_ne!(failing::saudi_day(tomorrow), failing::saudi_day(now));
}

/// One NOTICE mail of `tenant` for `who`, ended in `status` with `result` (written as the roles do).
async fn ended_mail(
    w: &World,
    tenant: &TenantContext,
    who: &Principal,
    status: &str,
    result: Option<&str>,
) {
    let mut tx = w.db.app_user().begin_tenant(tenant).await.unwrap();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO email_outbox (tenant_id, membership_id, purpose) VALUES ($1, $2, 'NOTICE') RETURNING id",
    )
    .bind(tenant.tenant_id.as_uuid())
    .bind(who.membership_id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let mut tx = w.db.app_worker().begin_tenant(tenant).await.unwrap();
    sqlx::query(
        "UPDATE email_outbox SET status = $3, last_result = $4, \
           sent_at = CASE WHEN $3 = 'SENT' THEN now() END, \
           attempts = CASE WHEN $4 = 'TEMPORARY_REFUSAL' THEN 6 ELSE 1 END \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tenant.tenant_id.as_uuid())
    .bind(id)
    .bind(status)
    .bind(result)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

async fn recent(w: &World, tenant: &TenantContext, now: DateTime<Utc>) -> (i64, i64) {
    let mut tx = w.db.app_worker().begin_tenant(tenant).await.unwrap();
    let found = failing::recent_failures(&mut tx, now).await.unwrap();
    tx.commit().await.unwrap();
    (found.failed, found.at_server)
}

/// q790-3: a small company is told after ONE failure at the server (connection, timeout, TLS, every retry
/// used up); one refused recipient is not enough. q790-1: one SENT mail clears the count.
#[tokio::test]
async fn one_failure_at_the_server_tells_and_a_sent_mail_clears_the_count() {
    let w = world().await;
    let (tenant, staff) = (w.tenant, w.staff);
    ended_mail(&w, &tenant, &staff, "FAILED", Some("RECIPIENT_REFUSED")).await;
    assert_eq!(recent(&w, &tenant, Utc::now()).await, (1, 0));
    assert_eq!(after_failure(&w, &tenant, Utc::now()).await, 0);

    ended_mail(&w, &tenant, &staff, "FAILED", Some("CONNECT_FAILED")).await;
    assert_eq!(recent(&w, &tenant, Utc::now()).await, (2, 1));
    assert_eq!(after_failure(&w, &tenant, Utc::now()).await, 1);
    let told = failing_notices(&w, &tenant).await;
    assert_eq!(told.len(), 1);
    assert_eq!(told[0].0, w.hr.membership_id);
    assert_eq!(told[0].1, serde_json::json!({ "state": "FAILING" }));

    // The server works again: the earlier failures no longer count.
    ended_mail(&w, &tenant, &staff, "SENT", None).await;
    assert_eq!(recent(&w, &tenant, Utc::now()).await, (0, 0));
    for _ in 0..4 {
        ended_mail(&w, &tenant, &staff, "FAILED", Some("MESSAGE_REFUSED")).await;
    }
    assert_eq!(recent(&w, &tenant, Utc::now()).await, (4, 0));
    // Every retry used up on a temporary refusal (6 attempts) is a failure at the server.
    ended_mail(&w, &tenant, &staff, "FAILED", Some("TEMPORARY_REFUSAL")).await;
    assert_eq!(recent(&w, &tenant, Utc::now()).await, (5, 1));
    // A "not now" that was not tried again (one attempt, e.g. to the content) is not one.
    let mut tx = w.db.app_worker().begin_tenant(&tenant).await.unwrap();
    sqlx::query(
        "UPDATE email_outbox SET attempts = 1 WHERE tenant_id = $1 AND last_result = 'TEMPORARY_REFUSAL'",
    )
    .bind(tenant.tenant_id.as_uuid())
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(recent(&w, &tenant, Utc::now()).await, (5, 0));
    for code in ["TLS_FAILED", "UNRESOLVABLE"] {
        ended_mail(&w, &tenant, &staff, "SENT", None).await;
        ended_mail(&w, &tenant, &staff, "FAILED", Some(code)).await;
        assert_eq!(recent(&w, &tenant, Utc::now()).await, (1, 1), "{code}");
    }
}

/// q790-7: failures count for 24 hours (on `created_at`), not longer.
#[tokio::test]
async fn failures_count_for_24_hours_only() {
    let w = world().await;
    for _ in 0..5 {
        ended_mail(&w, &w.tenant, &w.staff, "FAILED", Some("RECIPIENT_REFUSED")).await;
    }
    let now = Utc::now();
    assert_eq!(
        recent(&w, &w.tenant, now + Duration::hours(23)).await,
        (5, 0)
    );
    assert_eq!(
        recent(&w, &w.tenant, now + Duration::hours(25)).await,
        (0, 0)
    );
    assert_eq!(
        after_failure(&w, &w.tenant, now + Duration::hours(25)).await,
        0
    );
    assert!(failing_notices(&w, &w.tenant).await.is_empty());
    assert_eq!(after_failure(&w, &w.tenant, now).await, 1);
}

/// q790-8: five failures in company A tell A's managers; checked as company B they count nothing and tell
/// nobody, and B's manager never gets A's notice.
#[tokio::test]
async fn the_failures_of_one_company_never_tell_another() {
    let w = world().await;
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let other_hr = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        other,
        DefaultRole::HrAdmin,
    )
    .await;
    enable(&w, &other_hr, true).await;
    fail_mails(&w, 5, refused(SmtpPhase::Rcpt, 550)).await;
    let ours = failing_notices(&w, &w.tenant).await;
    assert_eq!(ours.len(), 1);
    assert!(ours.iter().all(|notice| notice.0 != other_hr.membership_id));

    assert_eq!(recent(&w, &other, Utc::now()).await, (0, 0));
    assert_eq!(after_failure(&w, &other, Utc::now()).await, 0);
    assert!(failing_notices(&w, &other).await.is_empty());
}
