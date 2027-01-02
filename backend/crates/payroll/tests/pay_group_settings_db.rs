//! T-0280 S1 against a real PostgreSQL: what a pay group chooses for itself. Untouched it behaves as before; its employees
//! see and hear of their payslips when it says so; a run keeps the attendance source it was opened with; the pay day is
//! shown and changes no amount. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod group_world;

use std::sync::Arc;

use access::testing::{member_with_role, tenant_with_roles};
use access::{DefaultRole, Principal};
use chrono::{DateTime, NaiveDate, TimeZone, Utc};
use group_world::{
    REGISTRY, World, caller, forbidden, group, locked, member, meta, refused, world,
};
use kernel::{AppError, CivilDate, ErrorCode, FakeClock, PageRequest};
use payroll::Payroll;
use payroll::group_rights::GroupRole;
use payroll::pay_group_people::{PayGroupManagerInput, PayGroupManagersInput, set_managers};
use payroll::pay_group_settings::{
    PayGroupSettings, PayGroupSettingsInput, PayslipSharing, SHARE_JOB, ShareHandler, get, set,
};
use payroll::pay_groups::{PayGroupMemberInput, place};
use payroll::reopen::{PayrollRunReopenInput, reopen};
use serde_json::json;
use tenancy::settings::SheetAttendanceSource;
use uuid::Uuid;

/// What a group nobody touched has.
fn untouched() -> PayGroupSettingsInput {
    PayGroupSettingsInput {
        pay_day: None,
        cutoff_day: None,
        attendance_source: None,
        payslip_sharing: PayslipSharing {
            enabled: true,
            share_after_days: None,
            email: true,
        },
        expected_version: 1,
    }
}

fn sharing(enabled: bool, share_after_days: Option<i32>, email: bool) -> PayslipSharing {
    PayslipSharing {
        enabled,
        share_after_days,
        email,
    }
}

async fn save(
    w: &World,
    who: &Principal,
    group: Uuid,
    input: PayGroupSettingsInput,
) -> Result<PayGroupSettings, AppError> {
    set(&w.module, &caller(who), &meta(), group, &input).await
}

/// The same company, seen at 09:00 in Saudi Arabia on another day.
fn module_on(w: &World, y: i32, m: u32, d: u32) -> Payroll {
    let at = Utc.with_ymd_and_hms(y, m, d, 6, 0, 0).unwrap();
    Payroll::new(
        w.db.app_user().clone(),
        Arc::new(FakeClock::new(at)),
        Arc::new(leave::calendar::LeaveCalendar),
        None,
    )
}

/// The runs `who` sees as his payslips; the one door for a single payslip answers the same.
async fn own(module: &Payroll, who: &Principal, run: Uuid) -> usize {
    let page = PageRequest::new(None, None).unwrap();
    let seen = payroll::payslips::list_own(module, &caller(who), &page)
        .await
        .unwrap()
        .items
        .len();
    let one = payroll::payslips::get_own(module, &caller(who), run).await;
    match one {
        Ok(_) => assert_eq!(seen, 1),
        Err(error) => assert_eq!((error.code, seen), (ErrorCode::NotFound, 0)),
    }
    seen
}

