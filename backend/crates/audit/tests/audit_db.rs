//! audit::record and audit::list against a real PostgreSQL (db::testing harness, real `app_user`
//! role + RLS). Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use access::{
    AccessControl, Caller, DataScope, DenyAll, Grants, GrantsFuture, Permission, Principal,
};
use audit::{
    Action, Actor, ActorKind, AuditEvent, AuditFilter, RequestMeta, SECURITY_ALERT, redact,
};
use db::TenantTx;
use db::testing::TestDb;
use kernel::{ErrorCode, PageRequest, TenantContext, TenantId, Timestamp, UserId};
use serde_json::json;
use uuid::Uuid;

struct AllowAll;

impl AccessControl for AllowAll {
    fn grants<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _principal: &'a Principal,
        _permission: Permission,
    ) -> GrantsFuture<'a> {
        Box::pin(async { Ok(Grants::new([DataScope::All])) })
    }
}

async fn tenant(db: &TestDb) -> Principal {
    let tenant_id = TenantId::generate();
    sqlx::query("INSERT INTO tenants (id, name_ar, name_en) VALUES ($1, 'Synthetic', 'Synthetic')")
        .bind(tenant_id.as_uuid())
        .execute(db.migrator())
        .await
        .unwrap();
    Principal {
        tenant: TenantContext { tenant_id },
        user_id: UserId::generate(),
        membership_id: Uuid::now_v7(),
    }
}

const UPDATE: Action = Action::new("synthetic.thing.update");
const ALERT: Action = Action::new("security_alert.role.change");

async fn record(db: &TestDb, principal: &Principal, actor: Actor, event: AuditEvent) -> Uuid {
    let mut tx = db.app_user().begin_tenant(&principal.tenant).await.unwrap();
    let meta = RequestMeta {
        request_id: Some(Uuid::now_v7()),
        ip: Some("192.0.2.10".parse().unwrap()),
    };
    let id = audit::record(&mut tx, &actor, &meta, event).await.unwrap();
    tx.commit().await.unwrap();
    id
}

fn event(action: Action, entity_type: &'static str, entity_id: Option<Uuid>) -> AuditEvent {
    AuditEvent {
        action,
        entity_type,
        entity_id,
        before: Some(json!({"name": "old", "status": "same"})),
        after: Some(json!({"name": "new", "status": "same"})),
    }
}

#[tokio::test]
async fn record_stores_who_what_and_only_changed_non_secret_values() {
    let db = TestDb::create().await;
    let principal = tenant(&db).await;
    let caller = Caller {
        principal,
        access: &AllowAll,
    };
    let entity = Uuid::now_v7();
    let secret = "SYNTHETIC-SECRET-1";
    record(
        &db,
        &principal,
        Actor::from_principal(&principal),
        AuditEvent {
            action: UPDATE,
            entity_type: "thing",
            entity_id: Some(entity),
            before: Some(json!({"name": "old", "password_hash": secret, "status": "same"})),
            after: Some(
                json!({"name": "new", "password_hash": "SYNTHETIC-SECRET-2", "status": "same"}),
            ),
        },
    )
    .await;

    let page = audit::list(
        db.app_user(),
        &caller,
        &AuditFilter::default(),
        &PageRequest::new(None, None).unwrap(),
        &[],
    )
    .await
    .unwrap();
    let view = &page.items[0];
    assert_eq!(view.actor_kind, ActorKind::User);
    assert_eq!(view.actor_user_id, Some(*principal.user_id.as_uuid()));
    assert_eq!(view.action, "synthetic.thing.update");
    assert_eq!(view.entity_id, Some(entity));
    assert_eq!(
        view.before,
        Some(json!({"name": "old", "password_hash": redact::REDACTED}))
    );
    assert_eq!(
        view.after,
        Some(json!({"name": "new", "password_hash": redact::CHANGED}))
    );
    assert_eq!(view.ip.as_deref(), Some("192.0.2.10"));
    assert!(view.request_id.is_some());
    assert!(!view.has_encrypted_values);

    // Nothing of the secret reached the table (AC-A3), whatever column.
    let mut tx = db.app_user().begin_tenant(&principal.tenant).await.unwrap();
    let leaked: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE strpos(to_jsonb(audit_events)::text, $1) > 0",
    )
    .bind("SYNTHETIC-SECRET")
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(leaked, 0);
    db.drop_database().await;
}

