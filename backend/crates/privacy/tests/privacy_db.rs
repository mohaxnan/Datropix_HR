//! T-0242 slice 4 against a real PostgreSQL (TestDb): legal holds (right, case of the same employee, audit without the
//! reason, lift once, frozen after the lift, isolation) and notice acknowledgements (insert-only, one per version,
//! isolation, no update or delete for the runtime roles). Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use access::testing::{member_with_role, tenant_with_roles};
use access::{Caller, DefaultRole, Principal, Registry, RoleAccess};
use audit::RequestMeta;
use chrono::Utc;
use db::testing::{TestDb, owner_tenant_tx};
use kernel::{AppError, ErrorCode, SystemClock, TenantContext};
use privacy::acks::{self, NoticeChannel};
use privacy::holds::{self, LegalHoldInput, LegalHoldLiftInput, LegalHoldSource, Privacy};
use uuid::Uuid;

const REGISTRY: Registry = Registry::new(&[access::PERMISSIONS, privacy::PERMISSIONS]);
/// action, before_data, after_data.
type AuditRow = (String, Option<serde_json::Value>, Option<serde_json::Value>);

const VERSION: &str = "0123456789abcdef0123456789abcdef";

struct Company {
    tenant: TenantContext,
    owner: Principal,
    hr: Principal,
    employee_role: Principal,
    staff: [Uuid; 2],
}

async fn company(db: &TestDb) -> Company {
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let owner = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::Owner).await;
    let hr = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
    let employee_role =
        member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::Employee).await;
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let t = *tenant.tenant_id.as_uuid();
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'Synthetic Co') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let mut staff = [Uuid::nil(); 2];
    for (n, slot) in staff.iter_mut().enumerate() {
        *slot = sqlx::query_scalar(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
             family_name_en, nationality, gender, hire_date, legal_entity_id) \
             VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2026-01-01', $3) RETURNING id",
        )
        .bind(t)
        .bind(format!("PRV{n}"))
        .bind(entity)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
    Company {
        tenant,
        owner,
        hr,
        employee_role,
        staff,
    }
}

fn module(db: &TestDb) -> Privacy {
    Privacy::new(db.app_user().clone(), Arc::new(SystemClock))
}

fn caller(principal: Principal) -> Caller<'static> {
    Caller {
        principal,
        access: &RoleAccess,
    }
}

fn input(employee: Uuid, source: LegalHoldSource, source_id: Option<Uuid>) -> LegalHoldInput {
    LegalHoldInput {
        employee_id: employee,
        source,
        source_id,
        reason: "Synthetic labour case 7".into(),
        until: None,
    }
}

fn codes(error: &AppError) -> (ErrorCode, Vec<(String, String)>) {
    (
        error.code,
        error
            .details
            .iter()
            .map(|d| (d.field.clone(), d.code.clone()))
            .collect(),
    )
}

