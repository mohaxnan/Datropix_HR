//! T-0173 slice 1 against a real PostgreSQL (TestDb): the worker-only address door, the company's
//! e-mail settings (permission, checks, write-only password, audit without the password), each
//! person's preferences (mandatory kinds cannot be muted), and the test mail through the worker
//! with a fake SMTP client (state OK / AUTH_FAILED, hourly limit). Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::{Arc, Mutex};

use access::testing::{member, member_with_role, set_membership_status, tenant_with_roles};
use access::{Caller, DataScope, DefaultRole, Principal, Registry, RoleAccess};
use alerts::email::MailPolicy;
use alerts::email::deliver::DeliverHandler;
use alerts::email::outbox::DELIVER_JOB;
use alerts::email::preferences::{self, EmailMode, MyEmailPreferencesUpdate};
use alerts::email::settings::{self, EmailSettingsUpdate, TransportState};
use alerts::email::smtp::{MailTransport, OutgoingMail, SendOutcome, SmtpPhase, SmtpTarget};
use alerts::email::test_mail;
use audit::RequestMeta;
use db::testing::TestDb;
use jobs::{BoxFuture, Registry as JobRegistry, Worker, WorkerConfig};
use kernel::{AppError, ErrorCode, TenantContext};
use secrets::{Keyring, LocalKek};
use uuid::Uuid;

static ACCESS: RoleAccess = RoleAccess;
const REGISTRY: Registry = Registry::new(&[
    access::PERMISSIONS,
    tenancy::PERMISSIONS,
    alerts::PERMISSIONS,
]);

/// The E8 marker: it must never come back from the API, nor land in an audit row.
const PASSWORD: &str = "MARKER-smtp-pass-7c1e";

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

struct World {
    db: TestDb,
    tenant: TenantContext,
    keyring: Arc<Keyring>,
    hr: Principal,
    owner: Principal,
    staff: Principal,
}

async fn world() -> World {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let hr = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
    let owner = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::Owner).await;
    let staff = member(
        db.migrator(),
        db.app_user(),
        tenant,
        &[("employee", DataScope::OwnSelf)],
    )
    .await;
    World {
        db,
        tenant,
        keyring: Arc::new(Keyring::new(Arc::new(LocalKek::for_tests(7)))),
        hr,
        owner,
        staff,
    }
}

fn update_body(smtp: serde_json::Value) -> EmailSettingsUpdate {
    serde_json::from_value(serde_json::json!({
        "enabled": true,
        "transport": "COMPANY",
        "smtp": smtp,
        "kinds": [
            { "kind": "APPROVAL_WAITING", "enabled": true },
            { "kind": "LETTER_READY", "enabled": true },
        ],
        "digest_hour": 8,
        "weekly_day": 0,
    }))
    .unwrap()
}

fn local_server(password: Option<&str>) -> serde_json::Value {
    let mut server = serde_json::json!({
        "host": "localhost",
        "port": 2525,
        "security": "STARTTLS",
        "username": "mailer",
        "from_address": "hr@example.test",
        "from_name_ar": "الموارد البشرية",
        "from_name_en": "HR",
    });
    if let Some(password) = password {
        server["password"] = serde_json::Value::from(password);
    }
    server
}

async fn save(
    w: &World,
    who: &Principal,
    input: &EmailSettingsUpdate,
) -> Result<settings::EmailSettings, AppError> {
    settings::update(
        w.db.app_user(),
        Some(&w.keyring),
        LOCAL,
        &caller(who),
        &RequestMeta::default(),
        input,
    )
    .await
}

fn field_codes(error: &AppError) -> Vec<(String, String)> {
    error
        .details
        .iter()
        .map(|detail| (detail.field.clone(), detail.code.clone()))
        .collect()
}