#[tokio::test]
async fn list_filters_paginates_and_stays_inside_the_tenant() {
    let db = TestDb::create().await;
    let a = tenant(&db).await;
    let b = tenant(&db).await;
    let allow = AllowAll;
    let caller_a = Caller {
        principal: a,
        access: &allow,
    };
    let entity = Uuid::now_v7();
    let other_user = UserId::generate();

    record(
        &db,
        &a,
        Actor::from_principal(&a),
        event(UPDATE, "thing", Some(entity)),
    )
    .await;
    record(&db, &a, Actor::System, event(UPDATE, "other_thing", None)).await;
    record(
        &db,
        &a,
        Actor::User {
            user_id: other_user,
            membership_id: None,
        },
        event(ALERT, "membership_role", Some(Uuid::now_v7())),
    )
    .await;
    record(
        &db,
        &b,
        Actor::from_principal(&b),
        event(UPDATE, "thing", Some(entity)),
    )
    .await;

    let all = PageRequest::new(None, None).unwrap();
    let list = |filter: AuditFilter| {
        let caller = caller_a;
        let all = all.clone();
        let db = db.app_user().clone();
        async move {
            audit::list(&db, &caller, &filter, &all, &[])
                .await
                .unwrap()
                .items
        }
    };

    let every = list(AuditFilter::default()).await;
    assert_eq!(every.len(), 3, "tenant B's event is never visible to A");
    assert_eq!(every[0].action, ALERT.code(), "newest first");

    let by_entity = list(AuditFilter {
        entity_type: Some("thing".into()),
        entity_id: Some(entity),
        ..Default::default()
    })
    .await;
    assert_eq!(by_entity.len(), 1);
    let by_actor = list(AuditFilter {
        actor_user_id: Some(*other_user.as_uuid()),
        ..Default::default()
    })
    .await;
    assert_eq!(by_actor.len(), 1);
    assert_eq!(by_actor[0].action.split('.').next(), Some(SECURITY_ALERT));
    let by_action = list(AuditFilter {
        action: Some(UPDATE.code().into()),
        ..Default::default()
    })
    .await;
    assert_eq!(by_action.len(), 2);
    let system = by_action
        .iter()
        .find(|e| e.actor_kind == ActorKind::System)
        .unwrap();
    assert_eq!(system.actor_user_id, None);

    let newest = every[0].occurred_at;
    let in_range = list(AuditFilter {
        from: Some(newest),
        ..Default::default()
    })
    .await;
    assert_eq!(in_range.len(), 1);
    let before_newest = list(AuditFilter {
        to: Some(newest),
        ..Default::default()
    })
    .await;
    assert_eq!(before_newest.len(), 2);
    let future = Timestamp::from(newest.as_datetime() + chrono::Duration::days(1));
    assert!(
        list(AuditFilter {
            from: Some(future),
            ..Default::default()
        })
        .await
        .is_empty()
    );

    // Cursor pagination walks every event exactly once.
    let mut seen = Vec::new();
    let mut cursor = None;
    loop {
        let page = audit::list(
            db.app_user(),
            &caller_a,
            &AuditFilter::default(),
            &PageRequest::new(Some(1), cursor).unwrap(),
            &[],
        )
        .await
        .unwrap();
        seen.extend(page.items.iter().map(|e| e.id));
        if !page.page.has_more() {
            break;
        }
        cursor = page.page.next_cursor().map(str::to_owned);
    }
    assert_eq!(seen, every.iter().map(|e| e.id).collect::<Vec<_>>());

    // Bad input is a validation error naming the field.
    let error = audit::list(
        db.app_user(),
        &caller_a,
        &AuditFilter {
            action: Some("not an action".into()),
            ..Default::default()
        },
        &all,
        &[],
    )
    .await
    .unwrap_err();
    assert_eq!(
        (error.code, error.details[0].field.as_str()),
        (ErrorCode::ValidationFailed, "action")
    );
    db.drop_database().await;
}

