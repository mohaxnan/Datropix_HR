//! T-0244 slice 3 against a real PostgreSQL: the amounts of a run need `payroll.run.edit_amounts`, apart from
//! preparing it. Who holds `payroll.run.manage` without it creates, calculates and sends the run but adds, changes
//! and deletes no entry (single, bulk, Excel, the names offered while typing); who holds it without the manage
//! right changes entries but does not calculate. Every entry write says in its audit row where it came from
//! (`source`). Another company's run is not found. Migration 0099 gives the new right to every role that held the
//! manage right before it, with the same reach. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member, member_with_role, tenant_with_roles};
use access::{Caller, DataScope, DefaultRole, Principal, Registry, RoleAccess};
use audit::RequestMeta;
use chrono::{NaiveDate, TimeZone, Utc};
use db::Database;
use db::testing::TestDb;
use kernel::{AppError, CivilDate, ErrorCode, FakeClock, Money, TenantContext, TenantId};
use payroll::Payroll;
use payroll::corrections::PayslipCorrectionCancelReason;
use payroll::deduction_limit::{CourtDecisionInput, PayrollDifferenceConsentInput};
use payroll::runs::{
    EntryKind, EntrySource, PayrollRunInput, RunEntriesInput, RunEntry, RunEntryInput,
    RunEntryUpdate, RunStatus,
};
use uuid::Uuid;

static ACCESS: RoleAccess = RoleAccess;
const REGISTRY: Registry = Registry::new(&[
    alerts::PERMISSIONS,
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
    /// A company role with `payroll.run.read`, `payroll.run.manage` and the approvals rights to send a run.
    preparer: Principal,
    /// A company role with `payroll.run.read` and `payroll.run.edit_amounts`.
    editor: Principal,
    /// HR_ADMIN of another company.
    stranger: Principal,
    entity: Uuid,
    people: [Uuid; 2],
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

async fn custom_role(app_user: &Database, tenant: TenantContext, code: &str, codes: &[&str]) {
    let mut tx = app_user.begin_tenant(&tenant).await.unwrap();
    let role_id: Uuid = sqlx::query_scalar(
        "INSERT INTO roles (tenant_id, code, name_ar, name_en) VALUES ($1, $2, 'دور', 'Custom') RETURNING id",
    )
    .bind(tenant.tenant_id.as_uuid())
    .bind(code)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    for permission in codes {
        sqlx::query(
            "INSERT INTO role_permissions (tenant_id, role_id, permission_code) VALUES ($1, $2, $3)",
        )
        .bind(tenant.tenant_id.as_uuid())
        .bind(role_id)
        .bind(permission)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
}

/// 11 March 2027: January 2027 is over, and nobody has a punch.
async fn world() -> World {
    let db = TestDb::create().await;
    let (migrator, app) = (db.migrator(), db.app_user());
    let tenant = tenant_with_roles(migrator, app, &REGISTRY).await;
    // The default approval chain waits for the owner.
    member_with_role(migrator, app, tenant, DefaultRole::Owner).await;
    custom_role(
        app,
        tenant,
        "payroll_preparer",
        &[
            "payroll.run.read",
            "payroll.run.manage",
            "approvals.request.submit",
            "approvals.type.read",
        ],
    )
    .await;
    custom_role(
        app,
        tenant,
        "amount_editor",
        &["payroll.run.read", "payroll.run.edit_amounts"],
    )
    .await;
    let preparer = member(
        migrator,
        app,
        tenant,
        &[("payroll_preparer", DataScope::All)],
    )
    .await;
    let editor = member(migrator, app, tenant, &[("amount_editor", DataScope::All)]).await;
    let other = tenant_with_roles(migrator, app, &REGISTRY).await;
    let stranger = member_with_role(migrator, app, other, DefaultRole::HrAdmin).await;
    let t = *tenant.tenant_id.as_uuid();
    let mut tx = app.begin_tenant(&tenant).await.unwrap();
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en, mhrsd_office_code, mhrsd_sequence) \
         VALUES ($1, 'منشأة', 'Synthetic Main', '1', '12345') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO tenant_settings (tenant_id, key, value_type, value) \
         VALUES ($1, 'payroll.attendance_source', 'string', '\"LIVE\"')",
    )
    .bind(t)
    .execute(&mut *tx)
    .await
    .unwrap();
    let mut people = [Uuid::nil(); 2];
    for (index, code) in ["E1", "E2"].into_iter().enumerate() {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
             family_name_en, nationality, gender, hire_date, legal_entity_id) \
             VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', '2020-01-01', $3) \
             RETURNING id",
        )
        .bind(t)
        .bind(code)
        .bind(entity)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, weekly_hours, basic_salary, \
             housing_allowance) VALUES ($1, $2, 'INDEFINITE', DATE '2020-01-01', 48, 500000, 100000)",
        )
        .bind(t)
        .bind(id)
        .execute(&mut *tx)
        .await
        .unwrap();
        people[index] = id;
    }
    tx.commit().await.unwrap();
    let module = Payroll::new(
        db.app_user().clone(),
        Arc::new(FakeClock::new(
            Utc.with_ymd_and_hms(2027, 3, 11, 9, 0, 0).unwrap(),
        )),
        Arc::new(leave::calendar::LeaveCalendar),
        None,
    );
    World {
        db,
        tenant,
        module,
        preparer,
        editor,
        stranger,
        entity,
        people,
    }
}