async fn violation_of(db: &TestDb, c: &Company, employee: Uuid) -> Uuid {
    let mut tx = owner_tenant_tx(db.migrator(), &c.tenant).await.unwrap();
    let id = sqlx::query_scalar(
        "INSERT INTO discipline_violations (tenant_id, employee_id, violation_code, occurred_on, discovered_on, \
         prior_count, occurrence, penalty_kind, daily_wage, deduction_amount, investigation_notes) \
         VALUES ($1, $2, 'absence_day', DATE '2026-03-01', DATE '2026-03-01', 0, 1, 'WRITTEN_WARNING', 0, 0, 'Synthetic') \
         RETURNING id",
    )
    .bind(c.tenant.tenant_id.as_uuid())
    .bind(employee)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

#[tokio::test]
async fn holds_need_the_right_name_a_case_of_the_same_employee_and_are_lifted_once() {
    let db = TestDb::create().await;
    let a = company(&db).await;
    let b = company(&db).await;
    let privacy = module(&db);
    let meta = RequestMeta::default();
    let [x, y] = a.staff;

    // Without privacy.hold.manage: 403, nothing stored.
    let refused = holds::place(
        &privacy,
        &caller(a.employee_role),
        &meta,
        &input(x, LegalHoldSource::Manual, None),
    )
    .await
    .unwrap_err();
    assert_eq!(refused.code, ErrorCode::Forbidden);
    let refused = holds::list(&privacy, &caller(a.employee_role), None)
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::Forbidden);

    // HR admin places a manual hold; it is active.
    let manual = holds::place(
        &privacy,
        &caller(a.hr),
        &meta,
        &input(x, LegalHoldSource::Manual, None),
    )
    .await
    .unwrap();
    assert!(manual.active);
    assert_eq!(manual.source_id, None);

    // A hold from a violation must name a case of the same employee.
    let case = violation_of(&db, &a, x).await;
    let wrong = holds::place(
        &privacy,
        &caller(a.hr),
        &meta,
        &input(y, LegalHoldSource::DisciplineViolation, Some(case)),
    )
    .await
    .unwrap_err();
    assert_eq!(
        codes(&wrong),
        (
            ErrorCode::ValidationFailed,
            vec![("source_id".into(), "UNKNOWN_ID".into())]
        )
    );
    let from_case = holds::place(
        &privacy,
        &caller(a.owner),
        &meta,
        &input(x, LegalHoldSource::DisciplineViolation, Some(case)),
    )
    .await
    .unwrap();
    assert_eq!(from_case.source_id, Some(case));
    // An unknown employee (another company's) is refused by name.
    let foreign = holds::place(
        &privacy,
        &caller(a.hr),
        &meta,
        &input(b.staff[0], LegalHoldSource::Manual, None),
    )
    .await
    .unwrap_err();
    assert_eq!(
        codes(&foreign),
        (
            ErrorCode::ValidationFailed,
            vec![("employee_id".into(), "UNKNOWN_ID".into())]
        )
    );

    // Isolation: tenant B sees none of A's holds.
    assert!(
        holds::list(&privacy, &caller(b.owner), None)
            .await
            .unwrap()
            .items
            .is_empty()
    );
    let hidden = holds::get(&privacy, &caller(b.owner), manual.id)
        .await
        .unwrap_err();
    assert_eq!(hidden.code, ErrorCode::NotFound);
    assert_eq!(
        holds::list(&privacy, &caller(a.hr), Some(x))
            .await
            .unwrap()
            .items
            .len(),
        2
    );

    // Lift once; a second lift is 409; the lifted hold is frozen in the database.
    let lift = LegalHoldLiftInput {
        reason: "Case closed".into(),
    };
    let lifted = holds::lift(&privacy, &caller(a.hr), &meta, manual.id, &lift)
        .await
        .unwrap();
    assert!(!lifted.active);
    assert!(lifted.lifted_at.is_some());
    let again = holds::lift(&privacy, &caller(a.hr), &meta, manual.id, &lift)
        .await
        .unwrap_err();
    assert_eq!(again.code, ErrorCode::Conflict);
    let other = holds::lift(&privacy, &caller(b.owner), &meta, manual.id, &lift)
        .await
        .unwrap_err();
    assert_eq!(other.code, ErrorCode::NotFound);
    let mut tx = db.app_user().begin_tenant(&a.tenant).await.unwrap();
    let frozen = sqlx::query(
        "UPDATE privacy_legal_holds SET lift_reason = 'changed' WHERE tenant_id = $1 AND id = $2",
    )
    .bind(a.tenant.tenant_id.as_uuid())
    .bind(manual.id)
    .execute(&mut *tx)
    .await
    .unwrap_err();
    assert_eq!(
        frozen.as_database_error().and_then(|e| e.code()).as_deref(),
        Some("23514")
    );
    drop(tx);
    let mut tx = db.app_user().begin_tenant(&a.tenant).await.unwrap();
    let delete = sqlx::query("DELETE FROM privacy_legal_holds WHERE tenant_id = $1")
        .bind(a.tenant.tenant_id.as_uuid())
        .execute(&mut *tx)
        .await
        .unwrap_err();
    assert_eq!(
        delete.as_database_error().and_then(|e| e.code()).as_deref(),
        Some("42501")
    );
    drop(tx);

    // Audited with ids only: the reasons never reach the audit log.
    let mut tx = owner_tenant_tx(db.migrator(), &a.tenant).await.unwrap();
    let audits: Vec<AuditRow> = sqlx::query_as(
        "SELECT action, before_data, after_data FROM audit_events \
         WHERE tenant_id = $1 AND entity_type = 'privacy_legal_hold' ORDER BY occurred_at, id",
    )
    .bind(a.tenant.tenant_id.as_uuid())
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let actions: Vec<&str> = audits
        .iter()
        .map(|(action, _, _)| action.as_str())
        .collect();
    assert_eq!(
        actions,
        [
            "privacy.legal_hold.place",
            "privacy.legal_hold.place",
            "privacy.legal_hold.lift"
        ]
    );
    for (_, before, after) in &audits {
        let text = format!("{before:?}{after:?}");
        assert!(!text.contains("Synthetic labour case"), "{text}");
        assert!(!text.contains("Case closed"), "{text}");
    }
    db.drop_database().await;
}