#[tokio::test]
async fn reading_the_log_needs_the_permission() {
    let db = TestDb::create().await;
    let principal = tenant(&db).await;
    let error = audit::list(
        db.app_user(),
        &Caller {
            principal,
            access: &DenyAll,
        },
        &AuditFilter::default(),
        &PageRequest::new(None, None).unwrap(),
        &[],
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    db.drop_database().await;
}

#[tokio::test]
async fn an_invalid_event_is_refused_and_nothing_is_written() {
    let db = TestDb::create().await;
    let principal = tenant(&db).await;
    let mut tx = db.app_user().begin_tenant(&principal.tenant).await.unwrap();
    let not_object = AuditEvent {
        action: UPDATE,
        entity_type: "thing",
        entity_id: None,
        before: Some(json!([1, 2])),
        after: None,
    };
    let error = audit::record(&mut tx, &Actor::System, &RequestMeta::default(), not_object)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Internal);
    let bad_type = AuditEvent {
        entity_type: "Bad Type",
        ..event(UPDATE, "x", None)
    };
    assert!(
        audit::record(&mut tx, &Actor::System, &RequestMeta::default(), bad_type)
            .await
            .is_err()
    );
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_events")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(count, 0);
    tx.rollback().await.unwrap();
    db.drop_database().await;
}

/// T-0223: what others committed since the mark, and its own rows; nothing of another company.
#[tokio::test]
async fn the_trail_shows_what_was_committed_meanwhile() {
    let db = TestDb::create().await;
    let principal = tenant(&db).await;
    let stranger = tenant(&db).await;
    let change = || event(UPDATE, "thing", None);
    record(&db, &principal, Actor::System, change()).await;

    let mut open = db.app_user().begin_tenant(&principal.tenant).await.unwrap();
    let one = Uuid::now_v7();
    audit::record_decision(&mut open, UPDATE, ("thing", one), "PENDING", "APPROVED")
        .await
        .unwrap();
    let mut mine = db.app_user().begin_tenant(&principal.tenant).await.unwrap();
    let mark = audit::trail::mark(&mut mine).await.unwrap();
    let since = async |tx: &mut TenantTx| {
        audit::trail::since(tx, &mark, &["security_alert"])
            .await
            .unwrap()
    };
    // Another company's, a module left out, and a change that is not committed yet.
    record(&db, &stranger, Actor::System, change()).await;
    record(&db, &principal, Actor::System, event(ALERT, "role", None)).await;
    assert!(since(&mut mine).await.is_empty());

    // Written before the mark, committed after it.
    open.commit().await.unwrap();
    let found = since(&mut mine).await;
    assert_eq!(found.len(), 1);
    assert_eq!(
        (found[0].action.as_str(), found[0].entity_id),
        (UPDATE.code(), Some(one))
    );
    assert_eq!(found[0].after, Some(json!({"status": "APPROVED"})));

    // Its own rows are among them, also one written inside a savepoint.
    let meta = RequestMeta::default();
    for statement in ["SAVEPOINT part", "RELEASE SAVEPOINT part"] {
        sqlx::query(statement).execute(&mut *mine).await.unwrap();
        audit::record(&mut mine, &Actor::System, &meta, change())
            .await
            .unwrap();
    }
    assert_eq!(since(&mut mine).await.len(), 3);
    mine.rollback().await.unwrap();
    db.drop_database().await;
}
