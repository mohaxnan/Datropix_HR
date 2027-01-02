//! T-0242 slice 3 against a real PostgreSQL (TestDb): device binding of the phone channel. The gate's first bind and
//! verdicts, one ACTIVE phone per employee and per key (also under parallel first binds), the binding request through
//! the company's chain, HR's list and release, the phone punch, and that the key and its hash are never in the audit
//! log or an approval request. Synthetic data and keys only.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod sheet_world;

use access::Principal;
use approvals::chain::{OnTimeout, StepActor, StepSpec};
use approvals::config::ChainInput;
use approvals::requests::{Decision, DecisionInput};
use attendance::compute::PunchDirection;
use attendance::devices::binding::{self, BindingRequestInput};
use attendance::devices::manage::{self, DeviceReleaseInput};
use attendance::devices::{
    DeviceCheck, DeviceKey, DevicePlatform, DeviceStatus, DeviceVerdict, check_phone,
};
use attendance::policies::TimePolicyKind;
use attendance::policies::manage::TimePolicyInput;
use attendance::punch_location::{PunchChannel, PunchLocationMode, PunchLocationRules};
use attendance::self_punch::{
    self, PunchNoticeAckInput, SelfPunchInput, SelfPunchOutcome, SelfPunchPositionInput,
    SelfPunchRefusalCode,
};
use audit::RequestMeta;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::Utc;
use jobs::{Registry as JobRegistry, Retry, Worker, WorkerConfig};
use kernel::{AppError, ErrorCode, Timestamp};
use serde_json::json;
use tenancy::settings::{DEVICE_BINDING_MODE, SELF_PUNCH_ENABLED};
use uuid::Uuid;

use sheet_world::*;

/// A synthetic phone key: 32 bytes of `n`, as the header carries it.
fn key(n: u8) -> String {
    URL_SAFE_NO_PAD.encode([n; 32])
}

async fn check(w: &World, who: &Principal, key: Option<&str>) -> DeviceCheck {
    check_phone(w.db.app_user(), who, &RequestMeta::default(), key)
        .await
        .unwrap()
}

async fn verdict(w: &World, who: &Principal, key: Option<&str>) -> DeviceVerdict {
    check(w, who, key).await.verdict
}

async fn count(w: &World, sql: &'static str) -> i64 {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let n = sqlx::query_scalar(sql)
        .bind(w.tenant.tenant_id.as_uuid())
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    n
}

async fn ask(
    w: &World,
    who: &Principal,
    key: &str,
) -> Result<attendance::devices::Device, AppError> {
    let input = BindingRequestInput {
        label: "Synthetic phone".into(),
        platform: DevicePlatform::Android,
    };
    binding::request(
        &w.module,
        &caller(who),
        &RequestMeta::default(),
        Some(key),
        &input,
    )
    .await
}

/// `who` answers the binding request; the worker applies it.
async fn answer(
    w: &World,
    who: &Principal,
    approval: Uuid,
    decision: Decision,
) -> Result<(), AppError> {
    let engine = &w.module.approvals;
    let detail = approvals::requests::get(engine, &caller(&w.owner), approval)
        .await
        .unwrap();
    let input = DecisionInput {
        decision,
        activation: detail.request.activation,
        comment: (decision != Decision::Approve).then(|| "Synthetic answer".to_owned()),
    };
    approvals::requests::decide(
        engine,
        &caller(who),
        &RequestMeta::default(),
        approval,
        &input,
    )
    .await?;
    drain(w).await;
    Ok(())
}

async fn drain(w: &World) {
    let mut registry = JobRegistry::new();
    let job = || attendance::decision::DECISION_JOB;
    let handler = attendance::decision::DecisionHandler {
        calendar: w.calendar.clone(),
    };
    registry
        .register_job(job(), handler, jobs::JobOptions::default())
        .unwrap();
    for event in [
        approvals::REQUEST_APPROVED,
        approvals::REQUEST_REJECTED,
        approvals::REQUEST_CANCELLED,
    ] {
        registry.subscribe(event, job(), Retry::UpTo(3)).unwrap();
    }
    let worker = Worker::new(
        w.db.app_worker().clone(),
        registry,
        WorkerConfig::new("devices-test"),
    )
    .unwrap();
    for _ in 0..20 {
        if worker.run_once().await.unwrap() == 0 {
            return;
        }
    }
    panic!("the queue did not drain");
}

