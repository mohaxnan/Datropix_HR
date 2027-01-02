//! T-0129 reports against a real PostgreSQL (TestDb): every report as JSON and as an audited Excel
//! export for company-wide HR; a manager's team scope and the module permission of the sensitive
//! reports; an employee without report permissions; the department filter with sub-units; tenant
//! isolation; and the synthetic demo company exported without any identity number or IBAN.
//! Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::Read;
use std::sync::Arc;

use access::testing::{member, member_with_role, tenant_with_roles};
use access::{Caller, DataScope, DefaultRole, Principal, Registry, RoleAccess};
use audit::RequestMeta;
use chrono::{Days, NaiveDate};
use db::testing::TestDb;
use kernel::{CivilDate, ErrorCode, FakeClock, SystemClock, TenantContext};
use payroll::Payroll;
use payroll::runs::PayrollRunInput;
use reports::handover::{HandoverInput, HandoverLayout};
use reports::{ReportCode, ReportFile, ReportFilter, Reports};
use uuid::Uuid;

/// T-0244 S5: `payroll::runs::create`, also behind an earlier month that is still open (409 PREVIOUS_UNCLOSED) or
/// before the latest month (409 EARLIER_THAN_LATEST). These tests need several open months at once, or build months
/// newest first, as a reopened month or the release before S5 leaves them; such a run is written as `runs::create`
/// writes it. Every other answer is passed on.
async fn create_run(
    module: &payroll::Payroll,
    by: &access::Caller<'_>,
    meta: &audit::RequestMeta,
    input: &payroll::runs::PayrollRunInput,
) -> Result<payroll::runs::PayrollRun, kernel::AppError> {
    match payroll::runs::create(module, by, meta, input).await {
        Err(error)
            if error.details.first().is_some_and(|detail| {
                detail.code == "PREVIOUS_UNCLOSED" || detail.code == "EARLIER_THAN_LATEST"
            }) =>
        {
            let tenant = by.principal.tenant;
            let mut tx = module.database().begin_tenant(&tenant).await.unwrap();
            let id: uuid::Uuid = sqlx::query_scalar(
                "INSERT INTO payroll_runs (tenant_id, legal_entity_id, period_start, period_end, created_by_membership_id) \
                 SELECT $1, $2, m.d, (m.d + interval '1 month - 1 day')::date, $4 FROM (SELECT $3::date AS d) m RETURNING id",
            )
            .bind(*tenant.tenant_id.as_uuid())
            .bind(input.legal_entity_id)
            .bind(format!("{}-01", input.month))
            .bind(by.principal.membership_id)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            tx.commit().await.unwrap();
            payroll::runs::get(module, by, id).await
        }
        other => other,
    }
}

static ACCESS: RoleAccess = RoleAccess;
const REGISTRY: Registry = Registry::new(&[
    access::PERMISSIONS,
    tenancy::PERMISSIONS,
    approvals::PERMISSIONS,
    people::PERMISSIONS,
    leave::PERMISSIONS,
    attendance::PERMISSIONS,
    payroll::PERMISSIONS,
    loans::PERMISSIONS,
    eos::PERMISSIONS,
    discipline::PERMISSIONS,
    reports::PERMISSIONS,
]);

fn caller(principal: &Principal) -> Caller<'_> {
    Caller {
        principal: *principal,
        access: &ACCESS,
    }
}

fn meta() -> RequestMeta {
    RequestMeta::default()
}

fn date(y: i32, m: u32, d: u32) -> CivilDate {
    CivilDate::from_ymd(y, m, d).unwrap()
}

fn reports_module(db: &TestDb) -> Reports {
    Reports::new(db.app_user().clone(), Arc::new(SystemClock))
}

struct Company {
    tenant: TenantContext,
    hr: Principal,
    /// manager role (TEAM), linked to `mgr` (STAFF reports to him).
    manager: Principal,
    /// employee role (SELF), linked to `staff`.
    staff_member: Principal,
    hq: Uuid,
    sales: Uuid,
    staff: Uuid,
    run: Uuid,
}

/// HQ ⊃ SALES. MGR (Saudi, HQ), STAFF (non-Saudi woman, SALES, reports to MGR), FORMER (SALES,
/// left 2026-11-15), NEWBIE (no department, hired 2026-12-01). A payroll run for 2026-11, an ACTIVE
/// loan and a PENDING violation of STAFF, an iqama of STAFF expiring in 20 days.
async fn company(db: &TestDb) -> Company {
    company_on(db, reports_module(db).today()).await
}

/// [`company`] as it stands on `today`: the iqama ends 20 days later, the violation was two days before.
async fn company_on(db: &TestDb, today: NaiveDate) -> Company {
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let hr = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
    let manager = member(
        db.migrator(),
        db.app_user(),
        tenant,
        &[("manager", DataScope::Team)],
    )
    .await;
    let staff_member = member(
        db.migrator(),
        db.app_user(),
        tenant,
        &[("employee", DataScope::OwnSelf)],
    )
    .await;
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let t = *tenant.tenant_id.as_uuid();
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en, mhrsd_office_code, mhrsd_sequence, \
         payroll_bank_sarie_id) VALUES ($1, 'منشأة تجريبية', 'Synthetic Co', '1', '12345', 'RJHISARI') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    // The month is paid from live attendance: the confirmed sheet has its own tests (T-0149).
    sqlx::query(
        "INSERT INTO tenant_settings (tenant_id, key, value_type, value) \
         VALUES ($1, 'payroll.attendance_source', 'string', '\"LIVE\"')",
    )
    .bind(t)
    .execute(&mut *tx)
    .await
    .unwrap();
    let hq: Uuid = sqlx::query_scalar(
        "INSERT INTO org_units (tenant_id, code, name_ar, name_en) VALUES ($1, 'HQ', 'الإدارة', 'HQ') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let sales: Uuid = sqlx::query_scalar(
        "INSERT INTO org_units (tenant_id, code, name_ar, name_en, parent_id) \
         VALUES ($1, 'SALES', '=المبيعات', 'Sales', $2) RETURNING id",
    )
    .bind(t)
    .bind(hq)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let employee = |code: &'static str,
                    nationality: &'static str,
                    gender: &'static str,
                    hire: &'static str,
                    end: Option<&'static str>,
                    unit: Option<Uuid>| {
        sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
             family_name_en, nationality, gender, hire_date, end_date, status, legal_entity_id, org_unit_id) \
             VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', $3, $4, $5::date, $6::date, \
                     CASE WHEN $6::date IS NULL THEN 'ACTIVE' ELSE 'INACTIVE' END, $7, $8) RETURNING id",
        )
        .bind(t)
        .bind(code)
        .bind(nationality)
        .bind(gender)
        .bind(hire)
        .bind(end)
        .bind(entity)
        .bind(unit)
    };
    let mgr = employee("MGR", "SAU", "MALE", "2015-01-01", None, Some(hq))
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let staff = employee("STAFF", "EGY", "FEMALE", "2019-01-01", None, Some(sales))
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    employee(
        "FORMER",
        "SAU",
        "MALE",
        "2020-01-01",
        Some("2026-11-15"),
        Some(sales),
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let newbie = employee("NEWBIE", "SAU", "MALE", "2026-12-01", None, None)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    sqlx::query("UPDATE employees SET manager_id = $2 WHERE tenant_id = $1 AND id = $3")
        .bind(t)
        .bind(mgr)
        .bind(staff)
        .execute(&mut *tx)
        .await
        .unwrap();
    for id in [mgr, staff, newbie] {
        sqlx::query(
            "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, weekly_hours, basic_salary, \
             housing_allowance, other_allowances) \
             SELECT $1, $2, 'INDEFINITE', hire_date, 40, 1000000, 250000, 0 FROM employees WHERE id = $2",
        )
        .bind(t)
        .bind(id)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    people::directory::seed_user_link(&mut tx, mgr, manager.membership_id)
        .await
        .unwrap();
    people::directory::seed_user_link(&mut tx, staff, staff_member.membership_id)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO identity_documents (tenant_id, employee_id, document_type, expiry_date) \
         VALUES ($1, $2, 'IQAMA', $3)",
    )
    .bind(t)
    .bind(staff)
    .bind(today.checked_add_days(Days::new(20)).unwrap())
    .execute(&mut *tx)
    .await
    .unwrap();
    let loan: Uuid = sqlx::query_scalar(
        "INSERT INTO loans (tenant_id, employee_id, kind, principal, installment_count, first_month) \
         VALUES ($1, $2, 'LOAN', 200000, 2, DATE '2027-01-01') RETURNING id",
    )
    .bind(t)
    .bind(staff)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO loan_installments (tenant_id, loan_id, seq, due_month, amount) \
         VALUES ($1, $2, 1, DATE '2027-01-01', 100000), ($1, $2, 2, DATE '2027-02-01', 100000)",
    )
    .bind(t)
    .bind(loan)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query("UPDATE loans SET status = 'ACTIVE', decided_at = now() WHERE id = $1")
        .bind(loan)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let payroll = Payroll::new(
        db.app_user().clone(),
        Arc::new(SystemClock),
        Arc::new(attendance::NoAbsences),
        None,
    );
    let as_hr = caller(&hr);
    let run = create_run(
        &payroll,
        &as_hr,
        &meta(),
        &PayrollRunInput {
            legal_entity_id: entity,
            month: "2026-11".to_owned(),
        },
    )
    .await
    .unwrap();
    payroll::runs::calculate_run(&payroll, &as_hr, &meta(), run.id)
        .await
        .unwrap();

    record_violation(db, &hr, staff, today - chrono::Duration::days(2), today).await;

    Company {
        tenant,
        hr,
        manager,
        staff_member,
        hq,
        sales,
        staff,
        run: run.id,
    }
}