fn bonus(employee_id: Uuid, halalas: i64) -> RunEntryInput {
    RunEntryInput {
        employee_id,
        kind: EntryKind::Addition,
        code: Some("BONUS".to_owned()),
        name_ar: None,
        name_en: None,
        amount: Some(Money::from_halalas(halalas)),
        overtime_minutes: None,
        days: None,
        note: None,
        idempotency_key: None,
        consent_on: None,
        reason: None,
    }
    payment_way: None,
        payment_way: None,
    }
}

fn bulk_bonus(employee_ids: Vec<Uuid>, halalas: i64) -> RunEntriesInput {
    RunEntriesInput {
        employee_ids,
        kind: EntryKind::Addition,
        code: Some("BONUS".to_owned()),
        name_ar: None,
        name_en: None,
        amount: Some(Money::from_halalas(halalas)),
        overtime_minutes: None,
        days: None,
        note: None,
        idempotency_key: None,
        reason: None,
    }
    payment_way: None,
        payment_way: None,
    }
}

fn new_amount(entry: &RunEntry, halalas: i64) -> RunEntryUpdate {
    RunEntryUpdate {
        expected_version: entry.version,
        amount: Some(Money::from_halalas(halalas)),
        ..RunEntryUpdate::default()
    }
}

/// Every entry write a person may not make: one entry (both places), bulk, change, delete, the Excel file and
/// the names offered while typing. Each must fail with `code`.
async fn every_entry_write_fails(
    w: &World,
    who: &Principal,
    run: Uuid,
    entry: &RunEntry,
    code: ErrorCode,
) {
    let (module, as_him) = (&w.module, caller(who));
    let errors: Vec<AppError> = vec![
        payroll::runs::add_entry(module, &as_him, &meta(), run, &bonus(w.people[0], 100))
            .await
            .unwrap_err(),
        payroll::runs::add_entry_from(
            module,
            &as_him,
            &meta(),
            run,
            &bonus(w.people[0], 100),
            EntrySource::TableCell,
        )
        .await
        .unwrap_err(),
        payroll::runs::add_entries(
            module,
            &as_him,
            &meta(),
            run,
            &bulk_bonus(w.people.to_vec(), 100),
        )
        .await
        .unwrap_err(),
        payroll::runs::update_entry_from(
            module,
            &as_him,
            &meta(),
            run,
            entry.id,
            &new_amount(entry, 1),
            EntrySource::TableCell,
        )
        .await
        .unwrap_err(),
        payroll::runs::delete_entry(module, &as_him, &meta(), run, entry.id, entry.version)
            .await
            .unwrap_err(),
        payroll::entry_import::begin(module, &as_him, run)
            .await
            .unwrap_err(),
    ];
    for error in &errors {
        assert_eq!(error.code, code, "{error:?}");
    }
    if code == ErrorCode::Forbidden {
        let names = payroll::entry_names::suggest(module, &as_him, EntryKind::Addition, Some("مك"), None)
            .await
            .unwrap_err();
        assert_eq!(names.code, ErrorCode::Forbidden);
    }
}

async fn entry_count(w: &World, run: Uuid) -> i64 {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let count = sqlx::query_scalar("SELECT count(*) FROM payroll_run_entries WHERE run_id = $1")
        .bind(run)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    count
}

