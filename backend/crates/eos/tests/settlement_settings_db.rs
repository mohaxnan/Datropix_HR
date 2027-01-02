//! T-0290 S-C against a real PostgreSQL (migration 0156): what a company states about settlements is stored, versioned, audited and
//! has no effect; the least days of leave never touch what is paid at the end of service. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member_with_role, tenant_with_roles};
use access::{Caller, DefaultRole, Principal, Registry, RoleAccess};
use audit::RequestMeta;
use chrono::{TimeZone, Utc};
use db::testing::TestDb;
use eos::Eos;
use eos::rules::TerminationType;
use eos::settlement_settings::{
    self, GroupLeavePay, GroupLeavePayInput, LeavePayAllowance, LeavePayBasis,
    SettlementSettingName, SettlementSettings, SettlementSettingsInput,
};
use eos::settlements::{self, SettlementInput};
use kernel::{AppError, CivilDate, ErrorCode, FakeClock, TenantContext};
use uuid::Uuid;

static ACCESS: RoleAccess = RoleAccess;
const REGISTRY: Registry = Registry::new(&[
    access::PERMISSIONS,
    tenancy::PERMISSIONS,
    approvals::PERMISSIONS,
    people::PERMISSIONS,
    leave::PERMISSIONS,
    loans::PERMISSIONS,
    custody::PERMISSIONS,
    eos::PERMISSIONS,
]);

struct World {
    db: TestDb,
    tenant: TenantContext,
    eos: Eos,
    hr: Principal,
    employee: Uuid,
}

fn caller(principal: &Principal) -> Caller<'_> {
    Caller {
        principal: *principal,
        access: &ACCESS,
    }
}

async fn world() -> World {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let hr = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
    let t = *tenant.tenant_id.as_uuid();
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'Synthetic Co') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let employee: Uuid = sqlx::query_scalar(
        "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
         family_name_en, nationality, gender, hire_date, legal_entity_id) \
         VALUES ($1, 'E1', 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2020-01-01', $2) RETURNING id",
    )
    .bind(t)
    .bind(entity)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, weekly_hours, basic_salary, \
         housing_allowance, other_allowances) \
         VALUES ($1, $2, 'INDEFINITE', DATE '2020-01-01', 40, 600000, 200000, 100000)",
    )
    .bind(t)
    .bind(employee)
    .execute(&mut *tx)
    .await
    .unwrap();
    leave::ensure_setup(&mut tx).await.unwrap();
    sqlx::query(
        "INSERT INTO leave_balances (tenant_id, employee_id, leave_type_code, adjustment_x100, used_x100) \
         VALUES ($1, $2, 'annual', 300, 0)",
    )
    .bind(t)
    .bind(employee)
    .execute(&mut *tx)
    .await
    .unwrap();
    // One allowance in use and one that was switched off.
    sqlx::query(
        "INSERT INTO payroll_allowances (tenant_id, code, name_ar, name_en, stopped_at) \
         VALUES ($1, 'PHONE_X', 'بدل هاتف خاص', 'Own phone', NULL), ($1, 'OLD_X', 'بدل قديم', NULL, now())",
    )
    .bind(t)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    // 2026-12-11 12:00 Riyadh.
    let clock = Arc::new(FakeClock::new(
        Utc.with_ymd_and_hms(2026, 12, 11, 9, 0, 0).unwrap(),
    ));
    World {
        eos: Eos::new(db.app_user().clone(), clock),
        db,
        tenant,
        hr,
        employee,
    }
}

async fn get(w: &World, who: &Principal) -> Result<SettlementSettings, AppError> {
    settlement_settings::get(&w.eos, &caller(who)).await
}

async fn set(
    w: &World,
    who: &Principal,
    days: Option<i32>,
    expected_version: i32,
) -> Result<SettlementSettings, AppError> {
    let input = SettlementSettingsInput {
        final_needs_sheet: true,
        leave_needs_sheet: true,
        advance_min_days: days,
        expected_version,
    };
    settlement_settings::set(&w.eos, &caller(who), &RequestMeta::default(), &input).await
}

async fn choose(
    w: &World,
    group: Uuid,
    basis: LeavePayBasis,
    codes: &[&str],
    expected_version: i32,
) -> Result<SettlementSettings, AppError> {
    let input = GroupLeavePayInput {
        basis,
        allowance_codes: codes.iter().map(|code| (*code).to_owned()).collect(),
        expected_version,
    };
    settlement_settings::set_group(
        &w.eos,
        &caller(&w.hr),
        &RequestMeta::default(),
        group,
        &input,
    )
    .await
}