/// A clock that stands at noon of `day` in Saudi Arabia.
fn clock_on(day: NaiveDate) -> Arc<FakeClock> {
    Arc::new(FakeClock::new(day.and_hms_opt(9, 0, 0).unwrap().and_utc()))
}

/// A lateness of `employee` on `occurred_on`, recorded by `hr` on `today`.
async fn record_violation(
    db: &TestDb,
    hr: &Principal,
    employee: Uuid,
    occurred_on: NaiveDate,
    today: NaiveDate,
) {
    discipline::violations::record(
        &discipline::Discipline::new(db.app_user().clone(), clock_on(today)),
        &caller(hr),
        &meta(),
        &discipline::violations::ViolationInput {
            employee_id: employee,
            violation_code: "late_15_no_impact".into(),
            occurred_on: CivilDate::from_naive(occurred_on),
            discovered_on: None,
            investigation_notes: Some("Synthetic investigation".into()),
            occurred_time: None,
            severity: None,
            share_with_employee: None,
            attachment_file_ids: None,
        },
    )
    .await
    .unwrap();
}

/// The days around the violation of [`company`]. Without a period the discipline report starts on 1 January, which
/// leaves that violation out on the first two days of a year.
fn last_days(module: &Reports) -> ReportFilter {
    ReportFilter {
        from: Some(CivilDate::from_naive(
            module.today() - chrono::Duration::days(3),
        )),
        ..ReportFilter::default()
    }
}

/// The XML parts of a workbook, concatenated.
fn workbook_text(file: &ReportFile) -> String {
    assert!(file.bytes.starts_with(b"PK"), "an xlsx is a zip file");
    assert!(file.file_name.ends_with(".xlsx"));
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(&file.bytes)).unwrap();
    let mut out = String::new();
    for i in 0..archive.len() {
        let mut part = archive.by_index(i).unwrap();
        part.read_to_string(&mut out).unwrap();
    }
    out
}

/// The texts (`t="s"`) and numbers of column `col` of worksheet `n` (1 = the information sheet), by row.
fn column_values(file: &ReportFile, n: usize, col: char) -> Vec<(u32, String)> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(&file.bytes)).unwrap();
    let mut part = |name: &str| {
        let mut out = String::new();
        let mut entry = archive.by_name(name).unwrap();
        entry.read_to_string(&mut out).unwrap();
        out
    };
    let strings: Vec<String> = part("xl/sharedStrings.xml")
        .split("<si>")
        .skip(1)
        .map(|item| {
            let (_, text) = item.split_once("<t").unwrap();
            let (_, text) = text.split_once('>').unwrap();
            text.split_once("</t>").unwrap().0.to_owned()
        })
        .collect();
    part(&format!("xl/worksheets/sheet{n}.xml"))
        .split("<c r=\"")
        .skip(1)
        .filter_map(|cell| {
            let (at, rest) = cell.split_once('"')?;
            let row: u32 = at.strip_prefix(col)?.parse().ok()?;
            let (head, rest) = rest.split_once("<v>")?;
            let value = rest.split_once("</v>")?.0;
            let text = if head.contains("t=\"s\"") {
                strings[value.parse::<usize>().unwrap()].clone()
            } else {
                value.to_owned()
            };
            Some((row, text))
        })
        .collect()
}

/// The value beside `label` on the information sheet.
fn info(file: &ReportFile, label: &str) -> Option<String> {
    let (row, _) = column_values(file, 1, 'A')
        .into_iter()
        .find(|(_, text)| text == label)?;
    let values = column_values(file, 1, 'B');
    values.into_iter().find(|(r, _)| *r == row).map(|(_, v)| v)
}

/// A date as Excel stores it.
fn serial(day: CivilDate) -> String {
    let start = NaiveDate::from_ymd_opt(1899, 12, 30).unwrap();
    (day.as_naive() - start).num_days().to_string()
}

async fn export(
    module: &Reports,
    who: &Caller<'_>,
    report: ReportCode,
    filter: &ReportFilter,
) -> Result<ReportFile, kernel::AppError> {
    let m = meta();
    match report {
        ReportCode::Headcount => reports::headcount::export(module, who, &m, filter).await,
        ReportCode::Attendance => reports::attendance::export(module, who, &m, filter).await,
        ReportCode::Leave => reports::leave::export(module, who, &m, filter).await,
        ReportCode::Payroll => reports::payroll::export(module, who, &m, filter).await,
        ReportCode::ExpiringDocuments => reports::documents::export(module, who, &m, filter).await,
        ReportCode::EosLiability => reports::eos::export(module, who, &m, filter).await,
        ReportCode::Loans => reports::loans::export(module, who, &m, filter).await,
        ReportCode::Discipline => reports::discipline::export(module, who, &m, filter).await,
    }
}

fn filter_for(report: ReportCode, company: &Company) -> ReportFilter {
    match report {
        ReportCode::Payroll => ReportFilter {
            run_id: Some(company.run),
            ..ReportFilter::default()
        },
        ReportCode::Attendance => ReportFilter {
            from: Some(date(2026, 11, 1)),
            to: Some(date(2026, 11, 30)),
            ..ReportFilter::default()
        },
        _ => ReportFilter::default(),
    }
}

async fn export_count(db: &TestDb, tenant: &TenantContext) -> i64 {
    // audit_events has FORCE RLS: read it inside a tenant transaction, like the application does.
    let mut tx = db.app_user().begin_tenant(tenant).await.unwrap();
    sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE tenant_id = $1 AND action = 'reports.report.export'",
    )
    .bind(tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap()
}

/// T-0191: the information sheet names the legal entity and the department of the filter. No id ever,
/// and no name of something unknown, of another company, or outside the reader's reach.
#[tokio::test]
async fn an_export_names_the_entity_and_the_department_never_an_id() {
    let db = TestDb::create().await;
    let c = company(&db).await;
    let other = company(&db).await;
    let module = reports_module(&db);
    // A second entity and a department nobody works in, and the other company's names.
    let seed = |tenant: TenantContext, entity: &'static str, unit: &'static str| {
        let db = &db;
        async move {
            let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
            let t = *tenant.tenant_id.as_uuid();
            let entity: Uuid = sqlx::query_scalar(
                "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, $2, $2) RETURNING id",
            )
            .bind(t)
            .bind(entity)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            let unit: Uuid = sqlx::query_scalar(
                "INSERT INTO org_units (tenant_id, name_ar, name_en) VALUES ($1, $2, $2) RETURNING id",
            )
            .bind(t)
            .bind(unit)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            tx.commit().await.unwrap();
            (entity, unit)
        }
    };
    let (entity, unit) = seed(c.tenant, "كيان الاختبار", "قسم الاختبار").await;
    let (foreign_entity, foreign_unit) = seed(other.tenant, "كيان غريب", "قسم غريب").await;
    let mut tx = db.app_user().begin_tenant(&c.tenant).await.unwrap();
    let main: Uuid = sqlx::query_scalar(
        "SELECT legal_entity_id FROM employees WHERE tenant_id = $1 AND id = $2",
    )
    .bind(c.tenant.tenant_id.as_uuid())
    .bind(c.staff)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let (hr, manager) = (caller(&c.hr), caller(&c.manager));
    let unknown = Uuid::now_v7();
    let all_of_it = "جميع الكيانات ضمن صلاحيتك";
    for report in ReportCode::ALL {
        let text = |who, legal_entity_id, org_unit_id| {
            let filter = ReportFilter {
                legal_entity_id,
                org_unit_id,
                ..filter_for(report, &c)
            };
            let module = &module;
            async move { workbook_text(&export(module, who, report, &filter).await.unwrap()) }
        };
        let hidden = |text: &str, ids: &[Uuid], names: &[&str]| {
            for id in ids {
                assert!(!text.contains(&id.to_string()), "{report:?}: an id");
            }
            for name in names {
                assert!(!text.contains(name), "{report:?}: {name}");
            }
        };
        let named = text(&hr, Some(entity), Some(unit)).await;
        assert!(named.contains("الكيان النظامي"), "{report:?}");
        assert!(named.contains("قسم الاختبار"), "{report:?}");
        assert!(!named.contains("المعرف"), "{report:?}");
        hidden(&named, &[entity, unit], &[all_of_it]);
        // The payroll report names the entity of its run whatever the filter says.
        let payroll = report == ReportCode::Payroll;
        assert_eq!(named.contains("كيان الاختبار"), !payroll, "{report:?}");
        for (entity, unit) in [(foreign_entity, foreign_unit), (unknown, unknown)] {
            let none = text(&hr, Some(entity), Some(unit)).await;
            hidden(
                &none,
                &[entity, unit],
                &["كيان غريب", "قسم غريب", all_of_it],
            );
        }
        let everything = text(&hr, None, None).await;
        assert_eq!(everything.contains(all_of_it), !payroll, "{report:?}");
        assert!(
            !everything.contains("الإدارة والإدارات التابعة لها"),
            "{report:?}"
        );
        // The manager reads the names around his own people only.
        if report.module_permission().is_none() {
            let team = text(&manager, Some(main), Some(c.sales)).await;
            assert!(team.contains("منشأة تجريبية") && team.contains("=المبيعات"));
            let outside = text(&manager, Some(entity), Some(unit)).await;
            hidden(
                &outside,
                &[entity, unit],
                &["كيان الاختبار", "قسم الاختبار", all_of_it],
            );
        }
    }
    db.drop_database().await;
}

