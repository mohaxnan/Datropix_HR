//! T-0130 notifications against a real PostgreSQL (TestDb): notify is idempotent and skips
//! inactive / foreign recipients, the inbox shows each user his OWN rows only (unread first, cursor
//! paging, count, mark read / all), another user's id is a 404, the recipient rules of the HR
//! permission, tenant isolation, and the alert settings (permissions, validation, audit through
//! tenancy). Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member, member_with_role, set_membership_status, tenant_with_roles};
use access::{Caller, DataScope, DefaultRole, Principal, Registry, RoleAccess, Subject};
use alerts::inbox::NotificationFilter;
use alerts::recipients::Holders;
use alerts::settings::AlertSettings;
use alerts::{Alerts, EntityType, NoNames, Notice, NotificationKind, NotificationParams};
use audit::RequestMeta;
use chrono::{TimeZone, Utc};
use db::testing::TestDb;
use kernel::{ErrorCode, FakeClock, PageRequest, TenantContext};
use uuid::Uuid;

static ACCESS: RoleAccess = RoleAccess;
const REGISTRY: Registry = Registry::new(&[
    access::PERMISSIONS,
    tenancy::PERMISSIONS,
    alerts::PERMISSIONS,
]);

fn caller(principal: &Principal) -> Caller<'_> {
    Caller {
        principal: *principal,
        access: &ACCESS,
    }
}

struct World {
    db: TestDb,
    tenant: TenantContext,
    alerts: Alerts,
    hr: Principal,
    owner: Principal,
    staff: Principal,
    other: Principal,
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
    let other = member(
        db.migrator(),
        db.app_user(),
        tenant,
        &[("employee", DataScope::OwnSelf)],
    )
    .await;
    let clock = FakeClock::new(Utc.with_ymd_and_hms(2026, 12, 12, 9, 0, 0).unwrap());
    let alerts = Alerts::new(db.app_user().clone(), Arc::new(clock), Arc::new(NoNames));
    World {
        db,
        tenant,
        alerts,
        hr,
        owner,
        staff,
        other,
    }
}

fn letter(id: Uuid) -> Notice {
    Notice::new(NotificationKind::LetterReady, EntityType::HrLetter, id).with(NotificationParams {
        letter_type: Some("SALARY_CERTIFICATE".into()),
        ..NotificationParams::default()
    })
}

async fn notify(w: &World, notice: &Notice, recipients: &[Uuid]) -> u64 {
    let mut tx = w.db.app_worker().begin_tenant(&w.tenant).await.unwrap();
    let created = alerts::notify(&mut tx, notice, recipients).await.unwrap();
    tx.commit().await.unwrap();
    created
}

async fn page(
    w: &World,
    who: &Principal,
    unread_only: bool,
    limit: u32,
    cursor: Option<String>,
) -> alerts::inbox::NotificationPage {
    alerts::inbox::list(
        &w.alerts,
        &caller(who),
        NotificationFilter { unread_only },
        &PageRequest::new(Some(limit), cursor).unwrap(),
    )
    .await
    .unwrap()
}

async fn unread(w: &World, who: &Principal) -> i64 {
    alerts::inbox::unread_count(&w.alerts, &caller(who))
        .await
        .unwrap()
        .unread
}

