//! T-0123 HR letters against a real PostgreSQL (TestDb), end to end: templates seeded and edited,
//! an employee requests a salary certificate → approvals → worker job → ISSUED with a stored PDF
//! and verification hash; validation and scope; a rejected NOC; download and revoke; the public
//! check through the `letters_verify` door (valid / revoked / unknown / malformed, no tenant);
//! database-level freezing; tenant isolation. A letter that prints pay opens only for the employee
//! and readers with the pay right (issue 2026-12-21_1700). Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member, member_with_role, tenant_with_roles};
use access::{Caller, DataScope, DefaultRole, PermissionDef, Principal, Registry, RoleAccess};
use approvals::Approvals;
use approvals::requests::{Decision, DecisionInput, RequestStatus};
use audit::RequestMeta;
use chrono::{TimeZone, Utc};
use db::testing::TestDb;
use jobs::{Registry as JobRegistry, Retry, Worker, WorkerConfig};
use kernel::{ErrorCode, FakeClock, PageRequest, TenantContext};
use letters::letters::{LetterFilter, LetterInput, LetterStatus};
use letters::render::{code_hash, normalize_code};
use letters::templates::LetterTemplateInput;
use letters::{Language, LetterType, Letters};
use uuid::Uuid;

static ACCESS: RoleAccess = RoleAccess;
/// The pay right as payroll declares it (payroll is above this crate's tests' dependencies).
const PAY_RIGHT: &[PermissionDef] = &[PermissionDef {
    permission: approvals::money::PAYROLL_READ,
    description: "View payroll runs, payslips, comparisons, pay components and GOSI rates",
    roles: &[DefaultRole::HrAdmin, DefaultRole::HrOfficer],
}];
const REGISTRY: Registry = Registry::new(&[
    access::PERMISSIONS,
    tenancy::PERMISSIONS,
    approvals::PERMISSIONS,
    people::PERMISSIONS,
    letters::PERMISSIONS,
    PAY_RIGHT,
]);
const WEB_ORIGIN: &str = "https://app.example.test";

struct World {
    db: TestDb,
    tenant: TenantContext,
    letters: Letters,
    owner: Principal,
    hr: Principal,
    officer: Principal,
    staff: Principal,
    /// With a contract, linked to `staff`.
    senior: Uuid,
    /// No contract.
    junior: Uuid,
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

async fn world() -> World {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let owner = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::Owner).await;
    let hr = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
    let officer =
        member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrOfficer).await;
    let staff = member(
        db.migrator(),
        db.app_user(),
        tenant,
        &[("employee", DataScope::OwnSelf)],
    )
    .await;
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let t = *tenant.tenant_id.as_uuid();
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة تجريبية', 'Synthetic Co') \
         RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let position: Uuid = sqlx::query_scalar(
        "INSERT INTO positions (tenant_id, title_ar, title_en) VALUES ($1, 'محاسب', 'Accountant') RETURNING id",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let employee = |code: &'static str, gender: &'static str| {
        sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
             family_name_en, nationality, gender, hire_date, legal_entity_id, position_id) \
             VALUES ($1, $2, 'موظف', 'تجريبي', 'Synthetic', 'Employee', 'SAU', $3, DATE '2021-03-01', $4, $5) \
             RETURNING id",
        )
        .bind(t)
        .bind(code)
        .bind(gender)
        .bind(entity)
        .bind(position)
    };
    let senior = employee("LTR01", "FEMALE")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let junior = employee("LTR02", "MALE").fetch_one(&mut *tx).await.unwrap();
    sqlx::query(
        "INSERT INTO contracts (tenant_id, employee_id, contract_type, start_date, weekly_hours, basic_salary, \
         housing_allowance, other_allowances) VALUES ($1, $2, 'INDEFINITE', DATE '2021-03-01', 40, 1000000, 250000, 50050)",
    )
    .bind(t)
    .bind(senior)
    .execute(&mut *tx)
    .await
    .unwrap();
    people::directory::seed_user_link(&mut tx, senior, staff.membership_id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let clock = Arc::new(FakeClock::new(
        Utc.with_ymd_and_hms(2026, 12, 12, 9, 0, 0).unwrap(),
    ));
    World {
        letters: Letters::new(db.app_user().clone(), clock),
        db,
        tenant,
        owner,
        hr,
        officer,
        staff,
        senior,
        junior,
    }
}