#[tokio::test]
async fn hr_gets_every_report_and_every_export_is_audited() {
    let db = TestDb::create().await;
    let c = company(&db).await;
    let module = reports_module(&db);
    let hr = caller(&c.hr);

    let catalog = reports::catalog(&module, &hr).await.unwrap();
    assert_eq!(catalog.items, ReportCode::ALL.to_vec());

    // Headcount on 2026-12-12, movement of November.
    let headcount = reports::headcount::get(
        &module,
        &hr,
        &ReportFilter {
            as_of: Some(date(2026, 12, 12)),
            from: Some(date(2026, 11, 1)),
            to: Some(date(2026, 12, 12)),
            ..ReportFilter::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(headcount.total, 3, "FORMER left in November");
    assert_eq!((headcount.saudi_count, headcount.non_saudi_count), (2, 1));
    assert_eq!(headcount.saudi_share_bp, 6_667);
    assert_eq!(headcount.movement.len(), 2);
    assert_eq!(headcount.movement[0].leavers, 1);
    assert_eq!(headcount.movement[1].hires, 1);
    assert!(
        headcount
            .by_org_unit
            .iter()
            .any(|g| g.key.is_none() && g.count == 1)
    );

    // Department filter: HQ covers SALES below it; SALES alone.
    let in_unit = |unit| ReportFilter {
        as_of: Some(date(2026, 12, 12)),
        org_unit_id: Some(unit),
        ..ReportFilter::default()
    };
    let hq = reports::headcount::get(&module, &hr, &in_unit(c.hq))
        .await
        .unwrap();
    assert_eq!(hq.total, 2);
    let sales = reports::headcount::get(&module, &hr, &in_unit(c.sales))
        .await
        .unwrap();
    assert_eq!(sales.total, 1);

    // Payroll: the run's own totals when nothing is filtered.
    let run = reports::payroll::get(&module, &hr, &filter_for(ReportCode::Payroll, &c))
        .await
        .unwrap();
    assert_eq!(run.month, "2026-11");
    assert_eq!(run.legal_entity_name_en, "Synthetic Co");
    let gross: i64 = run.items.iter().map(|r| r.gross.halalas()).sum();
    assert_eq!(run.totals.gross.halalas(), gross);
    assert!(run.totals.employee_count >= 2);
    assert!(run.by_component.iter().any(|c| c.code == "BASIC"));
    let unknown = reports::payroll::get(
        &module,
        &hr,
        &ReportFilter {
            run_id: Some(Uuid::now_v7()),
            ..ReportFilter::default()
        },
    )
    .await
    .unwrap_err();
    assert_eq!(unknown.code, ErrorCode::NotFound);
    let missing = reports::payroll::get(&module, &hr, &ReportFilter::default())
        .await
        .unwrap_err();
    assert_eq!(missing.code, ErrorCode::ValidationFailed);

    let loans = reports::loans::get(&module, &hr, &ReportFilter::default())
        .await
        .unwrap();
    assert_eq!(loans.loan_count, 1);
    // Approved, not paid out: nothing is owed yet (T-0193).
    assert_eq!(loans.outstanding_total.halalas(), 0);
    assert_eq!(
        loans.awaiting_payout_total.map(|m| m.halalas()),
        Some(200_000)
    );
    let mut tx = db.app_user().begin_tenant(&c.tenant).await.unwrap();
    sqlx::query(
        "UPDATE loans SET disbursed_on = CURRENT_DATE, disbursement_method = 'CASH', \
         disbursement_recorded_at = now() WHERE id = $1",
    )
    .bind(loans.items[0].loan_id)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let loans = reports::loans::get(&module, &hr, &ReportFilter::default())
        .await
        .unwrap();
    assert_eq!(loans.outstanding_total.halalas(), 200_000);
    assert_eq!(loans.by_kind[0].outstanding.halalas(), 200_000);
    assert_eq!(loans.awaiting_payout_total, None);
    assert_eq!(loans.items[0].employee.id, c.staff);
    assert_eq!(loans.items[0].next_due_month.as_deref(), Some("2027-01"));

    let documents = reports::documents::get(&module, &hr, &ReportFilter::default())
        .await
        .unwrap();
    assert_eq!(documents.documents.len(), 1);
    assert_eq!(documents.documents[0].days_left, 20);

    let eos = reports::eos::get(&module, &hr, &ReportFilter::default())
        .await
        .unwrap();
    assert_eq!(eos.items.len(), 3);
    let mgr = eos
        .items
        .iter()
        .find(|r| r.employee.employee_code == "MGR")
        .unwrap();
    let mgr_award = mgr.award.unwrap().halalas();
    assert!(mgr_award > 0);
    assert_eq!(
        mgr.total.unwrap().halalas(),
        mgr_award + mgr.leave_encashment.unwrap().halalas()
    );
    // T-0140: a row without a contract shows its wage as missing (null) and the totals leave it out.
    for row in &eos.items {
        let missing = row.warnings.iter().any(|w| w == "NO_CONTRACT");
        assert_eq!(row.wage_base.is_none(), missing);
        assert_eq!(row.total.is_none(), missing);
    }
    assert_eq!(
        eos.missing_wage_count,
        i64::try_from(eos.items.iter().filter(|r| r.wage_base.is_none()).count()).unwrap()
    );
    assert_eq!(
        eos.total.halalas(),
        eos.items
            .iter()
            .filter_map(|r| r.total)
            .map(|m| m.halalas())
            .sum::<i64>()
    );

    let discipline = reports::discipline::get(&module, &hr, &last_days(&module))
        .await
        .unwrap();
    assert_eq!(discipline.total, 1);
    assert_eq!(discipline.items[0].pending, 1);
    assert_eq!(discipline.approved_deductions.halalas(), 0);

    let attendance =
        reports::attendance::get(&module, &hr, &filter_for(ReportCode::Attendance, &c))
            .await
            .unwrap();
    // MGR, STAFF and FORMER were employed in November; NEWBIE was not.
    assert_eq!(attendance.items.len(), 3);

    let leave = reports::leave::get(&module, &hr, &ReportFilter::default())
        .await
        .unwrap();
    assert!(leave.items.iter().any(|r| r.leave_type_code == "annual"));

    // Bad ranges are refused before anything is read.
    let reversed = reports::discipline::get(
        &module,
        &hr,
        &ReportFilter {
            from: Some(date(2026, 6, 2)),
            to: Some(date(2026, 6, 1)),
            ..ReportFilter::default()
        },
    )
    .await
    .unwrap_err();
    assert_eq!(reversed.code, ErrorCode::ValidationFailed);

    // Every report exports; every export writes one audit event with the report and filters.
    for report in ReportCode::ALL {
        let file = export(&module, &hr, report, &filter_for(report, &c))
            .await
            .unwrap();
        let text = workbook_text(&file);
        assert!(text.contains("rightToLeft=\"1\""), "{report:?}");
        assert!(file.file_name.starts_with(report.slug()));
        // The department name starting with "=" is text, never a formula.
        assert!(!text.contains("<f>"), "{report:?}");
    }
    assert_eq!(export_count(&db, &c.tenant).await, 8);
    let mut tx = db.app_user().begin_tenant(&c.tenant).await.unwrap();
    let (actor, after): (Option<Uuid>, serde_json::Value) = sqlx::query_as(
        "SELECT actor_membership_id, after_data FROM audit_events WHERE tenant_id = $1 \
         AND action = 'reports.report.export' AND after_data->>'report' = 'PAYROLL'",
    )
    .bind(c.tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(actor, Some(c.hr.membership_id));
    assert_eq!(after["filters"]["run_id"], c.run.to_string());
    assert_eq!(after["format"], "XLSX");
}

/// Without a period the discipline report is the year so far, by the date in Saudi Arabia. On 1 January it starts again
/// and the last days of December are still there for who asks for them.
#[tokio::test]
async fn the_discipline_report_starts_again_on_the_first_of_january() {
    let db = TestDb::create().await;
    let day = |y, m, d| NaiveDate::from_ymd_opt(y, m, d).unwrap();
    let new_year = day(2027, 1, 1);
    // One violation on 29 December (the company's own), then one on each of these days.
    let c = company_on(&db, day(2026, 12, 31)).await;
    for on in [day(2026, 12, 31), new_year, day(2027, 1, 2)] {
        record_violation(&db, &c.hr, c.staff, on, on).await;
    }
    let hr = caller(&c.hr);
    let at = |clock| Reports::new(db.app_user().clone(), clock);
    // 31 December 23:59 and 1 January 00:00 in Riyadh: 20:59 and 21:00 UTC of the same day.
    let utc = |h, m| {
        let time = day(2026, 12, 31).and_hms_opt(h, m, 0).unwrap();
        Arc::new(FakeClock::new(time.and_utc()))
    };
    for (clock, from, to, total) in [
        (
            clock_on(day(2026, 12, 31)),
            day(2026, 1, 1),
            day(2026, 12, 31),
            2,
        ),
        (utc(20, 59), day(2026, 1, 1), day(2026, 12, 31), 2),
        (utc(21, 0), new_year, new_year, 1),
        (clock_on(new_year), new_year, new_year, 1),
        (clock_on(day(2027, 1, 2)), new_year, day(2027, 1, 2), 2),
    ] {
        let report = reports::discipline::get(&at(clock), &hr, &ReportFilter::default())
            .await
            .unwrap();
        assert_eq!(
            (report.from.as_naive(), report.to.as_naive(), report.total),
            (from, to, total)
        );
        assert_eq!(report.items.len(), 1);
        assert_eq!(report.items[0].violations, total);
    }
    let over_the_year = ReportFilter {
        from: Some(date(2026, 12, 29)),
        ..ReportFilter::default()
    };
    let report = reports::discipline::get(&at(clock_on(day(2027, 1, 2))), &hr, &over_the_year)
        .await
        .unwrap();
    assert_eq!(report.total, 4, "nothing is lost between the two years");
}

#[tokio::test]
async fn managers_see_their_team_and_never_payroll_eos_or_loans() {
    let db = TestDb::create().await;
    let c = company(&db).await;
    let module = reports_module(&db);
    let manager = caller(&c.manager);

    let catalog = reports::catalog(&module, &manager).await.unwrap();
    assert_eq!(
        catalog.items,
        vec![
            ReportCode::Headcount,
            ReportCode::Attendance,
            ReportCode::Leave,
            ReportCode::ExpiringDocuments,
            ReportCode::Discipline,
        ]
    );
    // His team is STAFF only.
    let headcount = reports::headcount::get(&module, &manager, &ReportFilter::default())
        .await
        .unwrap();
    assert_eq!(headcount.total, 1);
    let documents = reports::documents::get(&module, &manager, &ReportFilter::default())
        .await
        .unwrap();
    assert_eq!(documents.documents.len(), 1);
    let discipline = reports::discipline::get(&module, &manager, &last_days(&module))
        .await
        .unwrap();
    assert_eq!(discipline.items.len(), 1);
    assert_eq!(discipline.items[0].employee.id, c.staff);

    for report in [
        ReportCode::Payroll,
        ReportCode::EosLiability,
        ReportCode::Loans,
    ] {
        let error = export(&module, &manager, report, &filter_for(report, &c))
            .await
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::Forbidden, "{report:?}");
    }
    let error = reports::payroll::get(&module, &manager, &filter_for(ReportCode::Payroll, &c))
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);

    // An employee holds no report permission: 403 everywhere (the catalog too), nothing audited.
    let staff = caller(&c.staff_member);
    let error = reports::catalog(&module, &staff).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    for report in ReportCode::ALL {
        let error = export(&module, &staff, report, &filter_for(report, &c))
            .await
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::Forbidden, "{report:?}");
    }
    let error = reports::headcount::get(&module, &staff, &ReportFilter::default())
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    assert_eq!(export_count(&db, &c.tenant).await, 0);
}