async fn door(w: &World, tenant: &TenantContext, membership_id: Uuid) -> Option<String> {
    let mut tx = w.db.app_worker().begin_tenant(tenant).await.unwrap();
    let email: Option<String> = sqlx::query_scalar("SELECT alerts_member_email($1)")
        .bind(membership_id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    email
}

#[tokio::test]
async fn the_address_door_answers_the_worker_for_an_active_member_of_the_same_company_only() {
    let w = world().await;
    let email = door(&w, &w.tenant, w.staff.membership_id).await.unwrap();
    assert!(email.ends_with("@example.test"));
    assert_eq!(email, email.to_lowercase());

    // Another company's member: nothing, from either side.
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        other,
        DefaultRole::HrAdmin,
    )
    .await;
    assert_eq!(door(&w, &w.tenant, stranger.membership_id).await, None);
    assert_eq!(door(&w, &other, w.staff.membership_id).await, None);

    // A pre-hire membership (0090: a new hire filling his own file, not an employee yet): nothing.
    let prehire_user = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO users (id, email, password_hash) VALUES ($1, $2, 'synthetic-not-a-hash')",
    )
    .bind(prehire_user)
    .bind(format!("prehire-{}@example.test", prehire_user.simple()))
    .execute(w.db.migrator())
    .await
    .unwrap();
    let mut owner = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    let prehire: Uuid = sqlx::query_scalar(
        "INSERT INTO user_memberships (tenant_id, user_id, status, kind) VALUES ($1, $2, 'active', 'prehire') \
         RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(prehire_user)
    .fetch_one(&mut *owner)
    .await
    .unwrap();
    owner.commit().await.unwrap();
    assert_eq!(door(&w, &w.tenant, prehire).await, None);

    // A suspended member, then a disabled user: nothing.
    set_membership_status(w.db.app_user(), &w.staff, "suspended").await;
    assert_eq!(door(&w, &w.tenant, w.staff.membership_id).await, None);
    sqlx::query("UPDATE users SET status = 'disabled' WHERE id = $1")
        .bind(w.hr.user_id.as_uuid())
        .execute(w.db.migrator())
        .await
        .unwrap();
    assert_eq!(door(&w, &w.tenant, w.hr.membership_id).await, None);

    // The api role may not call it at all.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let refused = sqlx::query_scalar::<_, Option<String>>("SELECT alerts_member_email($1)")
        .bind(w.owner.membership_id)
        .fetch_one(&mut *tx)
        .await
        .unwrap_err();
    let code = refused.as_database_error().and_then(|e| e.code()).unwrap();
    assert_eq!(code, "42501");
}

