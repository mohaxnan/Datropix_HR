//! T-0149 part 2b: the monthly sheet with the parts the server connects to it: the real pay run port
//! (`payroll::time_locks::LockedMonths`) while a payroll transaction holds its run, and the PDF and
//! Excel files of `reports`. The world is the one of the `attendance` tests. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "../../../crates/attendance/tests/sheet_world/mod.rs"]
mod sheet_world;

use std::sync::Arc;

use access::testing::{member, member_with_role, tenant_with_roles};
use access::{DataScope, DefaultRole, Principal};
use attendance::Attendance;
use attendance::sheet::{PeopleFilter, SheetPayRunState};
use audit::RequestMeta;
use kernel::{AppError, ErrorCode};
use payroll::time_locks::LockedMonths;
use reports::{ReportFile, month_sheet};
use uuid::Uuid;

use sheet_world::*;

/// The world with the payroll module's own answer about the pay run.
async fn real_runs() -> World {
    let mut w = world().await;
    w.module = Attendance::new(w.db.app_user().clone(), w.clock.clone(), w.calendar.clone())
        .with_payroll_locks(Arc::new(LockedMonths));
    w
}

#[tokio::test]
async fn a_sheet_and_its_pay_run_never_pass_each_other() {
    let w = real_runs().await;
    settle(&w).await;
    confirm(&w, &w.hr).await.unwrap();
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
    tx.commit().await.unwrap();
    assert_eq!(
        header(&w, &w.hr).await.pay_run_state,
        SheetPayRunState::Draft
    );

    // The run is being sent right now: the sheet is not opened under it.
    let mut sending = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE payroll_runs SET status = 'REVIEWED', reviewed_at = now() WHERE id = $1")
        .bind(run)
        .execute(&mut *sending)
        .await
        .unwrap();
    let error = reopen(&w, &w.hr).await.unwrap_err();
    refused(&error, ErrorCode::Conflict, "PAYROLL_BUSY");
    sending.commit().await.unwrap();
    let error = reopen(&w, &w.hr).await.unwrap_err();
    refused(&error, ErrorCode::Conflict, "PAYROLL_SENT");

    // Sent back: the numbers may change again.
    let mut back = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE payroll_runs SET status = 'CALCULATED' WHERE id = $1")
        .bind(run)
        .execute(&mut *back)
        .await
        .unwrap();
    back.commit().await.unwrap();
    reopen(&w, &w.hr).await.unwrap();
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

#[tokio::test]
async fn the_files_show_the_people_in_reach_and_are_audited() {
    let w = real_runs().await;
    let all = PeopleFilter::default();
    let draft = pdf(&w, &w.hr, &all).await.unwrap();
    assert_eq!(draft.file_name, "attendance-sheet-2026-11-draft.pdf");
    assert_eq!(draft.row_count, 5);
    assert!(draft.bytes.starts_with(b"%PDF-"));
    settle(&w).await;
    confirm(&w, &w.owner).await.unwrap();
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
    let exported =
        "SELECT count(*) FROM audit_events WHERE tenant_id = $1 AND action = 'time.sheet.export'";
    assert_eq!(count(&w, exported).await, 4);

    // Refused: no file and no audit event.
    for who in [&w.manager, &w.staff] {
        for error in [
            pdf(&w, who, &all).await.unwrap_err(),
            xlsx(&w, who, &all).await.unwrap_err(),
        ] {
            assert_eq!(error.code, ErrorCode::Forbidden);
        }
    }
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger =
        member_with_role(w.db.migrator(), w.db.app_user(), other, DefaultRole::Owner).await;
    let error = pdf(&w, &stranger, &all).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    assert_eq!(count(&w, exported).await, 4);
    w.db.drop_database().await;
}