/// (action, source) of every entry audit row of the company, sorted.
async fn audited_sources(w: &World) -> Vec<(String, Option<String>)> {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let mut rows: Vec<(String, Option<String>)> = sqlx::query_as(
        "SELECT action, after_data ->> 'source' FROM audit_events WHERE entity_type = 'payroll_run_entry'",
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    rows.sort();
    rows
}

#[tokio::test]
async fn amounts_need_their_own_right_and_say_where_they_were_changed() {
    let w = world().await;
    let (preparer, editor) = (caller(&w.preparer), caller(&w.editor));
    let input = PayrollRunInput {
        legal_entity_id: w.entity,
        month: "2027-01".into(),
    };
    // The preparer creates the run.
    let run = payroll::runs::create(&w.module, &preparer, &meta(), &input)
        .await
        .unwrap()
        .id;

    // The amount editor adds from a table cell, changes it there and adds one entry for both.
    let cell = payroll::runs::add_entry_from(
        &w.module,
        &editor,
        &meta(),
        run,
        &bonus(w.people[0], 50_000),
        EntrySource::TableCell,
    )
    .await
    .unwrap();
    let cell = payroll::runs::update_entry_from(
        &w.module,
        &editor,
        &meta(),
        run,
        cell.id,
        &new_amount(&cell, 60_000),
        EntrySource::TableCell,
    )
    .await
    .unwrap();
    assert_eq!(cell.amount, Some(Money::from_halalas(60_000)));
    let both = payroll::runs::add_entries(
        &w.module,
        &editor,
        &meta(),
        run,
        &bulk_bonus(w.people.to_vec(), 10_000),
    )
    .await
    .unwrap();
    assert_eq!(both.items.len(), 2);
    // From the list, without naming a place: ENTRY_LIST.
    let listed =
        payroll::runs::add_entry(&w.module, &editor, &meta(), run, &bonus(w.people[1], 7_000))
            .await
            .unwrap();
    payroll::runs::delete_entry(&w.module, &editor, &meta(), run, listed.id, listed.version)
        .await
        .unwrap();
    let names = payroll::entry_names::suggest(&w.module, &editor, EntryKind::Addition, None, None)
        .await
        .unwrap();
    assert!(!names.items.is_empty());
    payroll::entry_import::begin(&w.module, &editor, run)
        .await
        .unwrap();
    // He does not calculate.
    let refused = payroll::runs::calculate_run(&w.module, &editor, &meta(), run)
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::Forbidden);

    // The preparer changes no amount, by any way, and nothing is written.
    let before = entry_count(&w, run).await;
    assert_eq!(before, 3);
    every_entry_write_fails(&w, &w.preparer, run, &cell, ErrorCode::Forbidden).await;
    assert_eq!(entry_count(&w, run).await, before);
    // But he calculates and sends the run.
    let calculated = payroll::runs::calculate_run(&w.module, &preparer, &meta(), run)
        .await
        .unwrap();
    assert_eq!(calculated.status, RunStatus::Calculated);
    let sent = payroll::runs::review(&w.module, &preparer, &meta(), run)
        .await
        .unwrap();
    assert_eq!(sent.status, RunStatus::Reviewed);

    // Another company's HR administrator finds no such run.
    every_entry_write_fails(&w, &w.stranger, run, &cell, ErrorCode::NotFound).await;
    assert_eq!(entry_count(&w, run).await, before);

    // Every entry write says where it came from; the refused ones wrote nothing.
    let cell_source = Some("TABLE_CELL".to_owned());
    let mut expected = vec![
        ("payroll.entry.create".to_owned(), cell_source.clone()),
        ("payroll.entry.update".to_owned(), cell_source),
        ("payroll.entry.create".to_owned(), Some("BULK".to_owned())),
        ("payroll.entry.create".to_owned(), Some("BULK".to_owned())),
        (
            "payroll.entry.create".to_owned(),
            Some("ENTRY_LIST".to_owned()),
        ),
        (
            "payroll.entry.delete".to_owned(),
            Some("ENTRY_LIST".to_owned()),
        ),
    ];
    expected.sort();
    assert_eq!(audited_sources(&w).await, expected);
    w.db.drop_database().await;
}