#[tokio::test]
async fn settings_need_the_permission_keep_the_password_write_only_and_audit_without_it() {
    let w = world().await;
    // Defaults: off, company sender, nothing saved, every kind on.
    let first = settings::get(w.db.app_user(), &caller(&w.hr))
        .await
        .unwrap();
    assert!(!first.enabled);
    assert!(first.smtp.is_none());
    assert!(first.kinds.iter().all(|kind| kind.enabled));
    assert!(!first.platform_sender_available);

    // A member without the permission can neither read nor write.
    let denied = settings::get(w.db.app_user(), &caller(&w.staff))
        .await
        .unwrap_err();
    assert_eq!(denied.code, ErrorCode::Forbidden);
    let denied = save(&w, &w.staff, &update_body(local_server(Some(PASSWORD))))
        .await
        .unwrap_err();
    assert_eq!(denied.code, ErrorCode::Forbidden);

    // Saved with a password: the answer says one is set, never which.
    let saved = save(&w, &w.hr, &update_body(local_server(Some(PASSWORD))))
        .await
        .unwrap();
    let server = saved.smtp.clone().unwrap();
    assert!(server.password_set);
    assert_eq!(server.transport_state, TransportState::Untested);
    assert!(saved.enabled);
    let enabled: Vec<_> = saved
        .kinds
        .iter()
        .filter(|kind| kind.enabled)
        .map(|kind| kind.kind)
        .collect();
    assert_eq!(enabled.len(), 2);
    let body = serde_json::to_string(
        &settings::get(w.db.app_user(), &caller(&w.owner))
            .await
            .unwrap(),
    )
    .unwrap();
    assert!(!body.contains(PASSWORD), "the password came back");
    assert!(body.contains("\"password_set\":true"));

    // Saved again without a password: the stored one stays.
    let kept = save(&w, &w.hr, &update_body(local_server(None)))
        .await
        .unwrap();
    assert!(kept.smtp.unwrap().password_set);

    // s727-1: the stored password never follows the server elsewhere. Another host, port, security or user name
    // without a new password is refused, and neither the secret nor the saved server changes.
    let before_move = secret_versions(&w).await;
    assert_eq!(before_move.0, 1);
    for (key, value) in [
        ("host", serde_json::Value::from("127.0.0.1")),
        ("port", serde_json::Value::from(587)),
        ("security", serde_json::Value::from("TLS")),
        ("username", serde_json::Value::from("someone-else")),
    ] {
        let mut moved = local_server(None);
        moved[key] = value;
        let error = save(&w, &w.hr, &update_body(moved)).await.unwrap_err();
        assert_eq!(error.code, ErrorCode::ValidationFailed, "{key}");
        assert_eq!(
            field_codes(&error),
            vec![("smtp.password".to_owned(), "REQUIRED".to_owned())],
            "{key}"
        );
        assert_eq!(secret_versions(&w).await, before_move, "{key}");
    }
    let unchanged = settings::get(w.db.app_user(), &caller(&w.hr))
        .await
        .unwrap()
        .smtp
        .unwrap();
    assert_eq!(unchanged.host, "localhost");
    assert_eq!(unchanged.port, 2525);
    // With the password typed again the move is saved (a new secret version).
    let mut moved = local_server(Some(PASSWORD));
    moved["host"] = serde_json::Value::from("127.0.0.1");
    let moved = save(&w, &w.hr, &update_body(moved)).await.unwrap();
    assert_eq!(moved.smtp.unwrap().host, "127.0.0.1");
    let after_move = secret_versions(&w).await;
    assert_eq!(after_move.0, 1);
    assert!(after_move.1 > before_move.1);

    // No audit row carries the password (settings, secret writes).
    let rows: Vec<String> = sqlx::query_scalar(
        "SELECT coalesce(before_data::text, '') || coalesce(after_data::text, '') FROM audit_events WHERE tenant_id = $1",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .fetch_all(&mut *owner_tx(&w).await)
    .await
    .unwrap();
    assert!(
        rows.iter().any(|row| row.contains("smtp")),
        "the change is audited"
    );
    assert!(
        rows.iter().all(|row| !row.contains(PASSWORD)),
        "an audit row holds the password"
    );

    // Removing the server removes it and its password.
    let mut off = update_body(serde_json::Value::Null);
    off.enabled = false;
    let removed = save(&w, &w.hr, &off).await.unwrap();
    assert!(removed.smtp.is_none());
    let secrets: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM tenant_secrets WHERE tenant_id = $1 AND name = 'alerts.smtp.password' AND status = 'active'",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .fetch_one(&mut *owner_tx(&w).await)
    .await
    .unwrap();
    assert_eq!(secrets, 0);
}

#[tokio::test]
async fn settings_refuse_bad_values_with_field_codes() {
    let w = world().await;
    // Enabled with the company sender but no server.
    let error = save(&w, &w.hr, &update_body(serde_json::Value::Null))
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::ValidationFailed);
    assert!(field_codes(&error).contains(&("smtp".into(), "REQUIRED".into())));

    // A port outside 25 / 465 / 587 / 2525, an unknown kind, a duplicate, the hour out of range.
    let mut server = local_server(Some(PASSWORD));
    server["port"] = serde_json::Value::from(8025);
    let mut input = update_body(server);
    input.kinds.push(
        serde_json::from_value(serde_json::json!({ "kind": "NOPE", "enabled": true })).unwrap(),
    );
    input.kinds.push(
        serde_json::from_value(serde_json::json!({ "kind": "LETTER_READY", "enabled": false }))
            .unwrap(),
    );
    input.digest_hour = 24;
    let codes = field_codes(&save(&w, &w.hr, &input).await.unwrap_err());
    assert!(
        codes.contains(&("smtp.port".into(), "NOT_ALLOWED".into())),
        "{codes:?}"
    );
    assert!(
        codes.contains(&("kinds[2].kind".into(), "UNKNOWN_KIND".into())),
        "{codes:?}"
    );
    assert!(
        codes.contains(&("kinds[3].kind".into(), "DUPLICATE".into())),
        "{codes:?}"
    );
    assert!(
        codes.contains(&("digest_hour".into(), "OUT_OF_RANGE".into())),
        "{codes:?}"
    );

    // E9: without the local catcher policy a loopback host is refused after DNS.
    let error = settings::update(
        w.db.app_user(),
        Some(&w.keyring),
        MailPolicy::default(),
        &caller(&w.hr),
        &RequestMeta::default(),
        &update_body(local_server(Some(PASSWORD))),
    )
    .await
    .unwrap_err();
    assert!(field_codes(&error).contains(&("smtp.host".into(), "FORBIDDEN_ADDRESS".into())));
    // A link-local (cloud metadata) address stays refused even for the local catcher.
    let mut metadata = local_server(Some(PASSWORD));
    metadata["host"] = serde_json::Value::from("169.254.169.254");
    let error = save(&w, &w.hr, &update_body(metadata)).await.unwrap_err();
    assert!(field_codes(&error).contains(&("smtp.host".into(), "FORBIDDEN_ADDRESS".into())));

    // Nothing was saved by any refused call.
    assert!(
        settings::get(w.db.app_user(), &caller(&w.hr))
            .await
            .unwrap()
            .smtp
            .is_none()
    );
}

