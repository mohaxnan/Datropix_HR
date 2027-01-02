//! T-0149 part 2b: the monthly sheet with the parts the server connects to it: the real pay run port
//! (`payroll::time_locks::LockedMonths`) while a payroll transaction holds its run, the real leave
//! calendar, and the PDF and Excel files. Two people, no punch in November 2026. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use access::testing::{member, member_with_role, tenant_with_roles};
use access::{Caller, DataScope, DefaultRole, Principal, Registry, RoleAccess};
use attendance::Attendance;
use attendance::sheet::{
    self, PeopleFilter, SheetChange, SheetConfirmInput, SheetPayRunState, SheetReopenInput,
    SheetStatus, TimeSheet,
};
use audit::RequestMeta;
use chrono::{TimeZone, Utc};
use db::testing::TestDb;
use kernel::{AppError, ErrorCode, FakeClock, TenantContext};
use payroll::time_locks::LockedMonths;
use reports::{ReportFile, month_sheet};
use uuid::Uuid;

static ACCESS: RoleAccess = RoleAccess;
const REGISTRY: Registry = Registry::new(&[
    access::PERMISSIONS,
    tenancy::PERMISSIONS,
    approvals::PERMISSIONS,
    people::PERMISSIONS,
    attendance::PERMISSIONS,
]);
const MONTH: &str = "2026-11";
const REASON: &str = "Synthetic reason text";

struct World {
    db: TestDb,
    tenant: TenantContext,
    module: Attendance,
    hr: Principal,
    entity: Uuid,
    unit: Uuid,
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
    let t = *tenant.tenant_id.as_uuid();
    let hr = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'Synthetic one') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let unit: Uuid = sqlx::query_scalar(
        "INSERT INTO org_units (tenant_id, name_ar, name_en) VALUES ($1, 'المستودع', 'Warehouse') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    for (code, unit) in [("ONE", None), ("TWO", Some(unit))] {
        sqlx::query(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
             family_name_en, nationality, gender, hire_date, legal_entity_id, org_unit_id) \
             VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', 'MALE', DATE '2020-01-01', $3, $4)",
        )
        .bind(t)
        .bind(code)
        .bind(entity)
        .bind(unit)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
    let clock = FakeClock::new(Utc.with_ymd_and_hms(2026, 12, 11, 9, 0, 0).unwrap());
    let module = Attendance::new(
        db.app_user().clone(),
        Arc::new(clock),
        Arc::new(leave::calendar::LeaveCalendar),
    )
    .with_payroll_locks(Arc::new(LockedMonths));
    World {
        db,
        tenant,
        module,
        hr,
        entity,
        unit,
    }
}

async fn header(w: &World) -> TimeSheet {
    sheet::sheet(&w.module, &caller(&w.hr), w.entity, MONTH)
        .await
        .unwrap()
}

/// Nobody recorded anything: the month is confirmed with no effect on pay.
async fn confirm(w: &World) {
    let input = SheetConfirmInput {
        facts_key: header(w).await.facts_key.unwrap(),
        without_effect: true,
        left_out: false,
        reason: Some(REASON.into()),
    };
    let meta = RequestMeta::default();
    sheet::confirm(&w.module, &caller(&w.hr), &meta, w.entity, MONTH, &input)
        .await
        .unwrap();
}

async fn reopen(w: &World) -> Result<SheetChange, AppError> {
    let input = SheetReopenInput {
        reason: REASON.into(),
    };
    let meta = RequestMeta::default();
    sheet::reopen(&w.module, &caller(&w.hr), &meta, w.entity, MONTH, &input).await
}

fn refused(error: &AppError, code: ErrorCode, detail: &str) {
    assert_eq!(error.code, code);
    assert_eq!(error.details[0].code, detail);
}