#[tokio::test]
async fn notify_is_idempotent_and_each_user_reads_only_his_own() {
    let w = world().await;
    let first = Uuid::now_v7();
    // Twice the same event, duplicate recipients: one row per recipient.
    assert_eq!(
        notify(
            &w,
            &letter(first),
            &[
                w.staff.membership_id,
                w.staff.membership_id,
                w.hr.membership_id
            ]
        )
        .await,
        2
    );
    assert_eq!(
        notify(&w, &letter(first), &[w.staff.membership_id]).await,
        0
    );
    // A suspended member and an unknown id are skipped (no error for the producer).
    set_membership_status(w.db.app_user(), &w.other, "suspended").await;
    assert_eq!(
        notify(
            &w,
            &letter(Uuid::now_v7()),
            &[w.other.membership_id, Uuid::now_v7()]
        )
        .await,
        0
    );
    // A suspended member is refused (403), like on every endpoint.
    let err = alerts::inbox::unread_count(&w.alerts, &caller(&w.other))
        .await
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::Forbidden);
    set_membership_status(w.db.app_user(), &w.other, "active").await;
    // A member without any role is refused too.
    let no_role = member(w.db.migrator(), w.db.app_user(), w.tenant, &[]).await;
    let err = alerts::inbox::mark_all_read(&w.alerts, &caller(&no_role))
        .await
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::Forbidden);
    // Free text never gets in: the notice is dropped, the producer is not failed.
    let named = Notice::new(
        NotificationKind::LetterReady,
        EntityType::HrLetter,
        Uuid::now_v7(),
    )
    .with(NotificationParams {
        letter_type: Some("Synthetic Name".into()),
        ..NotificationParams::default()
    });
    assert_eq!(notify(&w, &named, &[w.staff.membership_id]).await, 0);

    for _ in 0..4 {
        notify(&w, &letter(Uuid::now_v7()), &[w.staff.membership_id]).await;
    }
    assert_eq!(unread(&w, &w.staff).await, 5);
    assert_eq!(unread(&w, &w.hr).await, 1);
    assert_eq!(unread(&w, &w.other).await, 0);
    assert!(page(&w, &w.other, false, 50, None).await.items.is_empty());

    // The stored params come back; no text is stored.
    let all = page(&w, &w.staff, false, 50, None).await;
    assert_eq!(all.items.len(), 5);
    assert!(
        all.items
            .iter()
            .all(|n| n.kind == NotificationKind::LetterReady
                && n.params.letter_type.as_deref() == Some("SALARY_CERTIFICATE")
                && n.employee.is_none()
                && !n.read)
    );

    // Read one: it moves after the unread ones; the count drops.
    let target = all.items[0].id;
    alerts::inbox::mark_read(&w.alerts, &caller(&w.staff), target)
        .await
        .unwrap();
    alerts::inbox::mark_read(&w.alerts, &caller(&w.staff), target)
        .await
        .unwrap(); // idempotent
    assert_eq!(unread(&w, &w.staff).await, 4);
    let ordered = page(&w, &w.staff, false, 50, None).await;
    assert_eq!(ordered.items.last().unwrap().id, target);
    assert!(ordered.items.last().unwrap().read);
    // Newest first among the unread.
    let created: Vec<_> = ordered.items[..4].iter().map(|n| n.created_at).collect();
    let mut sorted = created.clone();
    sorted.sort_by(|a, b| b.cmp(a));
    assert_eq!(created, sorted);
    assert_eq!(page(&w, &w.staff, true, 50, None).await.items.len(), 4);

    // Cursor paging walks every row once, in order.
    let mut seen = Vec::new();
    let mut cursor = None;
    loop {
        let p = page(&w, &w.staff, false, 2, cursor).await;
        seen.extend(p.items.iter().map(|n| n.id));
        match p.page.next_cursor() {
            Some(next) => cursor = Some(next.to_owned()),
            None => break,
        }
    }
    assert_eq!(seen, ordered.items.iter().map(|n| n.id).collect::<Vec<_>>());

    // Someone else's notification: 404, and it stays unread for its owner.
    let hrs = page(&w, &w.hr, false, 50, None).await.items[0].id;
    let err = alerts::inbox::mark_read(&w.alerts, &caller(&w.staff), hrs)
        .await
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::NotFound);
    let err = alerts::inbox::mark_read(&w.alerts, &caller(&w.staff), Uuid::now_v7())
        .await
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::NotFound);
    assert_eq!(unread(&w, &w.hr).await, 1);

    // Mark all: only mine.
    assert_eq!(
        alerts::inbox::mark_all_read(&w.alerts, &caller(&w.staff))
            .await
            .unwrap(),
        4
    );
    assert_eq!(
        alerts::inbox::mark_all_read(&w.alerts, &caller(&w.staff))
            .await
            .unwrap(),
        0
    );
    assert_eq!(unread(&w, &w.staff).await, 0);
    assert_eq!(unread(&w, &w.hr).await, 1);

    // A garbage cursor is a 422, never a 500.
    let err = alerts::inbox::list(
        &w.alerts,
        &caller(&w.staff),
        NotificationFilter::default(),
        &PageRequest::new(None, Some("u_1_nope".into())).unwrap(),
    )
    .await
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::ValidationFailed);
}