#[tokio::test]
async fn each_person_sets_only_his_own_preferences_and_cannot_mute_an_approval() {
    let w = world().await;
    let first = preferences::get(w.db.app_user(), &caller(&w.staff))
        .await
        .unwrap();
    assert_eq!(first.mode, EmailMode::Instant);
    assert!(first.language.is_none());
    assert!(first.muted_kinds.is_empty());
    assert!(first.kinds.iter().any(|kind| kind.mandatory));

    let input = |muted: &[&str]| MyEmailPreferencesUpdate {
        language: Some(alerts::email::MailLanguage::En),
        mode: EmailMode::Daily,
        muted_kinds: muted.iter().map(|kind| (*kind).to_owned()).collect(),
    };
    let error = preferences::update(
        w.db.app_user(),
        &caller(&w.staff),
        &input(&["APPROVAL_WAITING"]),
    )
    .await
    .unwrap_err();
    assert!(field_codes(&error).contains(&("muted_kinds[0]".into(), "MANDATORY_KIND".into())));
    let error = preferences::update(
        w.db.app_user(),
        &caller(&w.staff),
        &input(&["LETTER_READY", "LETTER_READY"]),
    )
    .await
    .unwrap_err();
    assert!(field_codes(&error).contains(&("muted_kinds[1]".into(), "DUPLICATE".into())));

    let saved = preferences::update(
        w.db.app_user(),
        &caller(&w.staff),
        &input(&["LETTER_READY"]),
    )
    .await
    .unwrap();
    assert_eq!(saved.mode, EmailMode::Daily);
    assert_eq!(saved.muted_kinds.len(), 1);
    // Another person still has the defaults.
    let theirs = preferences::get(w.db.app_user(), &caller(&w.hr))
        .await
        .unwrap();
    assert_eq!(theirs.mode, EmailMode::Instant);
    assert!(theirs.muted_kinds.is_empty());
}

/// A fake SMTP client: records what it was given and answers `outcome`.
struct FakeTransport {
    outcome: SendOutcome,
    sent: Mutex<Vec<(SmtpTarget, OutgoingMail)>>,
}

impl MailTransport for FakeTransport {
    fn send<'a>(
        &'a self,
        target: &'a SmtpTarget,
        mail: &'a OutgoingMail,
    ) -> BoxFuture<'a, SendOutcome> {
        self.sent
            .lock()
            .unwrap()
            .push((target.clone(), mail.clone()));
        let outcome = self.outcome;
        Box::pin(async move { outcome })
    }
}