#[tokio::test]
async fn a_sheet_and_its_pay_run_never_pass_each_other() {
    let w = world().await;
    confirm(&w).await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let run: Uuid = sqlx::query_scalar(
        "INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end) \
         VALUES ($1, $2, DATE '2026-11-01', DATE '2026-11-30') RETURNING id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(w.entity)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query("UPDATE payroll_runs SET status = 'CALCULATED' WHERE id = $1")
        .bind(run)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(header(&w).await.pay_run_state, SheetPayRunState::Calculated);

    // The run is being sent right now: the sheet is not opened under it.
    let mut sending = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE payroll_runs SET status = 'REVIEWED', reviewed_at = now() WHERE id = $1")
        .bind(run)
        .execute(&mut *sending)
        .await
        .unwrap();
    let error = reopen(&w).await.unwrap_err();
    refused(&error, ErrorCode::Conflict, "PAYROLL_BUSY");
    sending.commit().await.unwrap();
    let error = reopen(&w).await.unwrap_err();
    refused(&error, ErrorCode::Conflict, "PAYROLL_SENT");

    // Sent back: the numbers may change again.
    let mut back = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE payroll_runs SET status = 'CALCULATED' WHERE id = $1")
        .bind(run)
        .execute(&mut *back)
        .await
        .unwrap();
    back.commit().await.unwrap();
    let change = reopen(&w).await.unwrap();
    assert_eq!(change.status, SheetStatus::Open);
    w.db.drop_database().await;
}

async fn pdf(w: &World, who: &Principal, filter: &PeopleFilter) -> Result<ReportFile, AppError> {
    let meta = RequestMeta::default();
    month_sheet::pdf(&w.module, &caller(who), &meta, w.entity, MONTH, filter).await
}

async fn xlsx(w: &World, who: &Principal, filter: &PeopleFilter) -> Result<ReportFile, AppError> {
    let meta = RequestMeta::default();
    month_sheet::xlsx(&w.module, &caller(who), &meta, w.entity, MONTH, filter).await
}

async fn exported(w: &World) -> i64 {
    let tenant = w.tenant.tenant_id.as_uuid();
    let mut tx = w.db.migrator().begin().await.unwrap();
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(tenant.to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE tenant_id = $1 AND action = 'time.sheet.export'",
    )
    .bind(tenant)
    .fetch_one(&mut *tx)
    .await
    .unwrap()
}

#[tokio::test]
async fn the_files_show_the_people_in_reach_and_are_audited() {
    let w = world().await;
    let all = PeopleFilter::default();
    let draft = pdf(&w, &w.hr, &all).await.unwrap();
    assert_eq!(draft.file_name, "attendance-sheet-2026-11-draft.pdf");
    assert_eq!(draft.row_count, 2);
    assert!(draft.bytes.starts_with(b"%PDF-"));
    confirm(&w).await;
    let book = xlsx(&w, &w.hr, &all).await.unwrap();
    assert_eq!(book.file_name, "attendance-sheet-2026-11-v1.xlsx");
    assert!(book.bytes.starts_with(b"PK"));

    // Only the people in reach, and only what was asked for.
    let officer = member(
        w.db.migrator(),
        w.db.app_user(),
        w.tenant,
        &[("hr_officer", DataScope::OrgUnit(w.unit))],
    )
    .await;
    assert_eq!(pdf(&w, &officer, &all).await.unwrap().row_count, 1);
    let of_unit = PeopleFilter {
        org_unit_id: Some(w.unit),
        ..PeopleFilter::default()
    };
    assert_eq!(xlsx(&w, &w.hr, &of_unit).await.unwrap().row_count, 1);
    let nowhere = PeopleFilter {
        org_unit_id: Some(Uuid::now_v7()),
        ..PeopleFilter::default()
    };
    let error = xlsx(&w, &w.hr, &nowhere).await.unwrap_err();
    refused(&error, ErrorCode::ValidationFailed, "INVALID_VALUE");
    assert_eq!(exported(&w).await, 4);

    // Refused: no file and no audit event.
    for role in [DefaultRole::Manager, DefaultRole::Employee] {
        let who = member_with_role(w.db.migrator(), w.db.app_user(), w.tenant, role).await;
        for error in [
            pdf(&w, &who, &all).await.unwrap_err(),
            xlsx(&w, &who, &all).await.unwrap_err(),
        ] {
            assert_eq!(error.code, ErrorCode::Forbidden);
        }
    }
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger =
        member_with_role(w.db.migrator(), w.db.app_user(), other, DefaultRole::Owner).await;
    let error = pdf(&w, &stranger, &all).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    assert_eq!(exported(&w).await, 4);
    w.db.drop_database().await;
}