#[tokio::test]
async fn a_company_never_sees_another_companys_people_or_runs() {
    let db = TestDb::create().await;
    let a = company(&db).await;
    let b = company(&db).await;
    let module = reports_module(&db);
    let hr_a = caller(&a.hr);

    let headcount = reports::headcount::get(&module, &hr_a, &ReportFilter::default())
        .await
        .unwrap();
    assert_eq!(headcount.total, 3, "only company A's employees");
    // B's run and B's department, asked for by A: not found / nobody.
    let error = reports::payroll::get(
        &module,
        &hr_a,
        &ReportFilter {
            run_id: Some(b.run),
            ..ReportFilter::default()
        },
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    let other_unit = reports::headcount::get(
        &module,
        &hr_a,
        &ReportFilter {
            org_unit_id: Some(b.hq),
            ..ReportFilter::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(other_unit.total, 0);
    let loans = reports::loans::get(&module, &hr_a, &ReportFilter::default())
        .await
        .unwrap();
    assert!(loans.items.iter().all(|row| row.employee.id == a.staff));
    let eos = reports::eos::get(&module, &hr_a, &ReportFilter::default())
        .await
        .unwrap();
    assert!(eos.items.iter().all(|row| row.employee.id != b.staff));
    // A's export is audited in A only.
    export(&module, &hr_a, ReportCode::Loans, &ReportFilter::default())
        .await
        .unwrap();
    assert_eq!(export_count(&db, &a.tenant).await, 1);
    assert_eq!(export_count(&db, &b.tenant).await, 0);
}

#[tokio::test]
async fn the_demo_company_exports_without_identity_numbers_or_iban() {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let owner = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::Owner).await;
    let keyring = secrets::Keyring::new(Arc::new(secrets::LocalKek::for_tests(3)));
    let module = reports_module(&db);
    let today: NaiveDate = module.today();
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'Demo') RETURNING id",
    )
    .bind(tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let created = people::demo::seed_synthetic(&mut tx, &keyring, &[entity], today)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(created, people::demo::DEMO_EMPLOYEES);

    let owner = caller(&owner);
    for report in [
        ReportCode::Headcount,
        ReportCode::Leave,
        ReportCode::ExpiringDocuments,
        ReportCode::EosLiability,
        ReportCode::Loans,
        ReportCode::Discipline,
    ] {
        let file = export(&module, &owner, report, &ReportFilter::default())
            .await
            .unwrap();
        let text = workbook_text(&file);
        // The demo's synthetic national IDs (10000000NN), iqamas (20000000NN), passports (XNNNNNNN)
        // and IBANs (SA00…) never reach a workbook.
        for number in 1..=people::demo::DEMO_EMPLOYEES {
            for secret in [
                format!("10000000{number:02}"),
                format!("20000000{number:02}"),
                format!("X{number:07}"),
            ] {
                assert!(
                    !text.contains(&secret),
                    "{report:?} leaks an identity number"
                );
            }
        }
        assert!(!text.contains("SA0000"), "{report:?} leaks an IBAN");
    }
    let headcount = reports::headcount::get(&module, &owner, &ReportFilter::default())
        .await
        .unwrap();
    assert_eq!(
        headcount.total,
        i64::try_from(people::demo::DEMO_EMPLOYEES).unwrap()
    );
    // 3 in 4 demo employees are Saudi.
    assert_eq!(headcount.saudi_count, 30);
    assert_eq!(headcount.saudi_share_bp, 7_500);
}

// --- T-0168: the salary handover sheet ---------------------------------------------------------

/// Sends the company's calculated run for approval and approves it, as the decision job would.
async fn approve(db: &TestDb, company: &Company) -> Payroll {
    // The approver of a payroll run.
    member_with_role(
        db.migrator(),
        db.app_user(),
        company.tenant,
        DefaultRole::Owner,
    )
    .await;
    let payroll = Payroll::new(
        db.app_user().clone(),
        Arc::new(SystemClock),
        Arc::new(attendance::NoAbsences),
        None,
    );
    payroll::runs::review(&payroll, &caller(&company.hr), &meta(), company.run)
        .await
        .unwrap();
    let mut tx = db.app_user().begin_tenant(&company.tenant).await.unwrap();
    sqlx::query("UPDATE payroll_runs SET status = 'APPROVED', approved_at = now() WHERE id = $1")
        .bind(company.run)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    payroll
}

fn everyone(run: Uuid) -> HandoverInput {
    HandoverInput {
        run_id: run,
        org_unit_id: None,
        employee_ids: None,
        language: None,
        layout: None,
    }
}

/// (field, code) of the first detail.
fn refusal(result: Result<ReportFile, kernel::AppError>) -> (ErrorCode, String, String) {
    let error = result.unwrap_err();
    let detail = error.details.first().cloned();
    let (field, code) = detail.map_or_else(Default::default, |d| (d.field, d.code));
    (error.code, field, code)
}

#[tokio::test]
async fn the_handover_sheet_follows_the_run() {
    let db = TestDb::create().await;
    let c = company(&db).await;
    let module = reports_module(&db);
    let hr = caller(&c.hr);
    let all = everyone(c.run);

    // Calculated only: no sheet at all.
    for result in [
        reports::handover::pdf(&module, &hr, &meta(), &all).await,
        reports::handover::xlsx(&module, &hr, &meta(), &all).await,
    ] {
        let (kind, field, code) = refusal(result);
        assert_eq!(kind, ErrorCode::Conflict);
        assert_eq!(
            (field.as_str(), code.as_str()),
            ("status", "RUN_NOT_APPROVED")
        );
    }
    assert_eq!(export_count(&db, &c.tenant).await, 0);

    // Approved: a review copy without a place to sign.
    let payroll = approve(&db, &c).await;
    let pdf = reports::handover::pdf(&module, &hr, &meta(), &all)
        .await
        .unwrap();
    assert!(pdf.bytes.starts_with(b"%PDF-"));
    assert!(pdf.file_name.starts_with("salary-handover-2026-11-PR-"));
    assert!(pdf.file_name.ends_with("-review.pdf"));
    let review = reports::handover::xlsx(&module, &hr, &meta(), &all)
        .await
        .unwrap();
    let text = workbook_text(&review);
    assert!(text.contains("نسخة للمراجعة"));
    assert!(!text.contains(">التوقيع<"));

    // Locked: the sheet to sign, with the same people and the run's own net.
    payroll::runs::lock(&payroll, &hr, &meta(), c.run)
        .await
        .unwrap();
    let sheet = reports::handover::xlsx(&module, &hr, &meta(), &all)
        .await
        .unwrap();
    let text = workbook_text(&sheet);
    assert!(text.contains(">التوقيع<"));
    assert!(!text.contains("نسخة للمراجعة"));
    assert!(!sheet.file_name.contains("review"));
    assert!(text.contains("منشأة تجريبية") && text.contains("موظف تجريبي"));
    // A department that starts with '=' stays text: no formula in the file.
    assert!(text.contains("=المبيعات") && !text.contains("<f>"));
    let mut tx = db.app_user().begin_tenant(&c.tenant).await.unwrap();
    let (net, payslips): (i64, i64) = sqlx::query_as(
        "SELECT r.net_total, (SELECT count(*) FROM payroll_payslips p WHERE p.run_id = r.id) \
         FROM payroll_runs r WHERE r.id = $1",
    )
    .bind(c.run)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    drop(tx);
    assert_eq!(i64::try_from(sheet.row_count).unwrap(), payslips);
    let riyals = f64::from(i32::try_from(net).unwrap()) / 100.0;
    assert!(
        text.contains(&format!("<v>{riyals}</v>")),
        "the total is the run's net"
    );

    // One page for each person with an amount; FORMER has no contract, so nothing to hand over.
    let private = HandoverInput {
        layout: Some(HandoverLayout::PerEmployee),
        ..all.clone()
    };
    let papers = reports::handover::pdf(&module, &hr, &meta(), &private)
        .await
        .unwrap();
    assert!(papers.row_count >= 1 && papers.row_count < sheet.row_count);

    // Four files, four events: who, which run and how many; no name and no amount.
    assert_eq!(export_count(&db, &c.tenant).await, 4);
    let mut tx = db.app_user().begin_tenant(&c.tenant).await.unwrap();
    let events: Vec<(String, Option<Uuid>, String)> = sqlx::query_as(
        "SELECT entity_type, entity_id, after_data::text FROM audit_events \
         WHERE tenant_id = $1 AND action = 'reports.report.export'",
    )
    .bind(c.tenant.tenant_id.as_uuid())
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    for (entity_type, entity_id, after) in events {
        assert_eq!(entity_type, "payroll_run");
        assert_eq!(entity_id, Some(c.run));
        assert!(after.contains("PAYROLL_HANDOVER") && after.contains("row_count"));
        assert!(!after.contains("موظف") && !after.contains(&net.to_string()));
    }
}

#[tokio::test]
async fn the_handover_sheet_takes_a_department_or_chosen_people() {
    let db = TestDb::create().await;
    let c = company(&db).await;
    let other = company(&db).await;
    approve(&db, &c).await;
    approve(&db, &other).await;
    let module = reports_module(&db);
    let hr = caller(&c.hr);
    let m = meta();
    let chosen = |ids: Vec<Uuid>| HandoverInput {
        employee_ids: Some(ids),
        ..everyone(c.run)
    };

    let one = reports::handover::xlsx(&module, &hr, &m, &chosen(vec![c.staff, c.staff]))
        .await
        .unwrap();
    assert_eq!(one.row_count, 1, "the same person twice is one row");
    let everybody = reports::handover::xlsx(&module, &hr, &m, &everyone(c.run))
        .await
        .unwrap();
    let in_unit = |unit: Uuid| HandoverInput {
        org_unit_id: Some(unit),
        ..everyone(c.run)
    };
    // HQ holds SALES: everybody. SALES: without MGR.
    let hq = reports::handover::xlsx(&module, &hr, &m, &in_unit(c.hq))
        .await
        .unwrap();
    assert_eq!(hq.row_count, everybody.row_count);
    let sales = reports::handover::xlsx(&module, &hr, &m, &in_unit(c.sales))
        .await
        .unwrap();
    assert_eq!(sales.row_count, everybody.row_count - 1);

    for (input, field, code) in [
        (
            HandoverInput {
                org_unit_id: Some(c.hq),
                ..chosen(vec![c.staff])
            },
            "employee_ids",
            "NOT_WITH_ORG_UNIT",
        ),
        (chosen(Vec::new()), "employee_ids", "OUT_OF_RANGE"),
        // Somebody of another company, and nobody at all: one answer.
        (
            chosen(vec![c.staff, other.staff]),
            "employee_ids",
            "NOT_IN_RUN",
        ),
        (
            chosen(vec![c.staff, Uuid::now_v7()]),
            "employee_ids",
            "NOT_IN_RUN",
        ),
        (in_unit(other.hq), "org_unit_id", "NO_EMPLOYEES"),
    ] {
        let (kind, f, c) = refusal(reports::handover::pdf(&module, &hr, &m, &input).await);
        assert_eq!(kind, ErrorCode::ValidationFailed, "{code}");
        assert_eq!((f.as_str(), c.as_str()), (field, code));
    }

    // Another company's run does not exist here; a manager and an employee may not ask.
    let (kind, ..) = refusal(reports::handover::pdf(&module, &hr, &m, &everyone(other.run)).await);
    assert_eq!(kind, ErrorCode::NotFound);
    for who in [&c.manager, &c.staff_member] {
        let who = caller(who);
        let (kind, ..) = refusal(reports::handover::pdf(&module, &who, &m, &everyone(c.run)).await);
        assert_eq!(kind, ErrorCode::Forbidden);
    }
    assert_eq!(export_count(&db, &other.tenant).await, 0);
}

/// T-0195: the file of a run that can still change says so on every sheet of figures, as the screen.
#[tokio::test]
async fn the_payroll_file_says_how_final_its_figures_are() {
    let db = TestDb::create().await;
    let c = company(&db).await;
    let module = reports_module(&db);
    let hr = caller(&c.hr);
    let filter = filter_for(ReportCode::Payroll, &c);
    let file = || export(&module, &hr, ReportCode::Payroll, &filter);
    let warning = "هذا المسير لم يُعتمد بعد، والأرقام قد تتغير.";

    let open = file().await.unwrap();
    assert_eq!(info(&open, "حالة المسير").as_deref(), Some("محسوب"));
    assert_eq!(info(&open, "تنبيه").as_deref(), Some(warning));
    // Every sheet of figures: summary, components, departments, employees.
    for sheet in 2..=5 {
        let first = column_values(&open, sheet, 'A');
        assert_eq!(first[0], (1, "حالة المسير: محسوب".to_owned()), "{sheet}");
        assert_eq!(first[1], (2, warning.to_owned()), "{sheet}");
    }

    let payroll = approve(&db, &c).await;
    let approved = file().await.unwrap();
    for sheet in 2..=5 {
        let first = column_values(&approved, sheet, 'A');
        assert_eq!(first[0], (1, "حالة المسير: معتمد".to_owned()), "{sheet}");
    }
    assert!(!workbook_text(&approved).contains(warning));

    payroll::runs::lock(&payroll, &hr, &meta(), c.run)
        .await
        .unwrap();
    let locked = file().await.unwrap();
    assert_eq!(info(&locked, "حالة المسير").as_deref(), Some("مقفل"));
    assert!(!workbook_text(&locked).contains(warning));
    db.drop_database().await;
}

/// T-0195: the end-of-service file warns as the screen does; no file shows a raw code; the files
/// use the words of the screens.
#[tokio::test]
async fn the_files_warn_and_speak_as_the_screens() {
    let db = TestDb::create().await;
    let c = company(&db).await;
    let module = reports_module(&db);
    let hr = caller(&c.hr);

    let none = ReportFilter::default();
    let report = reports::eos::get(&module, &hr, &none).await.unwrap();
    assert!(report.rules_need_verification, "the seeded rules");
    let eos = export(&module, &hr, ReportCode::EosLiability, &none)
        .await
        .unwrap();
    let (_, above) = column_values(&eos, 2, 'A').remove(0);
    assert!(above.contains("بانتظار التحقق القانوني") && above.contains("للتقدير فقط"));
    assert!(above.contains(&report.rules_effective_from.to_string()));
    assert_eq!(info(&eos, "تنبيه"), Some(above));

    for report in ReportCode::ALL {
        let file = export(&module, &hr, report, &filter_for(report, &c))
            .await
            .unwrap();
        let text = workbook_text(&file);
        for word in [
            "NO_CONTRACT",
            "NO_ANNUAL_LEAVE_TYPE",
            "late_15_no_impact",
            ">القسم<",
            ">قرض<",
            ">سلفة راتب<",
            ">التأمينات (حصة المنشأة)<",
            ">على المنشأة<",
        ] {
            assert!(!text.contains(word), "{report:?}: {word}");
        }
    }
    db.drop_database().await;
}

/// T-0195: no dates chosen: the information sheet says which ones were used. The audit event keeps
/// the filter as chosen.
#[tokio::test]
async fn the_information_sheet_names_the_period_really_used() {
    let db = TestDb::create().await;
    let c = company(&db).await;
    let module = reports_module(&db);
    let hr = caller(&c.hr);
    let none = ReportFilter::default();
    let today = serial(CivilDate::from_naive(module.today()));

    let headcount = reports::headcount::get(&module, &hr, &none).await.unwrap();
    let leave = reports::leave::get(&module, &hr, &none).await.unwrap();
    let attendance = reports::attendance::get(&module, &hr, &none).await.unwrap();
    let discipline = reports::discipline::get(&module, &hr, &none).await.unwrap();
    for (report, period, as_of) in [
        (
            ReportCode::Headcount,
            Some((headcount.from, headcount.to)),
            true,
        ),
        (ReportCode::Leave, Some((leave.from, leave.to)), true),
        (
            ReportCode::Attendance,
            Some((attendance.from, attendance.to)),
            false,
        ),
        (
            ReportCode::Discipline,
            Some((discipline.from, discipline.to)),
            false,
        ),
        (ReportCode::EosLiability, None, true),
        (ReportCode::Loans, None, true),
        (ReportCode::ExpiringDocuments, None, true),
    ] {
        let file = export(&module, &hr, report, &none).await.unwrap();
        assert_eq!(
            info(&file, "من تاريخ"),
            period.map(|(from, _)| serial(from)),
            "{report:?}"
        );
        assert_eq!(
            info(&file, "إلى تاريخ"),
            period.map(|(_, to)| serial(to)),
            "{report:?}"
        );
        assert_eq!(
            info(&file, "في تاريخ"),
            as_of.then(|| today.clone()),
            "{report:?}"
        );
        let window = (report == ReportCode::ExpiringDocuments).then(|| "90".to_owned());
        assert_eq!(info(&file, "خلال (أيام)"), window, "{report:?}");
    }

    let mut tx = db.app_user().begin_tenant(&c.tenant).await.unwrap();
    let chosen: Vec<serde_json::Value> = sqlx::query_scalar(
        "SELECT after_data->'filters' FROM audit_events WHERE tenant_id = $1 \
         AND action = 'reports.report.export'",
    )
    .bind(c.tenant.tenant_id.as_uuid())
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(chosen.len(), 7);
    assert!(chosen.iter().all(|filter| *filter == serde_json::json!({})));
    db.drop_database().await;
}

#[tokio::test]
async fn the_payroll_report_names_its_components() {
    let db = TestDb::create().await;
    let c = company(&db).await;
    let module = reports_module(&db);
    let hr = caller(&c.hr);
    let filter = filter_for(ReportCode::Payroll, &c);
    let report = reports::payroll::get(&module, &hr, &filter).await.unwrap();
    for total in &report.by_component {
        assert!(!total.name_ar.is_empty() && !total.name_en.is_empty());
        assert_ne!(total.name_ar, total.code, "{}", total.code);
    }
    let file = export(&module, &hr, ReportCode::Payroll, &filter)
        .await
        .unwrap();
    let text = workbook_text(&file);
    assert!(text.contains("منشأة تجريبية") && text.contains("الخصومات"));
    for code in [">BASIC<", ">HOUSING<", ">GOSI_EMPLOYEE<", ">DEDUCTION<"] {
        assert!(!text.contains(code), "{code} is a raw code");
    }
}

/// T-0291 S-B: the file of the employees and their social insurance has the rows of the list with the same filter, and says who took it.
#[tokio::test]
async fn the_insurance_list_downloads_its_rows_and_is_audited() {
    use payroll::insurance_people::{self, InsuranceFilter, NationalityGroup};
    let db = TestDb::create().await;
    let c = company(&db).await;
    let payroll = Payroll::new(
        db.app_user().clone(),
        Arc::new(SystemClock),
        Arc::new(attendance::NoAbsences),
        None,
    );
    let (hr, meta) = (caller(&c.hr), meta());
    let all = InsuranceFilter::default();
    let page = kernel::PageRequest::new(None, None).unwrap();
    let list = insurance_people::list(&payroll, &hr, &meta, &all, &page)
        .await
        .unwrap();
    let file = reports::insurance_people::export(&payroll, &hr, &meta, &all)
        .await
        .unwrap();
    assert_eq!(file.row_count, list.items.len());
    let values = |col| -> Vec<String> {
        let rows = column_values(&file, 1, col).into_iter();
        rows.skip(1).map(|(_, value)| value).collect()
    };
    assert_eq!(values('A'), ["FORMER", "MGR", "STAFF"]);
    assert_eq!(values('F'), ["2026-11", "2026-11", "2026-11"]);
    assert_eq!(values('G'), ["السعودية", "السعودية", "مصر"]);
    // The case is a word about Saudis only.
    assert_eq!(values('J'), ["غير محددة في ملفه", "غير محددة في ملفه"]);
    // FORMER has no contract, so no wage and no share; the employer alone pays for a foreigner.
    assert_eq!(values('N'), ["12500", "12500"]);
    assert_eq!(values('S'), ["1218.75", "0"]);
    assert_eq!(values('T'), ["1468.75", "250"]);
    let text = workbook_text(&file);
    assert!(text.contains("بلا عقد") && text.contains("منشأة تجريبية"));
    assert!(text.contains("نظام التأمينات الاجتماعية القديم") && text.contains("المشكلات"));
    assert!(text.contains("بيانات الموظف اليوم") && !text.contains("قسيمة المسير"));
    for code in ["SAUDI_LEGACY", "NO_CONTRACT", "ASSUMED"] {
        assert!(!text.contains(code), "{code} is a raw code");
    }

    let foreigners = InsuranceFilter {
        nationality_group: Some(NationalityGroup::Other),
        q: Some("STAFF".into()),
        ..InsuranceFilter::default()
    };
    let file = reports::insurance_people::export(&payroll, &hr, &meta, &foreigners)
        .await
        .unwrap();
    assert_eq!(file.row_count, 1);
    let refused =
        reports::insurance_people::export(&payroll, &caller(&c.manager), &meta, &all).await;
    assert_eq!(refused.unwrap_err().code, ErrorCode::Forbidden);

    let mut tx = db.app_user().begin_tenant(&c.tenant).await.unwrap();
    let audited: Vec<serde_json::Value> = sqlx::query_scalar(
        "SELECT after_data FROM audit_events WHERE tenant_id = $1 AND action = $2 ORDER BY occurred_at",
    )
    .bind(c.tenant.tenant_id.as_uuid())
    .bind(insurance_people::PEOPLE_EXPORTED.code())
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let told: Vec<_> = audited
        .iter()
        .map(|event| (event["row_count"].as_i64(), event["searched"].as_bool()))
        .collect();
    assert_eq!(told, [(Some(3), Some(false)), (Some(1), Some(true))]);
    assert!(
        !audited[1].to_string().contains("STAFF"),
        "the searched text stays out"
    );
    db.drop_database().await;
}

/// T-0210: the download of the employee list holds exactly the people and the columns of the screen.
#[tokio::test]
async fn the_employee_list_downloads_the_filtered_people_and_the_chosen_columns() {
    use people::employees::{EmployeeFilter, EmployeeStatus, EmployeeSummary};
    use reports::employee_list::{self, EmployeeColumn, parse_columns};

    let db = TestDb::create().await;
    let c = company(&db).await;
    let module = reports_module(&db);
    let mut tx = db.app_user().begin_tenant(&c.tenant).await.unwrap();
    let t = *c.tenant.tenant_id.as_uuid();
    let location: Uuid = sqlx::query_scalar(
        "INSERT INTO work_locations (tenant_id, name_ar, name_en) VALUES ($1, 'الفرع', 'Branch') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query("UPDATE employees SET work_location_id = $2 WHERE tenant_id = $1 AND id = $3")
        .bind(t)
        .bind(location)
        .bind(c.staff)
        .execute(&mut *tx)
        .await
        .unwrap();
    // A renewed contract: only the latest one counts for the filter and the column.
    sqlx::query(
        "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, end_date, weekly_hours, \
         basic_salary) VALUES ($1, $2, 'FIXED', DATE '2026-01-01', DATE '2027-03-31', 48, 900000)",
    )
    .bind(t)
    .bind(c.staff)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let who = caller(&c.hr);
    let ctx = people::Ctx {
        database: db.app_user(),
        keyring: None,
        caller: &who,
    };
    let page = kernel::PageRequest::new(None, None).unwrap();
    let codes = |people: &[EmployeeSummary]| -> Vec<String> {
        people.iter().map(|p| p.employee_code.clone()).collect()
    };
    let all = people::employees::list(&ctx, &EmployeeFilter::default(), &page)
        .await
        .unwrap()
        .items;
    let staff = all.iter().find(|p| p.id == c.staff).unwrap();
    assert_eq!(staff.manager_name_en.as_deref(), Some("Synthetic Employee"));
    assert_eq!(staff.work_location_name_en.as_deref(), Some("Branch"));
    assert_eq!(staff.contract_end_date, Some(date(2027, 3, 31)));
    let former = all.iter().find(|p| p.employee_code == "FORMER").unwrap();
    assert_eq!(
        (&former.manager_name_ar, former.contract_type),
        (&None, None)
    );

    // Every filter finds the same people on the screen and in the file.
    let columns = parse_columns(Some("CONTRACT_END,EMPLOYEE_CODE,MANAGER")).unwrap();
    let filters = [
        (
            EmployeeFilter {
                manager_id: staff.manager_id,
                ..Default::default()
            },
            vec!["STAFF"],
        ),
        (
            EmployeeFilter {
                work_location_id: Some(location),
                ..Default::default()
            },
            vec!["STAFF"],
        ),
        (
            EmployeeFilter {
                nationality: Some("SAU".into()),
                status: Some(EmployeeStatus::Active),
                ..Default::default()
            },
            vec!["MGR", "NEWBIE"],
        ),
        (
            EmployeeFilter {
                contract_end_from: Some(date(2027, 3, 31)),
                contract_end_to: Some(date(2027, 3, 31)),
                ..Default::default()
            },
            vec!["STAFF"],
        ),
        (
            EmployeeFilter {
                position_id: Some(Uuid::now_v7()),
                ..Default::default()
            },
            vec![],
        ),
    ];
    for (filter, expected) in &filters {
        let shown = people::employees::list(&ctx, filter, &page).await.unwrap();
        assert_eq!(codes(&shown.items), *expected);
        let file = employee_list::export(&module, &ctx, &meta(), filter, &columns)
            .await
            .unwrap();
        assert_eq!(file.row_count, expected.len());
        let written: Vec<String> = column_values(&file, 2, 'B')
            .into_iter()
            .skip(1)
            .map(|(_, code)| code)
            .collect();
        assert_eq!(written, *expected);
    }

    // The chosen order, real dates, and nothing beside the chosen columns.
    let file = employee_list::export(&module, &ctx, &meta(), &filters[0].0, &columns)
        .await
        .unwrap();
    let contract_end = column_values(&file, 2, 'A');
    assert_eq!(contract_end[0].1, "نهاية العقد");
    assert_eq!(contract_end[1].1, serial(date(2027, 3, 31)));
    assert!(column_values(&file, 2, 'D').is_empty());
    assert_eq!(info(&file, "عدد الموظفين").as_deref(), Some("1"));
    let every = employee_list::export(
        &module,
        &ctx,
        &meta(),
        &EmployeeFilter::default(),
        EmployeeColumn::ALL,
    )
    .await
    .unwrap();
    assert_eq!(every.row_count, 4);
    for col in 'A'..='P' {
        let values = column_values(&every, 2, col);
        assert!(
            values.iter().all(|(_, v)| v != "9000" && v != "900000"),
            "pay in column {col}"
        );
    }

    // Dates the wrong way round are refused, and so is a reader without the right to the list.
    let reversed = EmployeeFilter {
        contract_end_from: Some(date(2027, 2, 1)),
        contract_end_to: Some(date(2027, 1, 1)),
        ..Default::default()
    };
    let (code, field, detail) =
        refusal(employee_list::export(&module, &ctx, &meta(), &reversed, &columns).await);
    assert_eq!(
        (code, field.as_str(), detail.as_str()),
        (ErrorCode::ValidationFailed, "contract_end_from", "AFTER_TO")
    );
    let manager = caller(&c.manager);
    let narrow = people::Ctx {
        caller: &manager,
        ..ctx
    };
    let refused = employee_list::export(
        &module,
        &narrow,
        &meta(),
        &EmployeeFilter::default(),
        &columns,
    )
    .await
    .unwrap_err();
    assert_eq!(refused.code, ErrorCode::Forbidden);

    // Every file is in the audit log, the refused ones are not.
    assert_eq!(export_count(&db, &c.tenant).await, 7);

    // Another company finds nobody with this company's ids.
    let other = company(&db).await;
    let other_hr = caller(&other.hr);
    let elsewhere = people::Ctx {
        caller: &other_hr,
        ..ctx
    };
    let empty = employee_list::export(&module, &elsewhere, &meta(), &filters[1].0, &columns)
        .await
        .unwrap();
    assert_eq!(empty.row_count, 0);
}

/// T-0210: the printed summary follows the reader's rights and is audited; opening private data is
/// audited as on the screen.
#[tokio::test]
async fn a_printed_summary_needs_the_right_to_every_part_and_is_audited() {
    use access::{AccessControl, Grants, GrantsFuture, Permission};
    use reports::person_summary::{self, PersonSummaryInput, SummaryPart};

    /// The right to the file, without the one to private data.
    struct FileOnly;
    impl AccessControl for FileOnly {
        fn grants<'a>(
            &'a self,
            _tx: &'a mut db::TenantTx,
            _principal: &'a Principal,
            permission: Permission,
        ) -> GrantsFuture<'a> {
            let allowed = permission == people::EMPLOYEE_READ;
            Box::pin(async move {
                Ok(if allowed {
                    Grants::new([DataScope::All])
                } else {
                    Grants::none()
                })
            })
        }
    }

    let db = TestDb::create().await;
    let c = company(&db).await;
    let module = reports_module(&db);
    let keyring = secrets::Keyring::new(Arc::new(secrets::LocalKek::for_tests(7)));
    let hr = caller(&c.hr);
    let ctx = people::Ctx {
        database: db.app_user(),
        keyring: Some(&keyring),
        caller: &hr,
    };
    let choose = |parts: &[SummaryPart]| PersonSummaryInput {
        parts: parts.to_vec(),
        language: None,
    };
    let all = [
        SummaryPart::Personal,
        SummaryPart::IdentityNumbers,
        SummaryPart::Job,
        SummaryPart::Contact,
        SummaryPart::Contract,
        SummaryPart::Pay,
        SummaryPart::Documents,
        SummaryPart::Qualifications,
        SummaryPart::Home,
        SummaryPart::Emergency,
        SummaryPart::Dependants,
    ];
    let file = person_summary::pdf(&module, &ctx, &meta(), c.staff, &choose(&all))
        .await
        .unwrap();
    assert!(file.bytes.starts_with(b"%PDF-"));
    assert_eq!(file.file_name, "employee-STAFF.pdf");

    // Without the right to private data: the open parts print, one private part refuses the paper.
    let narrow = Caller {
        principal: c.hr,
        access: &FileOnly,
    };
    let narrow = people::Ctx {
        caller: &narrow,
        ..ctx
    };
    let open = choose(&[SummaryPart::Job, SummaryPart::Contract]);
    person_summary::pdf(&module, &narrow, &meta(), c.staff, &open)
        .await
        .unwrap();
    let private = choose(&[SummaryPart::Job, SummaryPart::Home]);
    let refused = person_summary::pdf(&module, &narrow, &meta(), c.staff, &private)
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::Forbidden);
    let manager = caller(&c.manager);
    let reader = people::Ctx {
        caller: &manager,
        ..ctx
    };
    let refused = person_summary::pdf(&module, &reader, &meta(), c.staff, &open)
        .await
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::Forbidden);
    let unknown = person_summary::pdf(&module, &ctx, &meta(), Uuid::now_v7(), &open)
        .await
        .unwrap_err();
    assert_eq!(unknown.code, ErrorCode::NotFound);

    let mut tx = db.app_user().begin_tenant(&c.tenant).await.unwrap();
    let log: Vec<(String, String)> = sqlx::query_as(
        "SELECT action, after_data::text FROM audit_events WHERE tenant_id = $1 AND entity_id = $2 \
         AND action IN ('people.employee.print', 'people.personal.view') ORDER BY occurred_at, id",
    )
    .bind(c.tenant.tenant_id.as_uuid())
    .bind(c.staff)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let views = log.iter().filter(|(a, _)| a == "people.personal.view");
    assert_eq!(views.count(), 3);
    let prints: Vec<&String> = log
        .iter()
        .filter(|(a, _)| a == "people.employee.print")
        .map(|(_, after)| after)
        .collect();
    assert_eq!(prints.len(), 2);
    assert!(prints[0].contains("DEPENDANTS") && prints[0].contains("PAY"));
    assert!(prints[1].contains("JOB") && !prints[1].contains("HOME"));
}