fn told(error: &AppError) -> Vec<(&str, &str)> {
    error
        .details
        .iter()
        .map(|one| (one.field.as_str(), one.code.as_str()))
        .collect()
}

fn codes(group: &GroupLeavePay) -> (Vec<&str>, Vec<&str>) {
    fn list(items: &[LeavePayAllowance]) -> Vec<&str> {
        items.iter().map(|one| one.code.as_str()).collect()
    }
    (list(&group.allowances), list(&group.left_out))
}

async fn audited(w: &World, action: &str) -> i64 {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let count = sqlx::query_scalar("SELECT count(*) FROM audit_events WHERE action = $1")
        .bind(action)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    count
}

#[tokio::test]
async fn the_settings_are_saved_and_every_answer_says_they_have_no_effect() {
    let w = world().await;
    let nothing = get(&w, &w.hr).await.unwrap();
    assert_eq!(
        (
            nothing.final_needs_sheet,
            nothing.leave_needs_sheet,
            nothing.advance_min_days,
            nothing.version
        ),
        (false, false, None, 0)
    );
    assert!(nothing.may_change);
    assert_eq!(
        nothing.not_in_effect,
        [
            SettlementSettingName::FinalNeedsSheet,
            SettlementSettingName::LeaveNeedsSheet,
            SettlementSettingName::AdvanceMinDays,
            SettlementSettingName::LeavePayBasis,
        ]
    );
    for days in [0, 32] {
        let refused = set(&w, &w.hr, Some(days), 0).await.unwrap_err();
        assert_eq!(told(&refused), [("advance_min_days", "OUT_OF_RANGE")]);
    }
    let saved = set(&w, &w.hr, Some(5), 0).await.unwrap();
    assert_eq!((saved.advance_min_days, saved.version), (Some(5), 1));
    assert_eq!(saved.not_in_effect.len(), 4);
    // Saving what stands changes nothing; an older version is refused.
    assert_eq!(set(&w, &w.hr, Some(5), 1).await.unwrap().version, 1);
    let stale = set(&w, &w.hr, None, 0).await.unwrap_err();
    assert_eq!(stale.code, ErrorCode::Conflict);
    assert_eq!(told(&stale), [("expected_version", "STALE_VERSION")]);
    assert_eq!(set(&w, &w.hr, None, 1).await.unwrap().version, 2);
    assert_eq!(audited(&w, "eos.settlement_settings.update").await, 2);

    // An officer reads and does not change; an employee does neither.
    let (migrator, app) = (w.db.migrator(), w.db.app_user());
    let officer = member_with_role(migrator, app, w.tenant, DefaultRole::HrOfficer).await;
    let employee = member_with_role(migrator, app, w.tenant, DefaultRole::Employee).await;
    assert!(!get(&w, &officer).await.unwrap().may_change);
    for refused in [
        set(&w, &officer, None, 2).await,
        set(&w, &employee, None, 2).await,
        get(&w, &employee).await,
    ] {
        assert_eq!(refused.unwrap_err().code, ErrorCode::Forbidden);
    }

    // Another company sees nothing of it.
    let other = tenant_with_roles(migrator, app, &REGISTRY).await;
    let stranger = member_with_role(migrator, app, other, DefaultRole::HrAdmin).await;
    let theirs = get(&w, &stranger).await.unwrap();
    assert_eq!((theirs.version, theirs.groups.len()), (0, 0));
    w.db.drop_database().await;
}