async fn run_tests(w: &World, transport: Arc<FakeTransport>) {
    let mut registry = JobRegistry::new();
    registry
        .register_job(
            DELIVER_JOB,
            DeliverHandler {
                keyring: Some(w.keyring.clone()),
                transport,
                policy: LOCAL,
                web_origin: "https://hr.example".to_owned(),
            },
            jobs::JobOptions::default(),
        )
        .unwrap();
    let worker = Worker::new(
        w.db.app_worker().clone(),
        registry,
        WorkerConfig::new("email-test"),
    )
    .unwrap();
    for _ in 0..10 {
        if worker.run_once().await.unwrap() == 0 {
            break;
        }
    }
}

#[tokio::test]
async fn the_test_mail_goes_to_the_callers_own_address_and_records_the_state() {
    let w = world().await;
    // Nothing saved: 409.
    let error = test_mail::request(w.db.app_user(), &caller(&w.hr), &RequestMeta::default())
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    save(&w, &w.hr, &update_body(local_server(Some(PASSWORD))))
        .await
        .unwrap();
    let denied = test_mail::request(w.db.app_user(), &caller(&w.staff), &RequestMeta::default())
        .await
        .unwrap_err();
    assert_eq!(denied.code, ErrorCode::Forbidden);

    let queued = test_mail::request(w.db.app_user(), &caller(&w.hr), &RequestMeta::default())
        .await
        .unwrap();
    let accepted = Arc::new(FakeTransport {
        outcome: SendOutcome::Accepted,
        sent: Mutex::new(Vec::new()),
    });
    run_tests(&w, accepted.clone()).await;
    let to_hr = door(&w, &w.tenant, w.hr.membership_id).await.unwrap();
    {
        let sent = accepted.sent.lock().unwrap();
        assert_eq!(sent.len(), 1, "sent once");
        let (target, mail) = &sent[0];
        assert_eq!(mail.to.to_string(), to_hr);
        assert!(mail.message_id.contains(&queued.outbox_id.to_string()));
        assert!(target.address.ip().is_loopback());
        assert_eq!(target.address.port(), 2525);
        let (user, password) = target.credentials.as_ref().unwrap();
        assert_eq!(user, "mailer");
        assert_eq!(password.as_str(), PASSWORD);
        assert!(!mail.rendered.subject.contains(['\r', '\n']));
    }
    let state = settings::get(w.db.app_user(), &caller(&w.hr))
        .await
        .unwrap()
        .smtp
        .unwrap();
    assert_eq!(state.transport_state, TransportState::Ok);
    assert!(state.verified_at.is_some());

    // The server refuses the sign-in: AUTH_FAILED, never retried.
    test_mail::request(w.db.app_user(), &caller(&w.hr), &RequestMeta::default())
        .await
        .unwrap();
    let refusing = Arc::new(FakeTransport {
        outcome: SendOutcome::Refused {
            phase: SmtpPhase::Auth,
            code: Some(535),
            permanent: true,
            enhanced: None,
        },
        sent: Mutex::new(Vec::new()),
    });
    run_tests(&w, refusing.clone()).await;
    assert_eq!(refusing.sent.lock().unwrap().len(), 1);
    let state = settings::get(w.db.app_user(), &caller(&w.hr))
        .await
        .unwrap()
        .smtp
        .unwrap();
    assert_eq!(state.transport_state, TransportState::AuthFailed);

    // Five tests an hour: two were sent, three more pass, the sixth is refused.
    for _ in 0..3 {
        test_mail::request(w.db.app_user(), &caller(&w.hr), &RequestMeta::default())
            .await
            .unwrap();
    }
    let limited = test_mail::request(w.db.app_user(), &caller(&w.owner), &RequestMeta::default())
        .await
        .unwrap_err();
    assert_eq!(limited.code, ErrorCode::RateLimited);
}

/// The table owner under the tenant's context: FORCE RLS hides every tenant row from the bare
/// migrator pool, so reads of audit rows and secrets go through this.
async fn owner_tx(w: &World) -> db::TenantTx {
    db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap()
}

/// (active versions, highest version) of the company's SMTP password secret.
async fn secret_versions(w: &World) -> (i64, Option<i32>) {
    let mut tx = owner_tx(w).await;
    sqlx::query_as(
        "SELECT count(*) FILTER (WHERE status = 'active'), max(version) FROM tenant_secrets \
         WHERE tenant_id = $1 AND name = 'alerts.smtp.password'",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap()
}