/// s775-1: payslip corrections, the consent to take back a difference and court decisions move money, so they need
/// both rights: the manage right alone and the amounts right alone are refused, before anything is read.
#[tokio::test]
async fn money_moving_payroll_writes_need_both_rights() {
    let w = world().await;
    let day = CivilDate::from_naive(NaiveDate::from_ymd_opt(2027, 3, 1).unwrap());
    let decision = CourtDecisionInput {
        reference: "SYNTHETIC-1".to_owned(),
        decided_on: day,
        month_amount: Some(Money::from_halalas(10_000)),
        share_bp: None,
    };
    let consent = PayrollDifferenceConsentInput {
        employee_id: w.people[0],
        month: "2027-01".to_owned(),
        amount: Money::from_halalas(10_000),
        consent_on: Some(day),
    };
    for who in [&w.preparer, &w.editor] {
        let as_him = caller(who);
        let module = &w.module;
        let errors: Vec<AppError> = vec![
            payroll::deduction_limit::create_court_decision(
                module,
                &as_him,
                &meta(),
                w.people[0],
                &decision,
            )
            .await
            .unwrap_err(),
            payroll::deduction_limit::end_court_decision(module, &as_him, &meta(), Uuid::now_v7())
                .await
                .unwrap_err(),
            payroll::deduction_limit::record_consent(
                module,
                &as_him,
                &meta(),
                Uuid::now_v7(),
                &consent,
            )
            .await
            .unwrap_err(),
            payroll::corrections::cancel(
                module,
                &as_him,
                &meta(),
                Uuid::now_v7(),
                PayslipCorrectionCancelReason::Mistake,
            )
            .await
            .unwrap_err(),
        ];
        for error in &errors {
            assert_eq!(error.code, ErrorCode::Forbidden, "{error:?}");
        }
    }
    w.db.drop_database().await;
}

/// Migration 0099: every role that held `payroll.run.manage` before it (default, tuned or the company's own)
/// holds `payroll.run.edit_amounts` after it, with the same reach; no other role gets it.
#[tokio::test]
async fn the_migration_keeps_every_role_able_to_change_amounts() {
    let db = TestDb::create_empty().await;
    let migrator = db.migrator();
    // Everything before T-0244 S3's 0099.
    db::migrations::MIGRATOR.run_to(98, migrator).await.unwrap();
    let tenant = TenantContext {
        tenant_id: TenantId::generate(),
    };
    sqlx::query("INSERT INTO tenants (id, name_ar, name_en) VALUES ($1, 'شركة', 'Synthetic Co')")
        .bind(tenant.tenant_id.as_uuid())
        .execute(migrator)
        .await
        .unwrap();
    let mut tx = db::testing::owner_tenant_tx(migrator, &tenant)
        .await
        .unwrap();
    let mut roles = Vec::new();
    for (code, is_system, codes, reach) in [
        (
            "hr_admin",
            true,
            &["payroll.run.read", "payroll.run.manage"][..],
            "ASSIGNED",
        ),
        (
            "payroll_maker",
            false,
            &["payroll.run.read", "payroll.run.manage"][..],
            "TEAM",
        ),
        (
            "payroll_reader",
            false,
            &["payroll.run.read"][..],
            "ASSIGNED",
        ),
    ] {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO roles (tenant_id, code, name_ar, name_en, is_system) VALUES ($1, $2, 'دور', 'Role', $3) \
             RETURNING id",
        )
        .bind(tenant.tenant_id.as_uuid())
        .bind(code)
        .bind(is_system)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        for permission in codes {
            sqlx::query(
                "INSERT INTO role_permissions (tenant_id, role_id, permission_code, reach) VALUES ($1, $2, $3, $4)",
            )
            .bind(tenant.tenant_id.as_uuid())
            .bind(id)
            .bind(permission)
            .bind(reach)
            .execute(&mut *tx)
            .await
            .unwrap();
        }
        roles.push((code, id));
    }
    tx.commit().await.unwrap();

    db::migrations::MIGRATOR.run(migrator).await.unwrap();

    let mut tx = db::testing::owner_tenant_tx(migrator, &tenant)
        .await
        .unwrap();
    let mut found = Vec::new();
    for (code, id) in &roles {
        let reach: Option<String> = sqlx::query_scalar(
            "SELECT reach FROM role_permissions WHERE role_id = $1 AND permission_code = 'payroll.run.edit_amounts'",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .unwrap();
        found.push((*code, reach));
    }
    tx.rollback().await.unwrap();
    assert_eq!(
        found,
        [
            ("hr_admin", Some("ASSIGNED".to_owned())),
            ("payroll_maker", Some("TEAM".to_owned())),
            ("payroll_reader", None),
        ]
    );
    let forced: bool = sqlx::query_scalar(
        "SELECT relforcerowsecurity FROM pg_class WHERE oid = 'public.role_permissions'::regclass",
    )
    .fetch_one(migrator)
    .await
    .unwrap();
    assert!(
        forced,
        "FORCE ROW LEVEL SECURITY is back on role_permissions"
    );
    db.drop_database().await;
}