async fn status_of(w: &World, id: Uuid) -> DeviceStatus {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let status: String =
        sqlx::query_scalar("SELECT status FROM time_devices WHERE tenant_id = $1 AND id = $2")
            .bind(w.tenant.tenant_id.as_uuid())
            .bind(id)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    tx.commit().await.unwrap();
    DeviceStatus::from_db(&status).unwrap()
}

/// No audit row and no approval request carries a key or its hash (hex or base64).
async fn no_key_anywhere(w: &World, keys: &[&str]) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let audit: Vec<String> = sqlx::query_scalar(
        "SELECT coalesce(before_data::text, '') || coalesce(after_data::text, '') FROM audit_events WHERE tenant_id = $1",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    let requests: Vec<String> = sqlx::query_scalar(
        "SELECT coalesce(facts::text, '') FROM approval_requests WHERE tenant_id = $1",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    for text in keys {
        let parsed = DeviceKey::parse(text).unwrap();
        let hash = parsed.hash_in(*w.tenant.tenant_id.as_uuid());
        let hex: String = hash.iter().map(|byte| format!("{byte:02x}")).collect();
        let hash64 = URL_SAFE_NO_PAD.encode(hash);
        for row in audit.iter().chain(&requests) {
            assert!(!row.contains(*text), "key in {row}");
            assert!(
                !row.contains(&hex) && !row.contains(&hash64),
                "hash in {row}"
            );
        }
    }
}

#[tokio::test]
async fn the_first_phone_request_binds_and_a_key_belongs_to_one_employee() {
    let w = world().await;
    // OFF (default): nothing is checked or bound.
    assert_eq!(check(&w, &w.staff, Some(&key(1))).await, DeviceCheck::WEB);
    assert_eq!(
        count(&w, "SELECT count(*) FROM time_devices WHERE tenant_id = $1").await,
        0
    );

    set(&w, DEVICE_BINDING_MODE, json!("BLOCK_PUNCH")).await;
    // No key or a malformed one: not bound, nothing written.
    assert_eq!(verdict(&w, &w.staff, None).await, DeviceVerdict::NotBound);
    assert_eq!(
        verdict(&w, &w.staff, Some("short")).await,
        DeviceVerdict::NotBound
    );
    assert_eq!(
        count(&w, "SELECT count(*) FROM time_devices WHERE tenant_id = $1").await,
        0
    );

    // The first request binds; the same key again is the same phone.
    let first = verdict(&w, &w.staff, Some(&key(1))).await;
    let DeviceVerdict::Bound { device_id } = first else {
        panic!("{first:?}");
    };
    assert_eq!(verdict(&w, &w.staff, Some(&key(1))).await, first);
    // Another phone of his: not bound (one phone per employee).
    assert_eq!(
        verdict(&w, &w.staff, Some(&key(2))).await,
        DeviceVerdict::NotBound
    );
    // His key on a colleague's account: bound to other, and no second row.
    assert_eq!(
        verdict(&w, &w.manager, Some(&key(1))).await,
        DeviceVerdict::BoundToOther
    );
    assert_eq!(
        count(
            &w,
            "SELECT count(*) FROM time_devices WHERE tenant_id = $1 AND status = 'ACTIVE'"
        )
        .await,
        1
    );

    // Only SHA-256(tenant || key) is stored, with the Saudi date it was seen.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let (hash, seen, origin): (Vec<u8>, Option<chrono::NaiveDate>, String) = sqlx::query_as(
        "SELECT key_hash, last_seen_on, origin FROM time_devices WHERE tenant_id = $1 AND id = $2",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(device_id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let parsed = DeviceKey::parse(&key(1)).unwrap();
    assert_eq!(hash, parsed.hash_in(*w.tenant.tenant_id.as_uuid()).to_vec());
    assert_ne!(hash, vec![1u8; 32]);
    assert!(seen.is_some());
    assert_eq!(origin, "FIRST_BIND");
    assert_eq!(
        count(
            &w,
            "SELECT count(*) FROM audit_events WHERE tenant_id = $1 AND action = 'time.device.bind'"
        )
        .await,
        1
    );
    no_key_anywhere(&w, &[&key(1), &key(2)]).await;

    // A member with no employee is never bound.
    let loose = access::testing::member(
        w.db.migrator(),
        w.db.app_user(),
        w.tenant,
        &[("employee", access::DataScope::OwnSelf)],
    )
    .await;
    assert_eq!(
        verdict(&w, &loose, Some(&key(3))).await,
        DeviceVerdict::NotBound
    );
    w.db.drop_database().await;
}

#[tokio::test]
async fn two_parallel_first_binds_end_with_one_active_phone() {
    let w = world().await;
    set(&w, DEVICE_BINDING_MODE, json!("BLOCK_APP")).await;
    let (a, b) = (key(11), key(12));
    let (one, two) = tokio::join!(check(&w, &w.staff, Some(&a)), check(&w, &w.staff, Some(&b)));
    let bound = [one.verdict, two.verdict]
        .iter()
        .filter(|v| matches!(v, DeviceVerdict::Bound { .. }))
        .count();
    assert_eq!(bound, 1, "{one:?} {two:?}");
    assert_eq!(
        count(
            &w,
            "SELECT count(*) FROM time_devices WHERE tenant_id = $1 AND status = 'ACTIVE'"
        )
        .await,
        1
    );
    // The same key on two accounts at once: one owner.
    let c = key(13);
    let (one, two) = tokio::join!(check(&w, &w.manager, Some(&c)), check(&w, &w.hr, Some(&c)));
    let mut verdicts = [one.verdict, two.verdict];
    verdicts.sort_by_key(|v| matches!(v, DeviceVerdict::Bound { .. }));
    assert_eq!(verdicts[0], DeviceVerdict::BoundToOther, "{verdicts:?}");
    assert!(matches!(verdicts[1], DeviceVerdict::Bound { .. }));
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_new_phone_is_bound_through_the_company_chain() {
    let w = world().await;
    set(&w, DEVICE_BINDING_MODE, json!("BLOCK_APP")).await;
    let DeviceVerdict::Bound { device_id: old } = verdict(&w, &w.staff, Some(&key(21))).await
    else {
        panic!("not bound");
    };

    // The key must be a valid header; the label is checked; his own bound phone is no request.
    let bad = binding::request(
        &w.module,
        &caller(&w.staff),
        &RequestMeta::default(),
        None,
        &BindingRequestInput {
            label: "Synthetic phone".into(),
            platform: DevicePlatform::Ios,
        },
    )
    .await
    .unwrap_err();
    refused(&bad, ErrorCode::ValidationFailed, "REQUIRED");
    refused(
        &ask(&w, &w.staff, &key(21)).await.unwrap_err(),
        ErrorCode::Conflict,
        "ALREADY_BOUND",
    );
    // Another employee's ACTIVE key: refused, nobody named.
    verdict(&w, &w.manager, Some(&key(29))).await;
    let other = ask(&w, &w.staff, &key(29)).await.unwrap_err();
    refused(&other, ErrorCode::Conflict, "DEVICE_BOUND_TO_OTHER");
    assert!(!other.message.contains(&w.manager_employee.to_string()));

    // Default chain (direct manager): approve → the new phone ACTIVE, the old REPLACED.
    let asked = ask(&w, &w.staff, &key(22)).await.unwrap();
    assert_eq!(asked.status, DeviceStatus::Pending);
    refused(
        &ask(&w, &w.staff, &key(23)).await.unwrap_err(),
        ErrorCode::Conflict,
        "REQUEST_OPEN",
    );
    // The requester never decides his own request.
    let approval = asked.approval_request_id.unwrap();
    let own = answer(&w, &w.staff, approval, Decision::Approve)
        .await
        .unwrap_err();
    assert_eq!(own.code, ErrorCode::Forbidden);
    answer(&w, &w.manager, approval, Decision::Approve)
        .await
        .unwrap();
    assert_eq!(status_of(&w, asked.id).await, DeviceStatus::Active);
    assert_eq!(status_of(&w, old).await, DeviceStatus::Replaced);
    assert_eq!(
        verdict(&w, &w.staff, Some(&key(21))).await,
        DeviceVerdict::NotBound
    );
    assert_eq!(
        verdict(&w, &w.staff, Some(&key(22))).await,
        DeviceVerdict::Bound {
            device_id: asked.id
        }
    );

    // A company chain of its own (HR admin role, priority 10): the manager no longer decides, HR does; rejected =
    // nothing changes.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let type_id: Uuid = sqlx::query_scalar(
        "SELECT id FROM approval_request_types WHERE tenant_id = $1 AND code = 'time.device_binding'",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    approvals::config::create_chain(
        &w.module.approvals,
        &caller(&w.owner),
        &RequestMeta::default(),
        type_id,
        &ChainInput {
            after_actions: None,
            name: "HR only".into(),
            priority: 10,
            condition: None,
            steps: vec![StepSpec {
                actor: StepActor::Role,
                membership_id: None,
                role_code: Some("hr_admin".into()),
                manager_level: None,
                sla_days: 2,
                on_timeout: OnTimeout::Escalate,
                if_no_actor: None,
                reassign_to_membership_id: None,
            }],
            active: true,
        },
    )
    .await
    .unwrap();
    let second = ask(&w, &w.staff, &key(24)).await.unwrap();
    let approval = second.approval_request_id.unwrap();
    let manager = answer(&w, &w.manager, approval, Decision::Approve)
        .await
        .unwrap_err();
    assert_eq!(manager.code, ErrorCode::Forbidden);
    answer(&w, &w.hr, approval, Decision::Reject).await.unwrap();
    assert_eq!(status_of(&w, second.id).await, DeviceStatus::Rejected);
    assert_eq!(status_of(&w, asked.id).await, DeviceStatus::Active);

    // Bound elsewhere between the request and the approval: FAILED, nothing else changes.
    let third = ask(&w, &w.staff, &key(25)).await.unwrap();
    assert!(matches!(
        verdict(&w, &w.hr, Some(&key(25))).await,
        DeviceVerdict::Bound { .. }
    ));
    answer(
        &w,
        &w.hr,
        third.approval_request_id.unwrap(),
        Decision::Approve,
    )
    .await
    .unwrap();
    assert_eq!(status_of(&w, third.id).await, DeviceStatus::Failed);
    assert_eq!(status_of(&w, asked.id).await, DeviceStatus::Active);

    // Withdrawn by its requester: CANCELLED. Anyone else is refused before the request is read (403 without his own
    // self-punch reach, 404 otherwise): never a hint that it exists.
    let fourth = ask(&w, &w.staff, &key(26)).await.unwrap();
    let foreign = binding::withdraw(
        &w.module,
        &caller(&w.manager),
        &RequestMeta::default(),
        fourth.id,
    )
    .await
    .unwrap_err();
    assert!(
        matches!(foreign.code, ErrorCode::NotFound | ErrorCode::Forbidden),
        "{foreign:?}"
    );
    binding::withdraw(
        &w.module,
        &caller(&w.staff),
        &RequestMeta::default(),
        fourth.id,
    )
    .await
    .unwrap();
    drain(&w).await;
    assert_eq!(status_of(&w, fourth.id).await, DeviceStatus::Cancelled);
    let again = binding::withdraw(
        &w.module,
        &caller(&w.staff),
        &RequestMeta::default(),
        fourth.id,
    )
    .await
    .unwrap_err();
    refused(&again, ErrorCode::Conflict, "NOT_PENDING");

    no_key_anywhere(&w, &[&key(21), &key(22), &key(24), &key(25), &key(26)]).await;
    w.db.drop_database().await;
}

#[tokio::test]
async fn hr_lists_and_releases_a_phone_within_reach() {
    let w = world().await;
    set(&w, DEVICE_BINDING_MODE, json!("BLOCK_APP")).await;
    let DeviceVerdict::Bound { device_id } = verdict(&w, &w.staff, Some(&key(31))).await else {
        panic!("not bound");
    };
    // His own list marks this phone.
    let mine = manage::mine(&w.module, &caller(&w.staff), Some(&key(31)))
        .await
        .unwrap();
    assert_eq!(mine.this_device_id, Some(device_id));
    assert_eq!(mine.items.len(), 1);

    // A manager has no device right: 403. HR: the list.
    let denied = manage::of_employee(&w.module, &caller(&w.manager), w.staff_employee)
        .await
        .unwrap_err();
    assert_eq!(denied.code, ErrorCode::Forbidden);
    let listed = manage::of_employee(&w.module, &caller(&w.hr), w.staff_employee)
        .await
        .unwrap();
    assert_eq!(listed.items[0].device.id, device_id);
    // Unknown employee: 404.
    let unknown = manage::of_employee(&w.module, &caller(&w.hr), Uuid::now_v7())
        .await
        .unwrap_err();
    assert_eq!(unknown.code, ErrorCode::NotFound);

    // A reason is required; another employee's phone id: 404.
    let reason = |text: &str| DeviceReleaseInput {
        reason: text.into(),
    };
    let meta = RequestMeta::default();
    let short = manage::release(
        &w.module,
        &caller(&w.hr),
        &meta,
        (w.staff_employee, device_id),
        &reason("x"),
    )
    .await
    .unwrap_err();
    refused(&short, ErrorCode::ValidationFailed, "INVALID_LENGTH");
    let wrong = manage::release(
        &w.module,
        &caller(&w.hr),
        &meta,
        (w.manager_employee, device_id),
        &reason("Synthetic lost phone"),
    )
    .await
    .unwrap_err();
    assert_eq!(wrong.code, ErrorCode::NotFound);
    let released = manage::release(
        &w.module,
        &caller(&w.hr),
        &meta,
        (w.staff_employee, device_id),
        &reason("Synthetic lost phone"),
    )
    .await
    .unwrap();
    assert_eq!(released.device.status, DeviceStatus::Released);
    let twice = manage::release(
        &w.module,
        &caller(&w.hr),
        &meta,
        (w.staff_employee, device_id),
        &reason("Synthetic lost phone"),
    )
    .await
    .unwrap_err();
    refused(&twice, ErrorCode::Conflict, "NOT_ACTIVE");
    // Audited without the reason; his next phone request binds again.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let after: String = sqlx::query_scalar(
        "SELECT after_data::text FROM audit_events WHERE tenant_id = $1 AND action = 'time.device.release'",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert!(!after.contains("Synthetic lost phone"), "{after}");
    assert!(matches!(
        verdict(&w, &w.staff, Some(&key(32))).await,
        DeviceVerdict::Bound { .. }
    ));
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_phone_punch_needs_the_bound_phone_and_names_it() {
    let w = world().await;
    set(&w, SELF_PUNCH_ENABLED, json!(true)).await;
    attendance::policies::manage::create(
        &w.module,
        &caller(&w.owner),
        &RequestMeta::default(),
        &TimePolicyInput {
            kind: TimePolicyKind::PunchLocation,
            name: "Phones".into(),
            applies_to_all: true,
            org_unit_ids: Vec::new(),
            employee_ids: Vec::new(),
            group_ids: Vec::new(),
            overtime: None,
            excuse: None,
            punch_correction: None,
            punch_location: Some(PunchLocationRules {
                mode: PunchLocationMode::Anywhere,
                channels: vec![PunchChannel::Mobile],
                location_group_id: None,
                keep_outside_position: false,
            }),
            is_default: None,
            expected_version: None,
        },
    )
    .await
    .unwrap();
    let version = self_punch::status(&w.module, &caller(&w.staff), PunchChannel::Mobile)
        .await
        .unwrap()
        .notice
        .version;
    self_punch::acknowledge_notice(
        &w.module,
        &caller(&w.staff),
        PunchChannel::Mobile,
        &PunchNoticeAckInput {
            version,
            channel: PunchChannel::Mobile,
        },
    )
    .await
    .unwrap();
    let tap = SelfPunchInput {
        direction: PunchDirection::In,
        channel: PunchChannel::Mobile,
        position: Some(SelfPunchPositionInput {
            latitude: "24.7136".into(),
            longitude: "46.6753".into(),
            accuracy_m: 10,
            captured_at: Timestamp::from_datetime(Utc::now()),
            mocked: None,
        }),
    };
    let punch = |device: DeviceCheck| {
        let tap = tap.clone();
        let w = &w;
        async move {
            self_punch::punch(
                &w.module,
                &caller(&w.staff),
                &RequestMeta::default(),
                (PunchChannel::Mobile, device),
                Uuid::now_v7(),
                &tap,
            )
            .await
            .unwrap()
        }
    };
    let code = |outcome: SelfPunchOutcome| match outcome {
        SelfPunchOutcome::Refused(refused) => refused.code,
        SelfPunchOutcome::Recorded(created) => panic!("recorded {created:?}"),
    };
    set(&w, DEVICE_BINDING_MODE, json!("BLOCK_PUNCH")).await;
    assert_eq!(
        code(punch(check(&w, &w.staff, None).await).await),
        SelfPunchRefusalCode::DeviceNotBound
    );
    verdict(&w, &w.manager, Some(&key(41))).await;
    assert_eq!(
        code(punch(check(&w, &w.staff, Some(&key(41))).await).await),
        SelfPunchRefusalCode::DeviceBoundToOther
    );
    assert_eq!(
        count(
            &w,
            "SELECT count(*) FROM time_punches WHERE tenant_id = $1 AND source = 'SELF_MOBILE'"
        )
        .await,
        0
    );
    let bound = check(&w, &w.staff, Some(&key(42))).await;
    let SelfPunchOutcome::Recorded(created) = punch(bound).await else {
        panic!("refused");
    };
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let device: Option<Uuid> =
        sqlx::query_scalar("SELECT device_id FROM time_punches WHERE tenant_id = $1 AND id = $2")
            .bind(w.tenant.tenant_id.as_uuid())
            .bind(created.punch.id)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(device, bound.device_id());
    // Hardening s639-3 / d0080-1: HR releases the phone after the gate said Bound and before the punch is written.
    // The punch re-reads the phone in its own transaction: refused, and nothing names the released phone.
    manage::release(
        &w.module,
        &caller(&w.hr),
        &RequestMeta::default(),
        (w.staff_employee, bound.device_id().unwrap()),
        &DeviceReleaseInput {
            reason: "Synthetic lost phone".into(),
        },
    )
    .await
    .unwrap();
    assert_eq!(
        code(punch(bound).await),
        SelfPunchRefusalCode::DeviceNotBound
    );
    assert_eq!(
        count(
            &w,
            "SELECT count(*) FROM time_punches WHERE tenant_id = $1 AND source = 'SELF_MOBILE'"
        )
        .await,
        1
    );
    // Mode OFF: a phone punch passes without a bound phone and names none.
    set(&w, DEVICE_BINDING_MODE, json!("OFF")).await;
    assert!(matches!(
        punch(check(&w, &w.staff, None).await).await,
        SelfPunchOutcome::Recorded(_)
    ));
    w.db.drop_database().await;
}