/// T-0247 B8 + B9: a manager outside the circle of a private leave type gets no row of it in the leave report, one
/// folded `private` total, and a workbook without its name; the attendance workbook names no leave type. HR, with
/// `leave.paper.open` company-wide, gets the rows and the totals with the type.
#[tokio::test]
async fn private_leave_types_stay_out_of_the_managers_reports() {
    let db = TestDb::create().await;
    let c = company(&db).await;
    let module = reports_module(&db);
    let leave_module = leave::Leave::new(db.app_user().clone(), Arc::new(SystemClock));
    let hr = caller(&c.hr);
    let types = leave::types::list(&leave_module, &hr).await.unwrap().items;
    let annual = types.iter().find(|t| t.code == "annual").unwrap().clone();
    let iddah_name = types
        .iter()
        .find(|t| t.code == "iddah")
        .unwrap()
        .name_ar
        .clone();
    // Annual leave made private by the company: a private type with a balance.
    leave::types::create_version(
        &leave_module,
        &hr,
        &meta(),
        "annual",
        &leave::types::LeaveTypeVersionInput {
            half_day_allowed: None,
            request_max_past_days: None,
            request_max_future_days: None,
            effective_from: CivilDate::from_naive(
                module.today().checked_add_days(Days::new(1)).unwrap(),
            ),
            name_ar: annual.name_ar.clone(),
            name_en: annual.name_en.clone(),
            enabled: annual.enabled,
            balance_rule: annual.balance_rule,
            day_count: annual.day_count,
            annual_days: annual.annual_days,
            annual_days_after: annual.annual_days_after,
            threshold_years: annual.threshold_years,
            pay_tiers: annual.pay_tiers.clone(),
            pay_bp: annual.pay_bp,
            min_days: annual.min_days,
            max_days: annual.max_days,
            once_per_employment: annual.once_per_employment,
            min_service_days: annual.min_service_days,
            gender: annual.gender.clone(),
            paper_after_days: None,
            event_rule: None,
            event_window_days: None,
            self_service: None,
            private: Some(true),
            min_notice_days: None,
            law_ref: None,
            max_days_per_year: None,
            audience: None,
        },
    )
    .await
    .unwrap();
    // An approved Iddah of STAFF in November (the attendance report's month).
    let mut tx = db.app_user().begin_tenant(&c.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO leave_requests (tenant_id, employee_id, leave_type_id, leave_type_code, start_date, end_date, \
           days, pay_breakdown, status, decided_at) \
         SELECT $1, $2, id, code, DATE '2026-11-10', DATE '2026-11-12', 3, '[]', 'APPROVED', now() \
         FROM leave_types WHERE tenant_id = $1 AND code = 'iddah' ORDER BY effective_from DESC LIMIT 1",
    )
    .bind(c.tenant.tenant_id.as_uuid())
    .bind(c.staff)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let manager = caller(&c.manager);
    let seen = reports::leave::get(&module, &manager, &ReportFilter::default())
        .await
        .unwrap();
    assert!(!seen.items.is_empty(), "his team's other balances stay");
    assert!(seen.items.iter().all(|row| row.leave_type_code != "annual"));
    let totals: Vec<&str> = seen
        .by_type
        .iter()
        .map(|t| t.leave_type_code.as_str())
        .collect();
    assert!(
        totals.contains(&"private") && !totals.contains(&"annual"),
        "{totals:?}"
    );
    let folded = seen
        .by_type
        .iter()
        .find(|t| t.leave_type_code == "private")
        .unwrap();
    assert_eq!(
        (folded.name_ar.as_str(), folded.employee_count),
        ("إجازة", 1)
    );
    let file = export(
        &module,
        &manager,
        ReportCode::Leave,
        &ReportFilter::default(),
    )
    .await
    .unwrap();
    assert!(!workbook_text(&file).contains(&annual.name_ar));

    let full = reports::leave::get(&module, &hr, &ReportFilter::default())
        .await
        .unwrap();
    assert!(full.items.iter().any(|row| row.leave_type_code == "annual"));
    assert!(full.by_type.iter().any(|t| t.leave_type_code == "annual"));
    assert!(full.by_type.iter().all(|t| t.leave_type_code != "private"));

    // B8: the attendance workbook counts the leave days and names no type.
    for who in [&manager, &hr] {
        let file = export(
            &module,
            who,
            ReportCode::Attendance,
            &filter_for(ReportCode::Attendance, &c),
        )
        .await
        .unwrap();
        let text = workbook_text(&file);
        for word in ["iddah", "dialysis", "private", iddah_name.as_str()] {
            assert!(!text.contains(word), "{word}");
        }
    }
}

