//! T-0280 S2, migration 0129: the company's list of pay items is made from what stands, and nobody's pay moves. The amounts
//! below were calculated by the release before it (16a01d805) from the same rows. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod group_world;

use db::testing::TestDb;
use group_world::{World, world_in};
use payroll::calc::LineKind;
use payroll::pay_items::{PayItemKind, PayItemSource};
use uuid::Uuid;

/// Allowances under a ready code and under codes of the company, one of them in two spellings; entries under a ready type and
/// under a name of the company; a joiner in the middle of the month. All by SQL, as older releases left them.
async fn seed(w: &World) {
    let t = *w.tenant.tenant_id.as_uuid();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE employees SET hire_date = DATE '2027-01-12' WHERE id = $1")
        .bind(w.people[2])
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("UPDATE contracts SET start_date = DATE '2027-01-12' WHERE employee_id = $1")
        .bind(w.people[2])
        .execute(&mut *tx)
        .await
        .unwrap();
    for (person, code, name_ar, name_en, amount, from, to) in [
        (
            0,
            "TRANSPORT",
            "بدل نقل",
            "Transport",
            60_000i64,
            "2020-01-01",
            None,
        ),
        (
            0,
            "PHONE",
            "بدل هاتف",
            "بدل هاتف",
            30_000,
            "2020-01-01",
            None,
        ),
        (
            1,
            "PHONE",
            "بدل الهاتف",
            "Phone allowance",
            25_050,
            "2026-01-01",
            None,
        ),
        (
            1,
            "FOOD",
            "بدل طعام",
            "Food",
            20_000,
            "2026-01-01",
            Some("2026-12-31"),
        ),
        (
            2,
            "TRANSPORT",
            "بدل نقل",
            "Transport",
            45_000,
            "2027-01-12",
            None,
        ),
    ] {
        sqlx::query(
            "INSERT INTO payroll_pay_components (tenant_id, employee_id, code, name_ar, name_en, amount, effective_from, \
             effective_to) VALUES ($1, $2, $3, $4, $5, $6, $7::date, $8::date)",
        )
        .bind(t)
        .bind(w.people[person])
        .bind(code)
        .bind(name_ar)
        .bind(name_en)
        .bind(amount)
        .bind(from)
        .bind(to)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
}

async fn draft(w: &World) -> Uuid {
    let t = *w.tenant.tenant_id.as_uuid();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let name: String = sqlx::query_scalar(
        "INSERT INTO payroll_entry_names (tenant_id, kind, name_ar, match_key) \
         VALUES ($1, 'DEDUCTION', 'عجز الصندوق', $2) RETURNING code",
    )
    .bind(t)
    .bind(payroll::entry_names::match_key("عجز الصندوق"))
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let run: Uuid = sqlx::query_scalar(
        "INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end) \
         VALUES ($1, $2, DATE '2027-01-01', DATE '2027-01-31') RETURNING id",
    )
    .bind(t)
    .bind(w.entity)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    for (person, kind, code, name_ar, amount) in [
        (0, "ADDITION", "BONUS", None, 50_000i64),
        (1, "DEDUCTION", name.as_str(), Some("عجز الصندوق"), 12_345),
    ] {
        sqlx::query(
            "INSERT INTO payroll_run_entries (tenant_id, run_id, employee_id, kind, code, name_ar, amount) \
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(t)
        .bind(run)
        .bind(w.people[person])
        .bind(kind)
        .bind(code)
        .bind(name_ar)
        .bind(amount)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
    run
}

/// (employee code, code, kind, amount) of every line, the names of the company written as `NAME`.
async fn lines(w: &World, run: Uuid) -> Vec<(String, String, LineKind, i64)> {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let (_, slips) = payroll::reporting::run_with_payslips(&mut tx, run)
        .await
        .unwrap()
        .unwrap();
    let short = |code: &str| {
        if payroll::entry_names::is_remembered(code) {
            "NAME".to_owned()
        } else {
            code.to_owned()
        }
    };
    slips
        .iter()
        .flat_map(|slip| {
            slip.lines.iter().map(|line| {
                (
                    slip.employee_code.clone(),
                    short(&line.code),
                    line.kind,
                    line.amount,
                )
            })
        })
        .collect()
}

/// Every row of what is money or history, as text, in one order.
async fn fingerprint(w: &World) -> Vec<(String, String)> {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let mut found = Vec::new();
    for (table, sql) in [
        (
            "runs",
            // Without the columns 0131, 0135, 0146, 0149, 0150, 0151, 0154, 0165 and 0172 add.
            "SELECT COALESCE(string_agg((to_jsonb(t) - 'item_rules' - 'item_switches' - 'sheet_overtime_way' - 'paid_leave_difference' - 'hour_policies' - 'salary_change_in_month' - 'window_from' - 'window_to' - 'counted_from' - 'worked_days' - 'attendance_accepted_at' - 'attendance_accepted_by_membership_id' - 'attendance_accepted_people' - 'attendance_accepted_check')::text, '|' ORDER BY id), '') FROM payroll_runs t",
        ),
        (
            "payslips",
            "SELECT COALESCE(string_agg(t::text, '|' ORDER BY id), '') FROM payroll_payslips t",
        ),
        (
            "entries",
            "SELECT COALESCE(string_agg((to_jsonb(t) - 'payment_way')::text, '|' ORDER BY id), '') FROM payroll_run_entries t",
        ),
        (
            "allowances of employees",
            "SELECT COALESCE(string_agg(t::text, '|' ORDER BY id), '') FROM payroll_pay_components t",
        ),
        (
            "names",
            "SELECT COALESCE(string_agg((to_jsonb(t) - 'description' - 'version')::text, '|' ORDER BY id), '') \
             FROM payroll_entry_names t",
        ),
    ] {
        let rows: String = sqlx::query_scalar(sql).fetch_one(&mut *tx).await.unwrap();
        found.push((table.to_owned(), rows));
    }
    found
}

/// A locked month as the release before left it: no names in the payslip. Triggers are off, so that it needs no approval here.
async fn locked_before(w: &World) -> Uuid {
    let admin = w.db.admin_pool().await;
    let mut tx = admin.begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(&mut *tx)
        .await
        .unwrap();
    let t = *w.tenant.tenant_id.as_uuid();
    let group: Uuid =
        sqlx::query_scalar("SELECT pay_group_id FROM payroll_runs WHERE tenant_id = $1 LIMIT 1")
            .bind(t)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    let run: Uuid = sqlx::query_scalar(
        "INSERT INTO payroll_runs (tenant_id, legal_entity_id, pay_group_id, period_start, period_end, status, locked_at, \
         gross_total, net_total, employee_count) VALUES ($1, $2, $3, DATE '2026-12-01', DATE '2026-12-31', 'LOCKED', now(), \
         690000, 690000, 1) RETURNING id",
    )
    .bind(t)
    .bind(w.entity)
    .bind(group)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO payroll_payslips (tenant_id, run_id, employee_id, employee_code, days_in_period, employed_days, \
         gross_amount, deduction_amount, net_amount, employer_contribution, lines, facts) \
         VALUES ($1, $2, $3, 'E1', 31, 31, 690000, 0, 690000, 0, $4, \
         '{\"absent_days\": 0, \"late_minutes\": 0, \"unpaid_leave_days\": 0, \"overtime_minutes\": 0, \
           \"attendance_computed_to\": null}')",
    )
    .bind(t)
    .bind(run)
    .bind(w.people[0])
    .bind(serde_json::json!([
        {"code": "BASIC", "kind": "EARNING", "amount": 600_000, "quantity": 31, "unit": "DAYS", "rate_bp": null},
        {"code": "PHONE", "kind": "EARNING", "amount": 30_000, "quantity": 31, "unit": "DAYS", "rate_bp": null},
        {"code": "TRANSPORT", "kind": "EARNING", "amount": 60_000, "quantity": 31, "unit": "DAYS", "rate_bp": null}
    ]))
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    admin.close().await;
    run
}

/// What 16a01d805 calculated for this run.
fn figures_of_the_release_before() -> Vec<(String, String, LineKind, i64)> {
    use LineKind::{Deduction, Earning, Employer};
    [
        ("E1", "BASIC", Earning, 600_000),
        ("E1", "PHONE", Earning, 30_000),
        ("E1", "TRANSPORT", Earning, 60_000),
        ("E1", "BONUS", Earning, 50_000),
        ("E1", "GOSI_EMPLOYEE", Deduction, 58_500),
        ("E1", "GOSI_EMPLOYER", Employer, 70_500),
        ("E2", "BASIC", Earning, 500_000),
        ("E2", "PHONE", Earning, 25_050),
        ("E2", "NAME", Deduction, 12_345),
        ("E2", "GOSI_EMPLOYEE", Deduction, 48_750),
        ("E2", "GOSI_EMPLOYER", Employer, 58_750),
        ("E3", "BASIC", Earning, 290_323),
        ("E3", "TRANSPORT", Earning, 29_032),
        ("E3", "GOSI_EMPLOYEE", Deduction, 31_210),
        ("E3", "GOSI_EMPLOYER", Employer, 37_016),
    ]
    .into_iter()
    .map(|(who, code, kind, amount)| (who.to_owned(), code.to_owned(), kind, amount))
    .collect()
}

/// 0134, company by company: commission on for who existed, the new name of transport only where the old one stood, and what a
/// company named itself stays. The locked month of the first one is as it was.
#[tokio::test]
async fn the_ready_names_reach_only_what_nobody_named() {
    let db = TestDb::create_empty().await;
    db::migrations::MIGRATOR
        .run_to(133, db.migrator())
        .await
        .unwrap();
    let w = world_in(db).await;
    seed(&w).await;
    let run = draft(&w).await;
    let first_slip = locked_before(&w).await;
    let mut companies = vec![w.tenant];
    for _ in 0..2 {
        companies.push(
            access::testing::tenant_with_roles(
                w.db.migrator(),
                w.db.app_user(),
                &group_world::REGISTRY,
            )
            .await,
        );
    }
    let write = async |who: usize, code: &str, ar: &str, en: Option<&str>, off: bool| {
        let mut tx = w.db.app_user().begin_tenant(&companies[who]).await.unwrap();
        sqlx::query(
            "INSERT INTO payroll_allowances (tenant_id, code, name_ar, name_en, stopped_at) \
             VALUES ($1, $2, $3, $4, CASE WHEN $5 THEN now() END)",
        )
        .bind(*companies[who].tenant_id.as_uuid())
        .bind(code)
        .bind(ar)
        .bind(en)
        .bind(off)
        .execute(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
    };
    let old = Some("Transport allowance");
    // Allowances of its own under the new name of transport and under the name of commission.
    write(1, "TRANSPORT", "بدل النقل", old, false).await;
    write(1, "PAY_1", "بدل  المواصلات", None, false).await;
    write(1, "PAY_2", "العمولة", None, false).await;
    // Names of its own, and commission switched off.
    write(2, "TRANSPORT", "بدل السيارة", old, false).await;
    write(2, "COMMISSION_ALLOWANCE", "عمولة المبيعات", None, true).await;
    let before = fingerprint(&w).await;

    db::migrations::MIGRATOR
        .run_to(134, w.db.migrator())
        .await
        .unwrap();
    assert_eq!(fingerprint(&w).await, before);
    db::migrations::MIGRATOR.run(w.db.migrator()).await.unwrap();
    let stored = async |who: usize| -> Vec<(String, String, Option<String>, bool)> {
        let mut tx = w.db.app_user().begin_tenant(&companies[who]).await.unwrap();
        sqlx::query_as(
            "SELECT code, name_ar, name_en, stopped_at IS NULL FROM payroll_allowances \
             WHERE code IN ('TRANSPORT', 'COMMISSION_ALLOWANCE') ORDER BY code",
        )
        .fetch_all(&mut *tx)
        .await
        .unwrap()
    };
    let row = |code: &str, ar: &str, en: Option<&str>, on: bool| {
        (code.to_owned(), ar.to_owned(), en.map(str::to_owned), on)
    };
    let commission = row("COMMISSION_ALLOWANCE", "عمولة", Some("Commission"), true);
    assert_eq!(
        stored(0).await,
        [
            commission,
            row("TRANSPORT", "بدل مواصلات", Some("Transportation"), true)
        ]
    );
    assert_eq!(stored(1).await, [row("TRANSPORT", "بدل النقل", old, true)]);
    assert_eq!(
        stored(2).await,
        [
            row("COMMISSION_ALLOWANCE", "عمولة المبيعات", None, false),
            row("TRANSPORT", "بدل السيارة", old, true)
        ]
    );
    // FORCE RLS is back.
    let forced: bool = sqlx::query_scalar(
        "SELECT relforcerowsecurity FROM pg_class WHERE oid = 'payroll_allowances'::regclass",
    )
    .fetch_one(w.db.migrator())
    .await
    .unwrap();
    assert!(forced);

    // The run pays what the release before calculated, and the locked payslip has its old names.
    w.calculate(run).await;
    assert_eq!(lines(&w, run).await, figures_of_the_release_before());
    let slip = payroll::payslips::get(
        &w.module,
        &group_world::caller(&w.hr),
        first_slip,
        w.people[0],
    )
    .await
    .unwrap();
    assert_eq!(slip.facts.words, 0);
    let names: Vec<_> = slip
        .component_names
        .iter()
        .map(|n| n.name_ar.as_str())
        .collect();
    assert_eq!(names, ["بدل هاتف", "بدل نقل"]);

    // A row the release before writes for an employee makes its item with the ready names.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO payroll_pay_components (tenant_id, employee_id, code, name_ar, name_en, amount, effective_from) \
         VALUES ($1, $2, 'PAY_READY_EDUCATION', 'تعليم', 'School', 100, DATE '2027-02-01')",
    )
    .bind(*w.tenant.tenant_id.as_uuid())
    .bind(w.people[0])
    .execute(&mut *tx)
    .await
    .unwrap();
    let made: (String, String) = sqlx::query_as(
        "SELECT name_ar, name_en FROM payroll_allowances WHERE code = 'PAY_READY_EDUCATION'",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(made, ("بدل تعليم".into(), "Education allowance".into()));
    drop(tx);
    w.db.drop_database().await;
}

#[tokio::test]
async fn the_same_run_pays_the_same_before_and_after_the_migration() {
    let db = TestDb::create_empty().await;
    // Everything before 0129.
    db::migrations::MIGRATOR
        .run_to(128, db.migrator())
        .await
        .unwrap();
    let w = world_in(db).await;
    seed(&w).await;
    let run = draft(&w).await;
    let locked = locked_before(&w).await;
    let before = fingerprint(&w).await;

    db::migrations::MIGRATOR.run(w.db.migrator()).await.unwrap();

    // Not one row of a run, a payslip, an entry or an employee's allowance is written.
    assert_eq!(fingerprint(&w).await, before);

    // Each code in use is an item, with its newest name; the ready one with the name it is printed with.
    let list = payroll::pay_items::list(
        &w.module,
        &group_world::caller(&w.hr),
        Some(PayItemKind::Allowance),
        None,
    )
    .await
    .unwrap();
    let found: Vec<_> = list
        .items
        .iter()
        .filter(|item| item.use_count > 0)
        .map(|item| {
            (
                item.code.as_str(),
                item.source,
                item.name_ar.as_str(),
                item.name_en.as_deref(),
                item.use_count,
                item.stopped_at,
            )
        })
        .collect();
    let (ready, own) = (PayItemSource::Ready, PayItemSource::Company);
    let transport = Some("Transportation");
    assert_eq!(
        found,
        [
            ("TRANSPORT", ready, "بدل مواصلات", transport, 2, None),
            ("PHONE", own, "بدل الهاتف", Some("Phone allowance"), 2, None),
            ("FOOD", own, "بدل طعام", Some("Food"), 1, None),
        ]
    );

    // The open run, calculated now, pays to the halala what the release before calculated.
    let done = w.calculate(run).await;
    let totals = [
        done.gross_total,
        done.deduction_total,
        done.net_total,
        done.employer_contribution_total,
    ];
    assert_eq!(
        totals.map(|total| total.halalas()),
        [1_584_405, 150_805, 1_433_600, 166_266]
    );
    assert_eq!(lines(&w, run).await, figures_of_the_release_before());

    // The locked month prints its old words, also after a rename and a new row of the same allowance.
    let names = |slip: payroll::payslips::Payslip| -> Vec<String> {
        slip.component_names
            .into_iter()
            .map(|name| name.name_ar)
            .collect()
    };
    let hr = group_world::caller(&w.hr);
    let read = async || {
        payroll::payslips::get(&w.module, &hr, locked, w.people[0])
            .await
            .unwrap()
    };
    let old_words = names(read().await);
    assert_eq!(old_words, ["بدل هاتف", "بدل نقل"]);
    let phone = list.items.iter().find(|i| i.code == "PHONE").unwrap();
    let patch = payroll::pay_items::PayItemPatch {
        expected_version: phone.version,
        name_ar: Some("بدل اتصالات".into()),
        ..Default::default()
    };
    payroll::pay_items::update(
        &w.module,
        &hr,
        &group_world::meta(),
        PayItemKind::Allowance,
        "PHONE",
        &patch,
    )
    .await
    .unwrap();
    assert_eq!(names(read().await), old_words);
    w.db.drop_database().await;
}