/// T-0191: a notice about a payroll run stores the id of its legal entity; the name is read live, and
/// only an entity of the reader's own company has one.
#[tokio::test]
async fn a_notice_names_its_own_legal_entity_live() {
    let w = world().await;
    let other_tenant = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let entity = |tenant: TenantContext, name: &'static str| {
        let db = &w.db;
        async move {
            let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
            let id: Uuid = sqlx::query_scalar(
                "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', $2) RETURNING id",
            )
            .bind(tenant.tenant_id.as_uuid())
            .bind(name)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            tx.commit().await.unwrap();
            id
        }
    };
    let own = entity(w.tenant, "Own").await;
    let foreign = entity(other_tenant, "Foreign").await;
    let about = |legal_entity_id| {
        Notice::new(
            NotificationKind::ApprovalWaiting,
            EntityType::ApprovalRequest,
            Uuid::now_v7(),
        )
        .with(NotificationParams {
            request_type_code: Some("payroll_run".into()),
            period: Some("2026-11".into()),
            legal_entity_id,
            ..NotificationParams::default()
        })
    };
    let named = about(Some(own));
    notify(&w, &named, &[w.owner.membership_id]).await;
    for id in [Some(foreign), Some(Uuid::now_v7()), None] {
        notify(&w, &about(id), &[w.owner.membership_id]).await;
    }
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE legal_entities SET name_en = 'Renamed' WHERE tenant_id = $1 AND id = $2")
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(own)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let items = page(&w, &w.owner, false, 50, None).await.items;
    assert_eq!(items.len(), 4);
    for item in items {
        let name = item.legal_entity.map(|entity| entity.name_en);
        let expected = (item.entity_id == named.entity_id).then(|| "Renamed".to_owned());
        assert_eq!(name, expected);
    }
}

#[tokio::test]
async fn notifications_never_cross_tenants() {
    let w = world().await;
    let other_tenant = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        other_tenant,
        DefaultRole::HrAdmin,
    )
    .await;
    notify(&w, &letter(Uuid::now_v7()), &[w.staff.membership_id]).await;
    // Tenant A's producer naming B's member writes nothing (the member is not in A).
    assert_eq!(
        notify(&w, &letter(Uuid::now_v7()), &[stranger.membership_id]).await,
        0
    );
    // B's member sees nothing of A, and cannot mark A's notification.
    assert_eq!(unread(&w, &stranger).await, 0);
    assert!(page(&w, &stranger, false, 50, None).await.items.is_empty());
    let mine = page(&w, &w.staff, false, 50, None).await.items[0].id;
    let err = alerts::inbox::mark_read(&w.alerts, &caller(&stranger), mine)
        .await
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::NotFound);
    assert_eq!(
        alerts::inbox::mark_all_read(&w.alerts, &caller(&stranger))
            .await
            .unwrap(),
        0
    );
    assert_eq!(unread(&w, &w.staff).await, 1);
    // Under B's tenant context the table shows no row of A (RLS).
    let mut tx = w.db.app_user().begin_tenant(&other_tenant).await.unwrap();
    let visible: i64 = sqlx::query_scalar("SELECT count(*) FROM notifications")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(visible, 0);
}

#[tokio::test]
async fn hr_recipients_follow_the_permission_and_its_scope() {
    let w = world().await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let mut entities = Vec::new();
    for name in ["Synthetic A", "Synthetic B"] {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', $2) RETURNING id",
        )
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(name)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        entities.push(id);
    }
    tx.commit().await.unwrap();
    let (entity, other_entity) = (entities[0], entities[1]);
    let entity_officer = member(
        w.db.migrator(),
        w.db.app_user(),
        w.tenant,
        &[("hr_officer", DataScope::LegalEntity(entity))],
    )
    .await;
    let elsewhere_officer = member(
        w.db.migrator(),
        w.db.app_user(),
        w.tenant,
        &[("hr_officer", DataScope::LegalEntity(other_entity))],
    )
    .await;
    let mut tx = w.db.app_worker().begin_tenant(&w.tenant).await.unwrap();
    let holders = Holders::of(&mut tx, alerts::HR_ALERT_RECEIVE)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let subject = Subject {
        membership_id: Some(w.staff.membership_id),
        legal_entity_id: Some(entity),
        org_units: Vec::new(),
        managers: Vec::new(),
    };
    let mut covering = holders.covering(&subject);
    covering.sort();
    let mut expected = vec![
        w.hr.membership_id,
        w.owner.membership_id,
        entity_officer.membership_id,
    ];
    expected.sort();
    // The company-wide HR admin and owner (OWNER holds every permission) and the officer of that
    // entity; never the employee himself or an officer of another entity.
    assert_eq!(covering, expected);
    assert!(!covering.contains(&elsewhere_officer.membership_id));
    let mut company_wide = holders.company_wide();
    company_wide.sort();
    let mut expected_wide = vec![w.hr.membership_id, w.owner.membership_id];
    expected_wide.sort();
    assert_eq!(company_wide, expected_wide);
}