async fn drain(w: &World) {
    let mut registry = JobRegistry::new();
    registry
        .register_job(
            letters::decision::DECISION_JOB,
            letters::decision::DecisionHandler {
                web_origin: WEB_ORIGIN.to_owned(),
            },
            jobs::JobOptions::default(),
        )
        .unwrap();
    for event in [
        approvals::REQUEST_APPROVED,
        approvals::REQUEST_REJECTED,
        approvals::REQUEST_CANCELLED,
    ] {
        registry
            .subscribe(event, letters::decision::DECISION_JOB, Retry::UpTo(3))
            .unwrap();
    }
    let worker = Worker::new(
        w.db.app_worker().clone(),
        registry,
        WorkerConfig::new("letters-test"),
    )
    .unwrap();
    for _ in 0..30 {
        if worker.run_once().await.unwrap() == 0 {
            break;
        }
    }
}

/// Decides `request` until it leaves IN_APPROVAL, by whichever of `deciders` may decide the step.
async fn decide_all(
    engine: &Approvals,
    w: &World,
    request: Uuid,
    decision: Decision,
    deciders: &[&Principal],
) {
    for _ in 0..4 {
        let detail = approvals::requests::get(engine, &caller(&w.owner), request)
            .await
            .unwrap();
        if detail.request.status != RequestStatus::InApproval {
            return;
        }
        let mut decided = false;
        for principal in deciders {
            let result = approvals::requests::decide(
                engine,
                &caller(principal),
                &meta(),
                request,
                &DecisionInput {
                    decision,
                    activation: detail.request.activation,
                    comment: None,
                },
            )
            .await;
            if result.is_ok() {
                decided = true;
                break;
            }
        }
        assert!(decided, "nobody could decide the step");
    }
}

fn input(employee: Option<Uuid>, letter_type: LetterType, language: Language) -> LetterInput {
    LetterInput {
        employee_id: employee,
        letter_type,
        language,
        addressee: None,
        purpose: None,
    }
}

/// An ISSUED letter of `letter_type` for `employee`, written directly (no approval round).
async fn issued_letter(w: &World, employee: Uuid, letter_type: LetterType) -> Uuid {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let t = *w.tenant.tenant_id.as_uuid();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO hr_letters (tenant_id, employee_id, letter_type, language) \
         VALUES ($1, $2, $3, 'EN') RETURNING id",
    )
    .bind(t)
    .bind(employee)
    .bind(letter_type.db_value())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE hr_letters SET status = 'ISSUED', decided_at = now(), issued_at = now(), issued_on = DATE '2026-12-12', \
         pdf = '\\x255044462d'::bytea, pdf_sha256 = sha256('\\x255044462d'::bytea), verification_hash = $3 \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(t)
    .bind(id)
    .bind(code_hash(&normalize_code(&letters::render::new_code().unwrap()).unwrap()))
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

/// An ISSUED letter written directly with the hash of a KNOWN code (the real job's code is only
/// printed on the PDF), for the public-check cases.
async fn issued_with_code(w: &World, code: &str) -> Uuid {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let t = *w.tenant.tenant_id.as_uuid();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO hr_letters (tenant_id, employee_id, letter_type, language) \
         VALUES ($1, $2, 'EXPERIENCE', 'EN') RETURNING id",
    )
    .bind(t)
    .bind(w.senior)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE hr_letters SET status = 'ISSUED', decided_at = now(), issued_at = now(), issued_on = DATE '2026-12-12', \
         pdf = '\\x255044462d'::bytea, pdf_sha256 = sha256('\\x255044462d'::bytea), verification_hash = $3 \
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(t)
    .bind(id)
    .bind(code_hash(&normalize_code(code).unwrap()))
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

