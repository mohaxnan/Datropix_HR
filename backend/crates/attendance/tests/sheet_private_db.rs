//! T-0247 on the monthly sheet against a real PostgreSQL (TestDb): a leave of a private type reads as `private` in the
//! rows (B3), in what the files are made from (B4) and in the differences (B6) for a reader outside its circle, and
//! with its type for one inside; the confirmed days keep the real type (D1). The circle itself is the leave module's
//! rule, tested there (`leave/tests/private_mask_db.rs`); here the test calendar draws it: the account owner is
//! inside, the manager and HR are outside. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod sheet_world;

use attendance::LeaveSpan;
use attendance::sheet::{
    self, FactDays, PeopleFilter, SheetDifferenceAction, SheetDifferenceCause,
    SheetDifferenceStatus, SheetItemType,
};
use sheet_world::*;

/// The private codes of this file, as the leave module names them (none may reach a reader outside the circle).
const REAL: [&str; 2] = ["iddah", "dialysis"];

fn private_for_all_but_the_owner(w: &World) {
    *w.calendar.private.lock().unwrap() = REAL.iter().map(|code| (*code).to_owned()).collect();
    *w.calendar.circle.lock().unwrap() = vec![w.owner.membership_id];
}

fn leaks(text: &str) -> bool {
    REAL.iter().any(|code| text.contains(code))
}

#[tokio::test]
async fn a_leave_that_waits_shows_as_leave_outside_the_circle() {
    let w = world().await;
    private_for_all_but_the_owner(&w);
    *w.calendar.pending_code.lock().unwrap() = "iddah".into();
    for (who, expected) in [
        (&w.manager, "private"),
        (&w.hr, "private"),
        (&w.owner, "iddah"),
    ] {
        let waiting = row(&w, who, w.staff_employee, 5, SheetItemType::LeavePending)
            .await
            .unwrap();
        let leave = waiting.leave.unwrap();
        assert_eq!(
            (leave.leave_request_id, leave.leave_type_code.as_str()),
            (w.request, expected),
            "{who:?}"
        );
    }
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_late_private_leave_on_a_confirmed_day_shows_as_leave_and_is_paid_as_itself() {
    let w = world().await;
    settle(&w).await;
    confirm(&w, &w.hr).await.unwrap();
    private_for_all_but_the_owner(&w);
    // Dialysis approved for a day STAFF was present, after the sheet was confirmed.
    w.calendar.approved.lock().unwrap().push(LeaveSpan {
        employee_id: w.staff_employee,
        start: nov(10),
        end: nov(10),
        leave_type_code: "dialysis".into(),
        half: None,
    });
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sheet::fact_changed(
        w.calendar.as_ref(),
        &mut tx,
        &[FactDays {
            employee_id: w.staff_employee,
            from: nov(10),
            to: nov(10),
        }],
        SheetDifferenceCause::Leave,
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();

    // B6: the list and the one difference.
    let pending = SheetDifferenceStatus::Pending;
    for (who, expected) in [
        (&w.manager, "private"),
        (&w.hr, "private"),
        (&w.owner, "dialysis"),
    ] {
        let found = differences(&w, who, pending).await;
        assert_eq!(found.len(), 1, "{who:?}");
        assert_eq!(found[0].after.leave_type_code.as_deref(), Some(expected));
        assert_eq!(leaks(&found[0].facts_key), expected != "private");
        let one = sheet::difference(&w.module, &caller(who), found[0].id)
            .await
            .unwrap();
        assert_eq!(one.after.leave_type_code.as_deref(), Some(expected));
    }
    // B4: everything the PDF and the workbook are made from, for HR outside the circle.
    let export = sheet::export_data(
        &w.module,
        &caller(&w.hr),
        w.entity,
        MONTH,
        &PeopleFilter::default(),
        500,
    )
    .await
    .unwrap();
    assert!(!export.differences.is_empty());
    assert!(
        !leaks(&format!("{export:?}")),
        "the file data names the type"
    );
    let inside = sheet::export_data(
        &w.module,
        &caller(&w.owner),
        w.entity,
        MONTH,
        &PeopleFilter::default(),
        500,
    )
    .await
    .unwrap();
    assert!(leaks(&format!("{inside:?}")));

    // HR outside the circle decides it with the key it was given; the answer is masked too.
    let seen = differences(&w, &w.hr, pending).await.remove(0);
    let added = settle_difference(
        &w,
        &w.hr,
        seen.id,
        &action(&seen, SheetDifferenceAction::Add),
    )
    .await
    .unwrap();
    assert_eq!(added.status, SheetDifferenceStatus::Added);
    assert_eq!(added.after.leave_type_code.as_deref(), Some("private"));
    // D1: what is stored and paid keeps the type.
    let stored: String = {
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        let stored = sqlx::query_scalar(
            "SELECT day_after ->> 'leave_type_code' FROM time_sheet_differences WHERE tenant_id = $1 AND id = $2",
        )
        .bind(w.tenant.tenant_id.as_uuid())
        .bind(seen.id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
        stored
    };
    assert_eq!(stored, "dialysis");
    w.db.drop_database().await;
}