/// q1010-6: a formula keeps no dates, so the liability of a past day says that it reads those of today.
#[tokio::test]
async fn the_liability_of_a_past_day_says_it_reads_the_formulas_of_today() {
    let db = TestDb::create().await;
    let c = company(&db).await;
    let module = reports_module(&db);
    let hr = caller(&c.hr);
    let today = reports::eos::get(&module, &hr, &ReportFilter::default())
        .await
        .unwrap()
        .as_of;
    let yesterday = CivilDate::from_naive(today.as_naive().pred_opt().unwrap());
    let said = async |as_of: CivilDate| {
        let filter = ReportFilter {
            as_of: Some(as_of),
            ..ReportFilter::default()
        };
        let report = reports::eos::get(&module, &hr, &filter).await.unwrap();
        report.formulas_of_today
    };
    assert!(!said(yesterday).await, "the company has no formula");
    let mut tx = db.app_user().begin_tenant(&c.tenant).await.unwrap();
    sqlx::query(
        "INSERT INTO payroll_item_settings (tenant_id, item_kind, item_code, calculation, formula) \
         VALUES ($1, 'ALLOWANCE', 'HOUSING', 'FORMULA', '[{\"type\": \"VARIABLE\", \"key\": \"FIXED_AMOUNT\"}]')",
    )
    .bind(c.tenant.tenant_id.as_uuid())
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert!(said(yesterday).await);
    assert!(!said(today).await);
    db.drop_database().await;
}