#[tokio::test]
async fn letters_end_to_end() {
    let w = world().await;
    let (owner, hr, officer, staff) = (
        caller(&w.owner),
        caller(&w.hr),
        caller(&w.officer),
        caller(&w.staff),
    );
    let engine = &w.letters.approvals;

    // --- templates: seeded on first use, HR reads, admin edits, unknown placeholders refused ----
    let list = letters::templates::list(&w.letters, &officer)
        .await
        .unwrap();
    assert_eq!(list.items.len(), 10);
    assert!(list.placeholders.iter().any(|p| p.key == "salary.total"));
    let error = letters::templates::list(&w.letters, &staff)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    let bad = LetterTemplateInput {
        title: "Experience".to_owned(),
        body: "Dear {{employee.nope}}".to_owned(),
        active: true,
    };
    let error = letters::templates::update(
        &w.letters,
        &hr,
        &meta(),
        LetterType::Experience,
        Language::En,
        &bad,
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::ValidationFailed);
    let good = LetterTemplateInput {
        title: "Experience Certificate".to_owned(),
        body: "{{employee.name}} worked for {{company.name}} since {{employee.hire_date}}."
            .to_owned(),
        active: true,
    };
    let error = letters::templates::update(
        &w.letters,
        &officer,
        &meta(),
        LetterType::Experience,
        Language::En,
        &good,
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    let updated = letters::templates::update(
        &w.letters,
        &hr,
        &meta(),
        LetterType::Experience,
        Language::En,
        &good,
    )
    .await
    .unwrap();
    assert_eq!(updated.body, good.body);
    // An inactive template cannot be requested.
    let inactive = LetterTemplateInput {
        active: false,
        ..good.clone()
    };
    letters::templates::update(
        &w.letters,
        &hr,
        &meta(),
        LetterType::Experience,
        Language::Ar,
        &inactive,
    )
    .await
    .unwrap();
    let error = letters::letters::request(
        &w.letters,
        &staff,
        &meta(),
        &input(None, LetterType::Experience, Language::Ar),
    )
    .await
    .unwrap_err();
    assert_eq!(error.details[0].code, "TEMPLATE_INACTIVE");

    // --- request: validation and scope ---------------------------------------------------------
    let error = letters::letters::request(
        &w.letters,
        &staff,
        &meta(),
        &input(None, LetterType::Embassy, Language::En),
    )
    .await
    .unwrap_err();
    assert_eq!(error.details[0].code, "REQUIRED");
    let error = letters::letters::request(
        &w.letters,
        &staff,
        &meta(),
        &input(Some(w.junior), LetterType::Experience, Language::En),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    let error = letters::letters::request(
        &w.letters,
        &hr,
        &meta(),
        &input(Some(w.junior), LetterType::SalaryCertificate, Language::Ar),
    )
    .await
    .unwrap_err();
    assert_eq!(error.details[0].code, "NO_CONTRACT");

    // --- salary certificate: request → approve → ISSUED with a PDF ------------------------------
    let mut salary = input(None, LetterType::SalaryCertificate, Language::Ar);
    salary.addressee = Some("بنك تجريبي".to_owned());
    let letter = letters::letters::request(&w.letters, &staff, &meta(), &salary)
        .await
        .unwrap();
    assert_eq!(letter.employee_id, w.senior);
    assert_eq!(letter.status, LetterStatus::Pending);
    assert!(letter.reference.starts_with("HR-"));
    let error = letters::letters::pdf(&w.letters, &staff, &meta(), letter.id)
        .await
        .unwrap_err();
    assert_eq!(error.details[0].code, "NOT_ISSUED");
    // The requester never decides; the HR administrator does.
    decide_all(
        engine,
        &w,
        letter.approval_request_id.unwrap(),
        Decision::Approve,
        &[&w.hr, &w.owner],
    )
    .await;
    drain(&w).await;
    let issued = letters::letters::get(&w.letters, &staff, letter.id)
        .await
        .unwrap();
    assert_eq!(issued.status, LetterStatus::Issued);
    assert_eq!(
        issued.issued_on.unwrap().as_naive(),
        approvals::saudi_date(Utc::now())
    );
    let pdf = letters::letters::pdf(&w.letters, &staff, &meta(), letter.id)
        .await
        .unwrap();
    assert!(pdf.bytes.starts_with(b"%PDF-"));
    assert_eq!(pdf.file_name, format!("{}.pdf", issued.reference));
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let (hash, template): (Vec<u8>, Option<Uuid>) = sqlx::query_as(
        "SELECT verification_hash, template_id FROM hr_letters WHERE tenant_id = $1 AND id = $2",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(letter.id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(hash.len(), 32);
    assert!(template.is_some());
    // DB freeze: an issued letter keeps its PDF; the request never changes.
    let frozen =
        sqlx::query("UPDATE hr_letters SET pdf = '\\x00'::bytea WHERE tenant_id = $1 AND id = $2")
            .bind(w.tenant.tenant_id.as_uuid())
            .bind(letter.id)
            .execute(&mut *tx)
            .await
            .unwrap_err();
    assert_eq!(
        frozen.as_database_error().unwrap().code().as_deref(),
        Some("23514")
    );
    tx.rollback().await.unwrap();
    // A second job run for the same event changes nothing (idempotent).
    drain(&w).await;

    // --- a rejected NOC ------------------------------------------------------------------------
    let mut noc = input(Some(w.senior), LetterType::Noc, Language::En);
    noc.purpose = Some("a driving course".to_owned());
    let noc = letters::letters::request(&w.letters, &officer, &meta(), &noc)
        .await
        .unwrap();
    // T-0194: the purpose stays on the letter, for those who may read it.
    let approval = noc.approval_request_id.unwrap();
    let asked = approvals::requests::get(engine, &hr, approval)
        .await
        .unwrap()
        .request;
    assert_eq!(
        asked.facts,
        serde_json::json!({"letter_type": "NOC", "language": "EN"})
    );
    assert_eq!(noc.purpose.as_deref(), Some("a driving course"));
    decide_all(
        engine,
        &w,
        noc.approval_request_id.unwrap(),
        Decision::Reject,
        &[&w.hr, &w.owner],
    )
    .await;
    drain(&w).await;
    let rejected = letters::letters::get(&w.letters, &hr, noc.id)
        .await
        .unwrap();
    assert_eq!(rejected.status, LetterStatus::Rejected);

    // --- lists and scope -----------------------------------------------------------------------
    let page = PageRequest::new(Some(50), None).unwrap();
    let own = letters::letters::list(
        &w.letters,
        &staff,
        LetterFilter {
            employee_id: Some(w.senior),
            status: None,
        },
        &page,
    )
    .await
    .unwrap();
    assert_eq!(own.items.len(), 2);
    let error = letters::letters::list(&w.letters, &staff, LetterFilter::default(), &page)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    let issued_only = letters::letters::list(
        &w.letters,
        &officer,
        LetterFilter {
            employee_id: None,
            status: Some(LetterStatus::Issued),
        },
        &page,
    )
    .await
    .unwrap();
    assert_eq!(issued_only.items.len(), 1);

    // --- the public check ----------------------------------------------------------------------
    let code = "ABCD-EFGH-JKMN-PQRS";
    let known = issued_with_code(&w, code).await;
    let answer = letters::verify::verify(w.db.app_user(), "abcd efgh jkmn pqrs")
        .await
        .unwrap();
    assert!(answer.valid);
    assert_eq!(answer.letter_type, Some(LetterType::Experience));
    assert_eq!(
        answer.issued_on.unwrap().as_naive(),
        chrono::NaiveDate::from_ymd_opt(2026, 12, 12).unwrap()
    );
    for unknown in ["ZZZZ-ZZZZ-ZZZZ-ZZZZ", "not a code", ""] {
        let answer = letters::verify::verify(w.db.app_user(), unknown)
            .await
            .unwrap();
        assert!(!answer.valid);
        assert_eq!(answer.letter_type, None);
        assert_eq!(answer.issued_on, None);
    }

    // --- revoke --------------------------------------------------------------------------------
    let error = letters::letters::revoke(&w.letters, &staff, &meta(), known)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    let error = letters::letters::revoke(&w.letters, &hr, &meta(), noc.id)
        .await
        .unwrap_err();
    assert_eq!(error.details[0].code, "NOT_ISSUED");
    let revoked = letters::letters::revoke(&w.letters, &hr, &meta(), known)
        .await
        .unwrap();
    assert_eq!(revoked.status, LetterStatus::Revoked);
    let answer = letters::verify::verify(w.db.app_user(), code)
        .await
        .unwrap();
    assert!(!answer.valid);
    assert_eq!(answer.letter_type, Some(LetterType::Experience));
    let error = letters::letters::pdf(&w.letters, &owner, &meta(), known)
        .await
        .unwrap_err();
    assert_eq!(error.details[0].code, "REVOKED");

    // --- the door: a runtime role sees nothing without a tenant, app_worker cannot call it ------
    let mut system = w.db.app_user().begin_without_tenant().await.unwrap();
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM hr_letters")
        .fetch_one(&mut *system)
        .await
        .unwrap();
    assert_eq!(rows, 0);
    system.rollback().await.unwrap();
    let mut worker = w.db.app_worker().begin_without_tenant().await.unwrap();
    let denied = sqlx::query("SELECT * FROM letters_verify(sha256('x'::bytea))")
        .execute(&mut *worker)
        .await
        .unwrap_err();
    assert_eq!(
        denied.as_database_error().unwrap().code().as_deref(),
        Some("42501")
    );
    worker.rollback().await.unwrap();

    // --- tenant isolation: another company sees none of it ---------------------------------------
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger =
        member_with_role(w.db.migrator(), w.db.app_user(), other, DefaultRole::Owner).await;
    let error = letters::letters::get(&w.letters, &caller(&stranger), letter.id)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    let error = letters::letters::revoke(&w.letters, &caller(&stranger), &meta(), letter.id)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);

    w.db.drop_database().await;
}

/// Issue 2026-12-21_1700: `letters.letter.read` with team scope does not open a letter that prints
/// the salary; the employee himself and holders of the pay right do. Hidden = 404 and left out of
/// lists. Every download is audited with the classes it prints.
#[tokio::test]
async fn salary_letters_open_only_for_the_employee_and_pay_readers() {
    let w = world().await;
    let boss = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        w.tenant,
        DefaultRole::Manager,
    )
    .await;
    // The manager's own employee row, and `senior` reports to it.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let t = *w.tenant.tenant_id.as_uuid();
    let boss_employee: Uuid = sqlx::query_scalar(
        "INSERT INTO employees (tenant_id, employee_code, first_name_ar, family_name_ar, first_name_en, \
         family_name_en, nationality, gender, hire_date, legal_entity_id, position_id) \
         SELECT tenant_id, 'LTR03', 'مدير', 'تجريبي', 'Synthetic', 'Manager', 'SAU', 'MALE', hire_date, \
         legal_entity_id, position_id FROM employees WHERE tenant_id = $1 AND id = $2 RETURNING id",
    )
    .bind(t)
    .bind(w.senior)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    people::directory::seed_user_link(&mut tx, boss_employee, boss.membership_id)
        .await
        .unwrap();
    sqlx::query("UPDATE employees SET manager_id = $3 WHERE tenant_id = $1 AND id = $2")
        .bind(t)
        .bind(w.senior)
        .bind(boss_employee)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let (manager, hr, officer, staff) = (
        caller(&boss),
        caller(&w.hr),
        caller(&w.officer),
        caller(&w.staff),
    );
    let experience = issued_letter(&w, w.senior, LetterType::Experience).await;
    let salary = issued_letter(&w, w.senior, LetterType::SalaryCertificate).await;
    let transfer = issued_letter(&w, w.senior, LetterType::SalaryTransfer).await;

    // The manager: the experience letter opens, the salary letters do not exist for him.
    letters::letters::get(&w.letters, &manager, experience)
        .await
        .unwrap();
    letters::letters::pdf(&w.letters, &manager, &meta(), experience)
        .await
        .unwrap();
    for hidden in [salary, transfer] {
        let error = letters::letters::get(&w.letters, &manager, hidden)
            .await
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::NotFound);
        let error = letters::letters::pdf(&w.letters, &manager, &meta(), hidden)
            .await
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::NotFound);
    }
    let senior_only = LetterFilter {
        employee_id: Some(w.senior),
        status: None,
    };
    let all = PageRequest::new(Some(50), None).unwrap();
    let seen = letters::letters::list(&w.letters, &manager, senior_only, &all)
        .await
        .unwrap();
    assert_eq!(
        seen.items.iter().map(|l| l.id).collect::<Vec<_>>(),
        vec![experience]
    );
    // One per page: the two newer hidden letters do not end the list early.
    let one = PageRequest::new(Some(1), None).unwrap();
    let first = letters::letters::list(&w.letters, &manager, senior_only, &one)
        .await
        .unwrap();
    assert_eq!(
        first.items.iter().map(|l| l.id).collect::<Vec<_>>(),
        vec![experience]
    );
    assert_eq!(first.page.next_cursor(), None);

    // The employee himself and HR with the pay right open them; HR lists all three.
    for reader in [&staff, &hr, &officer] {
        let pdf = letters::letters::pdf(&w.letters, reader, &meta(), salary)
            .await
            .unwrap();
        assert!(pdf.bytes.starts_with(b"%PDF-"));
        let listed = letters::letters::list(&w.letters, reader, senior_only, &all)
            .await
            .unwrap();
        assert_eq!(listed.items.len(), 3);
    }
    let paged = letters::letters::list(&w.letters, &hr, senior_only, &one)
        .await
        .unwrap();
    assert_eq!(paged.items[0].id, transfer);
    assert!(paged.page.next_cursor().is_some());

    // A template that adds the salary to the experience letter hides it from the manager too.
    let with_pay = LetterTemplateInput {
        title: "Experience Certificate".to_owned(),
        body: "{{employee.name}} earns {{salary.total}}.".to_owned(),
        active: true,
    };
    letters::templates::update(
        &w.letters,
        &hr,
        &meta(),
        LetterType::Experience,
        Language::En,
        &with_pay,
    )
    .await
    .unwrap();
    let error = letters::letters::pdf(&w.letters, &manager, &meta(), experience)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    let seen = letters::letters::list(&w.letters, &manager, senior_only, &all)
        .await
        .unwrap();
    assert!(seen.items.is_empty());

    // Audit: one download row per opened salary PDF, with the classes and no values.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let rows: Vec<serde_json::Value> = sqlx::query_scalar(
        "SELECT after_data FROM audit_events WHERE tenant_id = $1 AND action = 'letters.letter.download' \
         AND entity_id = $2",
    )
    .bind(t)
    .bind(salary)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(rows.len(), 3);
    for row in rows {
        assert_eq!(
            row,
            serde_json::json!({"employee_id": w.senior, "field_classes": ["PAY"]})
        );
    }

    // Another company: 404, never 403.
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger =
        member_with_role(w.db.migrator(), w.db.app_user(), other, DefaultRole::Owner).await;
    let error = letters::letters::pdf(&w.letters, &caller(&stranger), &meta(), salary)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);

    w.db.drop_database().await;
}