/// (all, in the app only) notices "payslip ready" of `who`.
async fn told(w: &World, who: &Principal) -> (i64, i64) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let count = sqlx::query_as(
        "SELECT count(*), count(*) FILTER (WHERE in_app_only) FROM notifications \
         WHERE tenant_id = $1 AND recipient_membership_id = $2 AND kind = 'PAYSLIP_AVAILABLE'",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(who.membership_id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    count
}

/// When the notices are planned for.
async fn planned(w: &World) -> Vec<DateTime<Utc>> {
    let mut tx = w.db.app_worker().begin_tenant(&w.tenant).await.unwrap();
    let at = sqlx::query_scalar(
        "SELECT run_at FROM jobs WHERE tenant_id = $1 AND kind = $2 ORDER BY run_at",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(SHARE_JOB.as_str())
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    at
}

/// Lets the planned day come and runs the notices.
async fn the_day_comes(w: &World) {
    let admin = w.db.admin_pool().await;
    sqlx::query("UPDATE job_claims SET run_at = now() - interval '1 second' WHERE kind = $1 AND status = 'queued'")
        .bind(SHARE_JOB.as_str())
        .execute(&admin)
        .await
        .unwrap();
    admin.close().await;
    let mut registry = jobs::Registry::new();
    registry
        .register_job(SHARE_JOB, ShareHandler, jobs::JobOptions::default())
        .unwrap();
    let config = jobs::WorkerConfig::new("share-test");
    let worker = jobs::Worker::new(w.db.app_worker().clone(), registry, config).unwrap();
    while worker.run_once().await.unwrap() > 0 {}
}

fn day(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}

async fn employee(w: &World) -> Principal {
    let who = member(w, DefaultRole::Employee).await;
    w.link(w.people[0], &who).await;
    who
}

#[tokio::test]
async fn untouched_a_group_behaves_as_before() {
    let w = world().await;
    let who = employee(&w).await;
    let main = w.default_group().await;
    let settings = get(&w.module, &caller(&w.hr), main).await.unwrap();
    assert_eq!(
        settings,
        PayGroupSettings {
            pay_group_id: main,
            version: 1,
            pay_day: None,
            cutoff_day: None,
            next_window: settings.next_window.clone(),
            attendance_source: None,
            company_attendance_source: SheetAttendanceSource::Live,
            payslip_sharing: untouched().payslip_sharing,
            email_ready: false,
            may_change: settings.may_change,
        }
    );
    // The same again is no change and no audit row.
    let same = save(&w, &w.owner, main, untouched()).await.unwrap();
    assert_eq!((same.version, same.may_change), (1, true));

    let run = w.open(main, "2027-03").await;
    assert_eq!(w.run(run).await.pay_date, None);
    let run = locked(&w, run).await;
    assert_eq!((run.pay_date, run.payslips_shared_from), (None, None));
    assert_eq!(own(&w.module, &who, run.id).await, 1);
    assert_eq!(told(&w, &who).await, (1, 0));
    assert!(planned(&w).await.is_empty());
    w.db.drop_database().await;
}

#[tokio::test]
async fn payslips_are_shown_and_told_days_after_the_pay_day() {
    let w = world().await;
    let who = employee(&w).await;
    let main = w.default_group().await;
    let mut input = untouched();
    input.pay_day = Some(31);
    input.payslip_sharing = sharing(true, Some(20), false);
    save(&w, &w.owner, main, input).await.unwrap();

    // 31 March + 20 days; the lock is on 11 April.
    let run = locked(&w, w.open(main, "2027-03").await).await;
    assert_eq!(run.pay_date, CivilDate::from_ymd(2027, 3, 31));
    assert_eq!(run.payslips_shared_from, Some(day(2027, 4, 20)));
    assert_eq!(own(&w.module, &who, run.id).await, 0);
    assert_eq!(told(&w, &who).await, (0, 0));
    let nine = Utc.with_ymd_and_hms(2027, 4, 20, 6, 0, 0).unwrap();
    assert_eq!(planned(&w).await, [nine]);
    assert_eq!(own(&module_on(&w, 2027, 4, 19), &who, run.id).await, 0);
    assert_eq!(own(&module_on(&w, 2027, 4, 20), &who, run.id).await, 1);

    // A later choice does not move the day of a locked run.
    input.payslip_sharing = sharing(true, Some(31), false);
    input.expected_version = 2;
    save(&w, &w.owner, main, input).await.unwrap();
    assert_eq!(
        w.run(run.id).await.payslips_shared_from,
        Some(day(2027, 4, 20))
    );

    // The notice comes that day, in the app only, and once.
    the_day_comes(&w).await;
    assert_eq!(told(&w, &who).await, (1, 1));
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_planned_notice_is_not_sent_for_a_run_that_was_reopened_or_no_longer_shared() {
    let w = world().await;
    let who = employee(&w).await;
    let main = w.default_group().await;
    let mut input = untouched();
    // Without a pay day the days count from the lock.
    input.payslip_sharing = sharing(true, Some(5), true);
    save(&w, &w.owner, main, input).await.unwrap();
    let run = locked(&w, w.open(main, "2027-03").await).await;
    assert_eq!(run.payslips_shared_from, Some(day(2027, 4, 16)));

    let again: PayrollRunReopenInput = serde_json::from_value(json!({
        "reason": "a synthetic correction of the month",
        "expected_reopen_count": 0,
    }))
    .unwrap();
    let open = reopen(&w.module, &caller(&w.owner), &meta(), run.id, &again)
        .await
        .unwrap();
    assert_eq!(open.payslips_shared_from, None);
    the_day_comes(&w).await;
    assert_eq!(told(&w, &who).await, (0, 0));

    // Locked again with sharing at once: shown and told now, the old day is gone.
    input.payslip_sharing = sharing(true, None, true);
    input.expected_version = 2;
    save(&w, &w.owner, main, input).await.unwrap();
    let run = locked(&w, run.id).await;
    assert_eq!(run.payslips_shared_from, None);
    assert_eq!(own(&w.module, &who, run.id).await, 1);
    assert_eq!(told(&w, &who).await, (1, 0));

    // Off hides what was shown, also from himself only: HR still reads it. On again shows it.
    input.payslip_sharing = sharing(false, None, true);
    input.expected_version = 3;
    save(&w, &w.owner, main, input).await.unwrap();
    assert_eq!(own(&w.module, &who, run.id).await, 0);
    payroll::payslips::get(&w.module, &caller(&w.hr), run.id, w.people[0])
        .await
        .unwrap();
    input.payslip_sharing = sharing(true, None, true);
    input.expected_version = 4;
    save(&w, &w.owner, main, input).await.unwrap();
    assert_eq!(own(&w.module, &who, run.id).await, 1);
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_group_that_does_not_share_tells_and_shows_nothing_and_no_other_group_changes() {
    let w = world().await;
    let who = employee(&w).await;
    let (main, a) = (w.default_group().await, group(&w, "أ").await);
    let input = PayGroupMemberInput {
        employee_id: w.people[1],
        from_month: "2027-03".into(),
        expected_pay_group_id: None,
    };
    place(&w.module, &caller(&w.hr), &meta(), a, &input)
        .await
        .unwrap();
    let colleague = member(&w, DefaultRole::Employee).await;
    w.link(w.people[1], &colleague).await;
    let mut input = untouched();
    input.payslip_sharing = sharing(false, Some(3), true);
    save(&w, &w.owner, main, input).await.unwrap();

    let run = locked(&w, w.open(main, "2027-03").await).await;
    let other = locked(&w, w.open(a, "2027-03").await).await;
    let late = module_on(&w, 2027, 12, 1);
    assert_eq!(own(&late, &who, run.id).await, 0);
    assert!(planned(&w).await.is_empty());
    assert_eq!(told(&w, &who).await, (0, 0));
    assert_eq!(own(&w.module, &colleague, other.id).await, 1);
    assert_eq!(told(&w, &colleague).await, (1, 0));
    w.db.drop_database().await;
}

/// Records the salary of E1 as paid; returns the notices that ask him whether it arrived, and those who wait for the
/// reminder.
async fn pay_and_ask(w: &World, who: &Principal, run: Uuid) -> (i64, usize) {
    use payroll::payments::{SalaryPaymentInput, list, record};
    let hr = caller(&w.hr);
    let rows = list(&w.module, &hr, run).await.unwrap().items;
    let row = rows
        .iter()
        .find(|row| row.employee.employee_id == w.people[0])
        .unwrap();
    let input: SalaryPaymentInput = serde_json::from_value(json!({
        "payslips": [{"payslip_id": row.payslip_id, "expected_version": row.version}],
        "paid_on": "2027-04-01",
        "method": "BANK_TRANSFER",
        "reference": "SYNTHETIC-1",
        "idempotency_key": Uuid::now_v7(),
    }))
    .unwrap();
    record(&w.module, &hr, &meta(), run, &input).await.unwrap();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let asked = sqlx::query_scalar(
        "SELECT count(*) FROM notifications \
         WHERE tenant_id = $1 AND recipient_membership_id = $2 AND kind = 'SALARY_PAID'",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(who.membership_id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let (from, to) = (day(2020, 1, 1), day(2099, 1, 1));
    let reminded = payroll::receipts::unanswered(&mut tx, from, to)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    (asked, reminded.len())
}

/// He answers on his payslip: nobody is asked about one he cannot open.
#[tokio::test]
async fn an_employee_is_asked_about_his_salary_only_when_he_sees_the_payslip() {
    for (choice, expected) in [
        (sharing(true, None, true), (1, 1)),
        (sharing(false, None, true), (0, 0)),
        (sharing(true, Some(31), true), (0, 0)),
    ] {
        let w = world().await;
        let who = employee(&w).await;
        let main = w.default_group().await;
        let mut input = untouched();
        input.payslip_sharing = choice;
        save(&w, &w.owner, main, input).await.unwrap();
        let run = locked(&w, w.open(main, "2027-03").await).await;
        assert_eq!(pay_and_ask(&w, &who, run.id).await, expected, "{choice:?}");
        w.db.drop_database().await;
    }
}

/// Every notice of `kind` for `who`, by its `state`.
async fn states(w: &World, who: &Principal, kind: &str) -> Vec<Option<String>> {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let found = sqlx::query_scalar(
        "SELECT params->>'state' FROM notifications \
         WHERE tenant_id = $1 AND recipient_membership_id = $2 AND kind = $3 ORDER BY created_at",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(who.membership_id)
    .bind(kind)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    found
}

/// HR records that E1 signed for his salary; twice, so the second notice shows what is true then.
async fn sign(w: &World, run: Uuid) {
    use payroll::payments::{SalaryPaymentUndoInput, list};
    use payroll::receipts::{SalaryReceiptInput, record_sheet, undo_sheet};
    let hr = caller(&w.hr);
    for undo in [true, false] {
        let rows = list(&w.module, &hr, run).await.unwrap().items;
        let row = rows
            .iter()
            .find(|row| row.employee.employee_id == w.people[0])
            .unwrap();
        let payslips = json!([{"payslip_id": row.payslip_id, "expected_version": row.version}]);
        let received = row.status == payroll::payments::SalaryPaymentStatus::Received;
        if undo && received {
            let input: SalaryPaymentUndoInput = serde_json::from_value(json!({
                "payslips": payslips,
                "reason": "a synthetic mistake",
                "idempotency_key": Uuid::now_v7(),
            }))
            .unwrap();
            undo_sheet(&w.module, &hr, &meta(), run, &input)
                .await
                .unwrap();
        } else if !undo {
            let input: SalaryReceiptInput = serde_json::from_value(json!({
                "payslips": payslips,
                "received_on": "2027-04-11",
                "idempotency_key": Uuid::now_v7(),
            }))
            .unwrap();
            record_sheet(&w.module, &hr, &meta(), run, &input)
                .await
                .unwrap();
        }
    }
}

/// B1 of the review: he is always told of a recorded sheet. While he cannot open the payslip the notice sends him to HR; once
/// he can, a new one points to the payslip again and he can say there that nothing arrived.
#[tokio::test]
async fn a_recorded_sheet_is_told_also_while_the_payslip_is_not_shown() {
    use payroll::receipts::{SalaryAnswer, SalaryAnswerInput, answer_own};
    let ask_hr = Some("ASK_HR".to_owned());
    for choice in [sharing(false, None, true), sharing(true, Some(31), true)] {
        let w = world().await;
        let who = employee(&w).await;
        let main = w.default_group().await;
        let mut input = untouched();
        input.payslip_sharing = choice;
        save(&w, &w.owner, main, input).await.unwrap();
        let run = locked(&w, w.open(main, "2027-03").await).await;
        pay_and_ask(&w, &who, run.id).await;
        sign(&w, run.id).await;
        let kind = "SALARY_SHEET_RECORDED";
        assert_eq!(states(&w, &who, kind).await, std::slice::from_ref(&ask_hr));
        if choice.enabled {
            w.db.drop_database().await;
            continue;
        }
        // Sharing is turned on.
        input.payslip_sharing = sharing(true, None, true);
        input.expected_version = 2;
        save(&w, &w.owner, main, input).await.unwrap();
        // The sheet stands, so he is not asked whether the salary arrived.
        assert!(states(&w, &who, "SALARY_PAID").await.is_empty());
        sign(&w, run.id).await;
        assert_eq!(states(&w, &who, kind).await, [ask_hr.clone(), None]);
        let shown = payroll::payslips::get_own(&w.module, &caller(&who), run.id)
            .await
            .unwrap();
        let answer = SalaryAnswerInput {
            answer: SalaryAnswer::NotReceived,
            note: None,
            expected_version: shown.payment.unwrap().version,
        };
        answer_own(&w.module, &caller(&who), &meta(), run.id, &answer)
            .await
            .unwrap();
        w.db.drop_database().await;
    }
}

/// q987-2: a salary paid before the payslip opens is asked about when it does, once.
#[tokio::test]
async fn a_salary_paid_before_the_payslip_is_shown_is_asked_about_when_it_is() {
    for choice in [sharing(false, None, true), sharing(true, Some(31), true)] {
        let w = world().await;
        let who = employee(&w).await;
        let main = w.default_group().await;
        let mut input = untouched();
        input.payslip_sharing = choice;
        save(&w, &w.owner, main, input).await.unwrap();
        let run = locked(&w, w.open(main, "2027-03").await).await;
        assert_eq!(pay_and_ask(&w, &who, run.id).await.0, 0);
        if choice.enabled {
            the_day_comes(&w).await;
        } else {
            for (version, on) in [(2, true), (3, false), (4, true)] {
                input.payslip_sharing = sharing(on, None, true);
                input.expected_version = version;
                save(&w, &w.owner, main, input).await.unwrap();
            }
        }
        assert_eq!(states(&w, &who, "SALARY_PAID").await, [None], "{choice:?}");
        w.db.drop_database().await;
    }
}

/// What the first payslip of the run says it was calculated from.
async fn used(w: &World, run: Uuid) -> String {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let source = sqlx::query_scalar(
        "SELECT facts->'attendance'->>'source' FROM payroll_payslips WHERE tenant_id = $1 AND run_id = $2 LIMIT 1",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(run)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    source
}

async fn company_source(w: &World, value: &str) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "UPDATE tenant_settings SET value = to_jsonb($2::text) \
         WHERE tenant_id = $1 AND key = 'payroll.attendance_source'",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(value)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn a_run_keeps_the_attendance_source_its_group_had_when_it_was_opened() {
    let w = world().await;
    let (main, a) = (w.default_group().await, group(&w, "أ").await);
    let input = PayGroupMemberInput {
        employee_id: w.people[1],
        from_month: "2027-03".into(),
        expected_pay_group_id: None,
    };
    place(&w.module, &caller(&w.hr), &meta(), a, &input)
        .await
        .unwrap();
    let mut input = untouched();
    input.attendance_source = Some(SheetAttendanceSource::None);
    save(&w, &w.owner, a, input).await.unwrap();

    let (follows, keeps) = (w.open(main, "2027-03").await, w.open(a, "2027-03").await);
    w.calculate(follows).await;
    w.calculate(keeps).await;
    assert_eq!(used(&w, follows).await, "LIVE");
    assert_eq!(used(&w, keeps).await, "NONE");

    // The group chooses another source: its open run keeps the one it has, and is not out of date.
    input.attendance_source = Some(SheetAttendanceSource::ConfirmedSheet);
    input.expected_version = 2;
    save(&w, &w.owner, a, input).await.unwrap();
    assert!(!w.run(keeps).await.needs_recalculation);
    w.calculate(keeps).await;
    assert_eq!(used(&w, keeps).await, "NONE");

    // The company chooses another: the run that follows it is out of date, the other is not.
    company_source(&w, "NONE").await;
    assert!(w.run(follows).await.needs_recalculation);
    company_source(&w, "CONFIRMED_SHEET").await;
    assert!(!w.run(keeps).await.needs_recalculation);
    let overview =
        payroll::month_overview::overview(&w.module, &caller(&w.hr), Some(w.entity), "2027-04")
            .await
            .unwrap();
    assert_eq!(overview.items.len(), 2);

    // Neither the column nor the trigger lets the source of a run change.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let refused = sqlx::query(
        "UPDATE payroll_runs SET attendance_source = 'LIVE' WHERE tenant_id = $1 AND id = $2",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(keeps)
    .execute(&mut *tx)
    .await;
    assert!(refused.is_err());
    drop(tx);
    // It can be sent and locked without a confirmed sheet: that is another group's rule now.
    locked(&w, keeps).await;
    w.db.drop_database().await;
}

#[tokio::test]
async fn a_group_that_pays_from_the_confirmed_sheet_waits_for_it_though_the_company_does_not() {
    let w = world().await;
    let main = w.default_group().await;
    let mut input = untouched();
    input.attendance_source = Some(SheetAttendanceSource::ConfirmedSheet);
    save(&w, &w.owner, main, input).await.unwrap();
    let run = w.open(main, "2027-03").await;
    w.calculate(run).await;
    let answer = payroll::runs::review(&w.module, &caller(&w.hr), &meta(), run).await;
    let conflict = ErrorCode::Conflict;
    refused(answer, conflict, "run", "ATTENDANCE_NOT_CONFIRMED");
    w.db.drop_database().await;
}

#[tokio::test]
async fn the_pay_day_is_shown_on_the_run_and_changes_no_amount() {
    let w = world().await;
    let main = w.default_group().await;
    let run = w.open(main, "2027-02").await;
    let before = w.calculate(run).await;
    assert_eq!(before.pay_date, None);

    let mut input = untouched();
    input.pay_day = Some(31);
    save(&w, &w.owner, main, input).await.unwrap();
    let shown = w.run(run).await;
    assert_eq!(shown.pay_date, CivilDate::from_ymd(2027, 2, 28));
    assert!(!shown.needs_recalculation);
    let after = w.calculate(run).await;
    assert_eq!(
        (after.net_total, after.gross_total),
        (before.net_total, before.gross_total)
    );
    assert_eq!(after.pay_date, CivilDate::from_ymd(2027, 2, 28));

    // The month before its run is opened shows it too; a locked run keeps its date.
    let february = locked(&w, run).await;
    assert_eq!(february.pay_date, CivilDate::from_ymd(2027, 2, 28));
    input.pay_day = Some(25);
    input.expected_version = 2;
    save(&w, &w.owner, main, input).await.unwrap();
    assert_eq!(w.run(run).await.pay_date, february.pay_date);
    let march =
        payroll::month_overview::overview(&w.module, &caller(&w.hr), Some(w.entity), "2027-03")
            .await
            .unwrap();
    assert_eq!(march.items[0].pay_date, CivilDate::from_ymd(2027, 3, 25));
    let groups = payroll::pay_groups::list(&w.module, &caller(&w.hr), None)
        .await
        .unwrap();
    assert_eq!(groups.items[0].pay_day, Some(25));
    w.db.drop_database().await;
}

#[tokio::test]
async fn who_changes_the_settings_and_what_is_refused_and_audited() {
    let w = world().await;
    let (main, a) = (w.default_group().await, group(&w, "أ").await);
    // One person for each role of the group.
    let mut people = Vec::new();
    for role in [
        GroupRole::PayrollAdmin,
        GroupRole::RunExecutor,
        GroupRole::RunViewer,
        GroupRole::PayrollAccountant,
        GroupRole::PaymentOfficer,
    ] {
        people.push((role, member(&w, DefaultRole::Employee).await));
    }
    let input = PayGroupManagersInput {
        managers: people
            .iter()
            .map(|(role, who)| PayGroupManagerInput {
                membership_id: who.membership_id,
                role: *role,
            })
            .collect(),
        expected_version: 1,
    };
    set_managers(&w.module, &caller(&w.owner), &meta(), a, &input)
        .await
        .unwrap();
    let mut version = 1;
    for (role, who) in &people {
        let admin = *role == GroupRole::PayrollAdmin;
        let read = get(&w.module, &caller(who), a).await.unwrap();
        assert_eq!(read.may_change, admin, "{role:?}");
        forbidden(get(&w.module, &caller(who), main).await, "another group");
        let mut input = untouched();
        input.pay_day = Some(27);
        input.expected_version = version;
        let answer = save(&w, who, a, input).await;
        if admin {
            version = answer.unwrap().version;
        } else {
            forbidden(answer, "role without the right");
        }
        forbidden(save(&w, who, main, untouched()).await, "another group");
    }
    assert_eq!(version, 2);
    let nobody = member(&w, DefaultRole::Employee).await;
    forbidden(get(&w.module, &caller(&nobody), a).await, "no role");

    let bad = |change: fn(&mut PayGroupSettingsInput)| {
        let mut input = untouched();
        input.expected_version = 2;
        change(&mut input);
        input
    };
    let limit = ErrorCode::ValidationFailed;
    for pay_day in [
        bad(|input| input.pay_day = Some(0)),
        bad(|input| input.pay_day = Some(32)),
    ] {
        let answer = save(&w, &w.owner, a, pay_day).await;
        refused(answer, limit, "pay_day", "OUT_OF_RANGE");
    }
    for days in [
        bad(|input| input.payslip_sharing.share_after_days = Some(-1)),
        bad(|input| input.payslip_sharing.share_after_days = Some(32)),
    ] {
        let field = "payslip_sharing.share_after_days";
        refused(
            save(&w, &w.owner, a, days).await,
            limit,
            field,
            "OUT_OF_RANGE",
        );
    }
    let stale = save(&w, &w.owner, a, untouched()).await;
    refused(
        stale,
        ErrorCode::Conflict,
        "expected_version",
        "STALE_VERSION",
    );

    // Two people save what they read: one of them is told.
    let (mut one, mut two) = (bad(|_| ()), bad(|_| ()));
    (one.pay_day, two.pay_day) = (Some(1), Some(2));
    let (one, two) = tokio::join!(save(&w, &w.owner, a, one), save(&w, &w.owner, a, two));
    assert_eq!(usize::from(one.is_ok()) + usize::from(two.is_ok()), 1);

    // Another company finds nothing.
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger =
        member_with_role(w.db.migrator(), w.db.app_user(), other, DefaultRole::Owner).await;
    for answer in [
        get(&w.module, &caller(&stranger), a).await,
        save(&w, &stranger, a, untouched()).await,
    ] {
        assert_eq!(answer.unwrap_err().code, ErrorCode::NotFound);
    }

    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let audited: Vec<(serde_json::Value, serde_json::Value)> = sqlx::query_as(
        "SELECT before_data, after_data FROM audit_events \
         WHERE tenant_id = $1 AND action = 'payroll.pay_group.update_settings' ORDER BY occurred_at",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(audited.len(), 2);
    assert_eq!(audited[0].0["pay_day"], json!(null));
    assert_eq!(audited[0].1["pay_day"], json!(27));
    assert_eq!(audited[1].0["pay_day"], json!(27));
    w.db.drop_database().await;
}