#[tokio::test]
async fn leave_pay_is_of_the_full_wage_until_a_group_says_otherwise() {
    let w = world().await;
    let before = get(&w, &w.hr).await.unwrap();
    assert_eq!(before.groups.len(), 1);
    let group = &before.groups[0];
    assert_eq!((group.basis, group.version), (LeavePayBasis::Full, 0));
    assert!(!group.below_full_wage && group.left_out.is_empty());
    let id = group.pay_group_id;

    let plus = LeavePayBasis::BasicPlus;
    for (basis, chosen, field, code) in [
        (plus, &[][..], "allowance_codes", "REQUIRED"),
        (
            LeavePayBasis::Full,
            &["HOUSING"][..],
            "allowance_codes",
            "NOT_ALLOWED",
        ),
        // The basic salary always counts; it is no allowance to choose.
        (plus, &["BASIC"][..], "allowance_codes[0]", "NOT_FOUND"),
        (plus, &["OLD_X"][..], "allowance_codes[0]", "STOPPED"),
    ] {
        let refused = choose(&w, id, basis, chosen, 0).await.unwrap_err();
        assert_eq!(told(&refused), [(field, code)]);
    }
    let unknown = choose(&w, Uuid::now_v7(), plus, &["HOUSING"], 0)
        .await
        .unwrap_err();
    assert_eq!(unknown.code, ErrorCode::NotFound);

    // What leaves something out is saved and marked.
    let saved = choose(&w, id, plus, &["HOUSING"], 0).await.unwrap();
    let group = &saved.groups[0];
    let (chosen, left_out) = codes(group);
    assert_eq!((group.basis, group.version), (plus, 1));
    assert_eq!(chosen, ["HOUSING"]);
    assert!(group.below_full_wage);
    assert!(left_out.contains(&"OTHER") && left_out.contains(&"PHONE_X"));
    assert!(!left_out.contains(&"OLD_X") && !left_out.contains(&"BASIC"));

    // What nobody has is named too, and lowers nobody's pay: no mark. It comes with the first person who has it.
    let held = |settings: &SettlementSettings, code: &str| {
        let group = &settings.groups[0];
        let found = group.left_out.iter().find(|one| one.code == code);
        (group.below_full_wage, found.unwrap().held)
    };
    assert!(held(&saved, "OTHER").1);
    let unused = choose(&w, id, plus, &["HOUSING", "OTHER"], 1)
        .await
        .unwrap();
    assert_eq!(held(&unused, "PHONE_X"), (false, false));
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO payroll_pay_components (tenant_id, employee_id, code, name_ar, name_en, amount, effective_from) \
         VALUES ($1, $2, 'PHONE_X', 'بدل هاتف خاص', 'Own phone', 10000, DATE '2026-12-01')",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.employee)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let used = get(&w, &w.hr).await.unwrap();
    assert_eq!(held(&used, "PHONE_X"), (true, true));

    // With everything that is left out it is the full wage again, and the mark goes.
    let all: Vec<&str> = chosen.into_iter().chain(left_out).collect();
    let whole = choose(&w, id, plus, &all, 2).await.unwrap();
    assert!(!whole.groups[0].below_full_wage && whole.groups[0].left_out.is_empty());
    let stale = choose(&w, id, LeavePayBasis::Full, &[], 2)
        .await
        .unwrap_err();
    assert_eq!(told(&stale), [("expected_version", "STALE_VERSION")]);
    let back = choose(&w, id, LeavePayBasis::Full, &[], 3).await.unwrap();
    assert_eq!(
        (back.groups[0].basis, back.groups[0].version),
        (LeavePayBasis::Full, 4)
    );
    assert_eq!(audited(&w, "eos.group_leave_pay.update").await, 4);

    // The database itself refuses the basic salary alone.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let error =
        sqlx::query("UPDATE eos_group_leave_pay SET basis = 'BASIC_PLUS' WHERE pay_group_id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await
            .unwrap_err();
    assert_eq!(
        error.as_database_error().unwrap().constraint(),
        Some("eos_group_leave_pay_codes")
    );
    tx.rollback().await.unwrap();
    w.db.drop_database().await;
}

/// Unused leave is owed whatever its length (Art. 111): a few days are paid in full at the end of service, with the largest minimum
/// and the smallest basis the company can state.
#[tokio::test]
async fn no_setting_touches_the_leave_paid_at_the_end_of_service() {
    let w = world().await;
    let settle = || async {
        let made = settlements::create(
            &w.eos,
            &caller(&w.hr),
            &RequestMeta::default(),
            &SettlementInput {
                employee_id: w.employee,
                termination_type: TerminationType::EmployerTermination,
                last_working_day: CivilDate::from_naive(
                    chrono::NaiveDate::from_ymd_opt(2026, 12, 10).unwrap(),
                ),
                note: None,
            },
        )
        .await
        .unwrap();
        settlements::cancel(&w.eos, &caller(&w.hr), &RequestMeta::default(), made.id)
            .await
            .unwrap();
        (
            made.leave_encashment.halalas(),
            made.award_amount.halalas(),
            made.net_amount.halalas(),
        )
    };
    let before = settle().await;
    assert!(before.0 > 0);
    let now = set(&w, &w.hr, Some(31), 0).await.unwrap();
    choose(
        &w,
        now.groups[0].pay_group_id,
        LeavePayBasis::BasicPlus,
        &["OTHER"],
        0,
    )
    .await
    .unwrap();
    assert_eq!(settle().await, before);
    w.db.drop_database().await;
}