#[tokio::test]
async fn alert_settings_are_checked_audited_and_permissioned() {
    let w = world().await;
    let meta = RequestMeta::default();
    let defaults = alerts::settings::get(w.db.app_user(), &caller(&w.hr))
        .await
        .unwrap();
    assert_eq!(
        defaults,
        AlertSettings {
            lead_days: vec![60, 30, 7],
            custody_ack_days: 3,
            approval_pending_days: 3,
            disabled_kinds: Vec::new(),
        }
    );
    let wanted = AlertSettings {
        lead_days: vec![14, 90],
        custody_ack_days: 5,
        approval_pending_days: 2,
        disabled_kinds: vec![NotificationKind::ProbationEnding],
    };
    let saved = alerts::settings::update(w.db.app_user(), &caller(&w.owner), &meta, &wanted)
        .await
        .unwrap();
    assert_eq!(saved.lead_days, vec![90, 14]);
    assert_eq!(saved.custody_ack_days, 5);
    let mut tx = w.db.app_worker().begin_tenant(&w.tenant).await.unwrap();
    assert_eq!(alerts::settings::current(&mut tx).await.unwrap(), saved);
    tx.commit().await.unwrap();
    // One audit event per changed key.
    let mut tx = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE tenant_id = $1 AND action = 'tenancy.setting.update'",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(audited, 4);
    tx.commit().await.unwrap();
    assert_eq!(
        saved.disabled_kinds,
        vec![NotificationKind::ProbationEnding]
    );

    // The bank-account alert can never be switched off; a personal event kind neither.
    for (kind, code) in [
        (NotificationKind::BankAccountChanged, "NOT_SWITCHABLE"),
        (NotificationKind::LetterReady, "INVALID_VALUE"),
    ] {
        let err = alerts::settings::update(
            w.db.app_user(),
            &caller(&w.owner),
            &meta,
            &AlertSettings {
                disabled_kinds: vec![kind],
                ..saved.clone()
            },
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, ErrorCode::ValidationFailed);
        assert_eq!(err.details[0].field, "disabled_kinds");
        assert_eq!(err.details[0].code, code);
    }

    // Validation names the field of this object.
    let bad = AlertSettings {
        lead_days: vec![30, 30],
        custody_ack_days: 0,
        approval_pending_days: 3,
        disabled_kinds: Vec::new(),
    };
    let err = alerts::settings::update(w.db.app_user(), &caller(&w.owner), &meta, &bad)
        .await
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::ValidationFailed);
    let fields: Vec<(&str, &str)> = err
        .details
        .iter()
        .map(|d| (d.field.as_str(), d.code.as_str()))
        .collect();
    assert!(fields.contains(&("lead_days", "DUPLICATE")), "{fields:?}");
    assert!(
        fields.contains(&("custody_ack_days", "OUT_OF_RANGE")),
        "{fields:?}"
    );

    // An employee may neither read nor change them (403 before any validation).
    let err = alerts::settings::get(w.db.app_user(), &caller(&w.staff))
        .await
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::Forbidden);
    let err = alerts::settings::update(w.db.app_user(), &caller(&w.staff), &meta, &bad)
        .await
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::Forbidden);
    // Nothing changed by the refused calls.
    assert_eq!(
        alerts::settings::get(w.db.app_user(), &caller(&w.hr))
            .await
            .unwrap(),
        saved
    );
    // Back to the defaults: the rows go away (a default is never stored).
    let restored = alerts::settings::update(w.db.app_user(), &caller(&w.owner), &meta, &defaults)
        .await
        .unwrap();
    assert_eq!(restored, defaults);
}