#[tokio::test]
async fn notice_acknowledgements_are_insert_only_one_per_version_and_isolated() {
    let db = TestDb::create().await;
    let a = company(&db).await;
    let b = company(&db).await;
    let x = a.staff[0];

    let mut tx = db.app_user().begin_tenant(&a.tenant).await.unwrap();
    let key = privacy::notice::SELF_PUNCH;
    assert!(!acks::acknowledged(&mut tx, x, key, VERSION).await.unwrap());
    assert!(
        acks::record(&mut tx, x, key, VERSION, NoticeChannel::Web, Utc::now())
            .await
            .unwrap()
    );
    // The same version again changes nothing.
    assert!(
        !acks::record(&mut tx, x, key, VERSION, NoticeChannel::Mobile, Utc::now())
            .await
            .unwrap()
    );
    assert!(acks::acknowledged(&mut tx, x, key, VERSION).await.unwrap());
    // A new version (e.g. a lowered retention) is not acknowledged yet.
    assert!(
        !acks::acknowledged(&mut tx, x, key, &"b".repeat(32))
            .await
            .unwrap()
    );
    let unknown = acks::record(
        &mut tx,
        x,
        "other.notice",
        VERSION,
        NoticeChannel::Web,
        Utc::now(),
    )
    .await
    .unwrap_err();
    assert_eq!(unknown.code, ErrorCode::ValidationFailed);
    let rows = acks::of_employee(&mut tx, x).await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].channel, NoticeChannel::Web);
    tx.commit().await.unwrap();

    // Never changed or withdrawn by a runtime role.
    for statement in [
        "UPDATE privacy_notice_acks SET text_version = repeat('b', 32) WHERE tenant_id = $1",
        "DELETE FROM privacy_notice_acks WHERE tenant_id = $1",
    ] {
        for database in [db.app_user(), db.app_worker()] {
            let mut tx = database.begin_tenant(&a.tenant).await.unwrap();
            let error = sqlx::query(statement)
                .bind(a.tenant.tenant_id.as_uuid())
                .execute(&mut *tx)
                .await
                .unwrap_err();
            assert_eq!(
                error.as_database_error().and_then(|e| e.code()).as_deref(),
                Some("42501"),
                "{statement}"
            );
        }
    }

    // Tenant B sees nothing of A's employee.
    let mut tx = db.app_user().begin_tenant(&b.tenant).await.unwrap();
    assert!(acks::of_employee(&mut tx, x).await.unwrap().is_empty());
    assert!(!acks::acknowledged(&mut tx, x, key, VERSION).await.unwrap());
    tx.commit().await.unwrap();
    db.drop_database().await;
}
