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
    kind_input(employee, letter_type.db_value(), language, &[])
}

/// A request of the kind `code` with `answers` (key, text).
fn kind_input(
    employee: Option<Uuid>,
    code: &str,
    language: Language,
    answers: &[(&str, &str)],
) -> LetterInput {
    LetterInput {
        employee_id: employee,
        letter_type: code.to_owned(),
        language,
        addressee: None,
        purpose: None,
        answers: answers
            .iter()
            .map(|(key, text)| ((*key).to_owned(), (*text).to_owned()))
            .collect(),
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

fn training_kind(code: &str) -> letters::kinds::LetterKindInput {
    serde_json::from_value(serde_json::json!({
        "code": code,
        "name_ar": "خطاب تدريب",
        "name_en": "Training letter",
        "self_service": true,
        "needs_addressee": false,
        "needs_purpose": false,
        "answer_fields": [
            {"key": "course", "label_ar": "اسم الدورة", "label_en": "Course", "type": "TEXT", "required": true}
        ],
        "date_style": "BOTH",
        "templates": {
            "ar": {
                "title": "خطاب تدريب",
                "body": "يحضر {{employee.name}} ({{employee.job_title}}) دورة {{request.course}} بتاريخ {{letter.date.hijri}}."
            },
            "en": {
                "title": "Training letter",
                "body": "{{employee.name}} ({{employee.job_title}}) attends {{request.course}} on {{letter.date.gregorian}}.",
                "footer": "{{company.name}}"
            }
        }
    }))
    .unwrap()
}

fn wording(body: &str) -> letters::kinds::TemplateText {
    serde_json::from_value(serde_json::json!({"title": "Training letter", "body": body})).unwrap()
}

fn patch(value: serde_json::Value) -> letters::kinds::LetterKindPatch {
    serde_json::from_value(value).unwrap()
}

/// T-0176 S1: the five built-in kinds with version 1 of their wording; a company kind with its
/// questions and both wordings; every save is a new version and an old one never changes (also not
/// through the database); questions in use cannot be removed; the preview; rights; another company
/// sees nothing; the audit rows carry no text.
#[tokio::test]
async fn company_kinds_versions_and_preview() {
    use letters::catalog::PlaceholderClass;
    use letters::kinds::{self, KindOrigin};

    let w = world().await;
    let hr = caller(&w.hr);

    // --- the built-in kinds: seeded on first use, version 1 = today's wording ------------------
    let listed = kinds::list(&w.letters, &hr).await.unwrap().items;
    assert_eq!(listed.len(), 5);
    for kind in &listed {
        assert_eq!(kind.origin, KindOrigin::Builtin);
        assert_eq!((kind.versions.ar, kind.versions.en), (Some(1), Some(1)));
        assert!(kind.enabled && kind.self_service && kind.audience.is_none());
        let letter_type = LetterType::from_db(&kind.code).unwrap();
        assert_eq!(kind.needs_addressee, letter_type.needs_addressee());
        assert_eq!(kind.needs_purpose, letter_type.needs_purpose());
        assert_eq!(
            kind.field_classes.contains(&PlaceholderClass::Pay),
            letter_type.shows_salary(),
            "{}",
            kind.code
        );
    }
    let first = kinds::versions(&w.letters, &hr, "EXPERIENCE", Language::En)
        .await
        .unwrap()
        .items;
    assert_eq!(first.len(), 1);
    let (title, body) = letters::templates::default_template(LetterType::Experience, Language::En);
    assert_eq!(
        (first[0].title.as_str(), first[0].body.as_str()),
        (title, body)
    );
    assert_eq!(first[0].saved_by_membership_id, None);
    // A second look writes nothing more.
    assert_eq!(kinds::list(&w.letters, &hr).await.unwrap().items, listed);

    // --- a built-in save is a new version; the built-in route stays the only way to edit it ----
    letters::templates::update(
        &w.letters,
        &hr,
        &meta(),
        LetterType::Experience,
        Language::En,
        &LetterTemplateInput {
            title: "Experience Certificate".to_owned(),
            body: "{{employee.name}} worked here.".to_owned(),
            active: true,
        },
    )
    .await
    .unwrap();
    let after = kinds::versions(&w.letters, &hr, "EXPERIENCE", Language::En)
        .await
        .unwrap()
        .items;
    assert_eq!(
        after.iter().map(|v| v.version_no).collect::<Vec<_>>(),
        vec![2, 1]
    );
    assert_eq!(after[0].body, "{{employee.name}} worked here.");
    assert_eq!(after[0].saved_by_membership_id, Some(w.hr.membership_id));
    assert_eq!(after[1], first[0]);
    let error = kinds::save_version(
        &w.letters,
        &hr,
        &meta(),
        "EXPERIENCE",
        Language::En,
        &wording("{{employee.name}}"),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    assert_eq!(error.details[0].code, "BUILTIN");
    let error = kinds::update(
        &w.letters,
        &hr,
        &meta(),
        "EXPERIENCE",
        &patch(serde_json::json!({"name_en": "Other"})),
    )
    .await
    .unwrap_err();
    assert_eq!(error.details[0].code, "BUILTIN");

    // --- a company kind ------------------------------------------------------------------------
    let created = kinds::create(&w.letters, &hr, &meta(), &training_kind("co_training"))
        .await
        .unwrap();
    assert_eq!(created.origin, KindOrigin::Company);
    assert_eq!(
        (created.versions.ar, created.versions.en),
        (Some(1), Some(1))
    );
    assert_eq!(created.answer_fields[0].key, "course");
    assert_eq!(
        created.field_classes,
        vec![
            PlaceholderClass::Employee,
            PlaceholderClass::Company,
            PlaceholderClass::Letter,
            PlaceholderClass::Request,
        ]
    );
    assert_eq!(kinds::list(&w.letters, &hr).await.unwrap().items.len(), 6);
    let error = kinds::create(&w.letters, &hr, &meta(), &training_kind("co_training"))
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    assert_eq!(error.details[0].code, "DUPLICATE");
    let error = kinds::create(&w.letters, &hr, &meta(), &training_kind("NOC"))
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::ValidationFailed);
    assert_eq!(error.details[0].field, "code");
    let mut unknown = training_kind("co_other");
    unknown.templates.ar.body = "{{employee.iban}} {{request.nope}}".to_owned();
    let error = kinds::create(&w.letters, &hr, &meta(), &unknown)
        .await
        .unwrap_err();
    assert_eq!(error.details[0].field, "templates.ar.body");
    assert_eq!(error.details[0].code, "UNKNOWN_PLACEHOLDER");

    // --- versions: a save adds one, an old one never changes -----------------------------------
    let second = kinds::save_version(
        &w.letters,
        &hr,
        &meta(),
        "co_training",
        Language::En,
        &wording("{{employee.name}} is paid {{salary.total}} and attends {{request.course}}."),
    )
    .await
    .unwrap();
    assert_eq!(second.version_no, 2);
    let all = kinds::versions(&w.letters, &hr, "co_training", Language::En)
        .await
        .unwrap()
        .items;
    assert_eq!(all.len(), 2);
    assert_eq!(all[0], second);
    assert_eq!(all[1].version_no, 1);
    assert!(all[1].body.contains("{{letter.date.gregorian}}"));
    assert_eq!(all[1].footer, "{{company.name}}");
    // The Arabic wording has its own numbering.
    let arabic = kinds::versions(&w.letters, &hr, "co_training", Language::Ar)
        .await
        .unwrap()
        .items;
    assert_eq!(arabic.len(), 1);
    // The current wording now prints pay: the kind says so.
    let kind = kinds::list(&w.letters, &hr)
        .await
        .unwrap()
        .items
        .into_iter()
        .find(|kind| kind.code == "co_training")
        .unwrap();
    assert_eq!((kind.versions.ar, kind.versions.en), (Some(1), Some(2)));
    assert!(kind.field_classes.contains(&PlaceholderClass::Pay));
    let error = kinds::save_version(
        &w.letters,
        &hr,
        &meta(),
        "co_training",
        Language::En,
        &wording("{{request.unknown}}"),
    )
    .await
    .unwrap_err();
    assert_eq!(error.details[0].field, "body");
    assert_eq!(error.details[0].code, "UNKNOWN_PLACEHOLDER");
    // The database refuses to change or delete a version, for both runtime roles.
    for pool in [w.db.app_user(), w.db.app_worker()] {
        for statement in [
            "UPDATE letter_template_versions SET body = 'changed' WHERE tenant_id = $1",
            "DELETE FROM letter_template_versions WHERE tenant_id = $1",
            "DELETE FROM letter_kinds WHERE tenant_id = $1",
            "UPDATE letter_kinds SET code = 'co_renamed' WHERE tenant_id = $1 AND code = 'co_training'",
        ] {
            let mut tx = pool.begin_tenant(&w.tenant).await.unwrap();
            let refused = sqlx::query(statement)
                .bind(w.tenant.tenant_id.as_uuid())
                .execute(&mut *tx)
                .await;
            assert!(refused.is_err(), "{statement}");
        }
    }

    // --- changing the kind ---------------------------------------------------------------------
    let error = kinds::update(
        &w.letters,
        &hr,
        &meta(),
        "co_training",
        &patch(serde_json::json!({"answer_fields": []})),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::ValidationFailed);
    assert_eq!(error.details[0].field, "answer_fields");
    assert_eq!(error.details[0].code, "IN_USE");
    let changed = kinds::update(
        &w.letters,
        &hr,
        &meta(),
        "co_training",
        &patch(serde_json::json!({
            "name_en": "Training attendance letter",
            "enabled": false,
            "audience": {"min_service_months": 6},
            "date_style": "HIJRI",
            "answer_fields": [
                {"key": "course", "label_ar": "اسم الدورة", "label_en": "Course", "type": "TEXT", "required": true},
                {"key": "city", "label_ar": "المدينة", "label_en": "City", "type": "CHOICE",
                 "options": ["Riyadh", "Jeddah"], "required": false}
            ]
        })),
    )
    .await
    .unwrap();
    assert_eq!(changed.name_en, "Training attendance letter");
    assert_eq!(changed.name_ar, "خطاب تدريب");
    assert!(!changed.enabled);
    assert_eq!(
        changed.audience.as_ref().unwrap().min_service_months,
        Some(6)
    );
    assert_eq!(changed.answer_fields.len(), 2);
    assert_eq!(changed.date_style, letters::catalog::DateStyle::Hijri);
    let cleared = kinds::update(
        &w.letters,
        &hr,
        &meta(),
        "co_training",
        &patch(serde_json::json!({"audience": null, "enabled": true})),
    )
    .await
    .unwrap();
    assert!(cleared.audience.is_none() && cleared.enabled);
    assert_eq!(cleared.answer_fields.len(), 2);
    let error = kinds::update(
        &w.letters,
        &hr,
        &meta(),
        "co_missing",
        &patch(serde_json::json!({"enabled": false})),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);

    // --- preview: an invented employee, the kind's questions, nothing stored -------------------
    let preview_of = |value: serde_json::Value| -> letters::preview::LetterPreviewInput {
        serde_json::from_value(value).unwrap()
    };
    let pdf = letters::preview::preview(
        &w.letters,
        &hr,
        &preview_of(serde_json::json!({
            "kind_code": "co_training", "language": "AR", "title": "خطاب تدريب",
            "body": "{{employee.name}} {{request.course}} {{request.city}} {{letter.date}}",
            "date_style": "COMPANY"
        })),
    )
    .await
    .unwrap();
    assert!(pdf.starts_with(b"%PDF-"));
    let error = letters::preview::preview(
        &w.letters,
        &hr,
        &preview_of(serde_json::json!({
            "language": "EN", "title": "T", "body": "{{request.course}}", "date_style": "GREGORIAN"
        })),
    )
    .await
    .unwrap_err();
    assert_eq!(error.details[0].code, "UNKNOWN_PLACEHOLDER");
    let error = letters::preview::preview(
        &w.letters,
        &hr,
        &preview_of(serde_json::json!({
            "kind_code": "co_missing", "language": "EN", "title": "T", "body": "B", "date_style": "GREGORIAN"
        })),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    let versions_before = kinds::versions(&w.letters, &hr, "co_training", Language::Ar)
        .await
        .unwrap()
        .items
        .len();
    assert_eq!(versions_before, 1);

    // --- rights: the officer reads, only the administrator writes; an employee does neither -----
    let officer = caller(&w.officer);
    assert_eq!(
        kinds::list(&w.letters, &officer).await.unwrap().items.len(),
        6
    );
    let error = kinds::create(&w.letters, &officer, &meta(), &training_kind("co_second"))
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    let error = kinds::save_version(
        &w.letters,
        &officer,
        &meta(),
        "co_training",
        Language::En,
        &wording("{{employee.name}}"),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    let error = letters::preview::preview(
        &w.letters,
        &officer,
        &preview_of(serde_json::json!({
            "language": "EN", "title": "T", "body": "B", "date_style": "GREGORIAN"
        })),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    let staff = caller(&w.staff);
    assert_eq!(
        kinds::list(&w.letters, &staff).await.unwrap_err().code,
        ErrorCode::Forbidden
    );
    assert_eq!(
        kinds::versions(&w.letters, &staff, "co_training", Language::En)
            .await
            .unwrap_err()
            .code,
        ErrorCode::Forbidden
    );

    // --- the built-in letters are requested and issued as before -------------------------------
    let letter = issued_letter(&w, w.senior, LetterType::Experience).await;
    let issued = letters::letters::get(&w.letters, &hr, letter)
        .await
        .unwrap();
    assert_eq!(issued.status, LetterStatus::Issued);

    // --- audit: kind and version rows, never the text ------------------------------------------
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT action, COALESCE(after_data::text, '') FROM audit_events \
         WHERE tenant_id = $1 AND action IN ('letters.kind.create', 'letters.kind.update', 'letters.template.update') \
         ORDER BY occurred_at, id",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    let count = |action: &str| rows.iter().filter(|(a, _)| a == action).count();
    assert_eq!(count("letters.kind.create"), 1);
    assert_eq!(count("letters.kind.update"), 2);
    // The built-in save and the company kind's second English version.
    assert_eq!(count("letters.template.update"), 2);
    for (_, after) in &rows {
        assert!(
            !after.contains("attends") && !after.contains("worked here"),
            "{after}"
        );
    }
    assert!(
        rows.iter()
            .any(|(_, after)| after.contains("\"version_no\": 2"))
    );

    // --- tenant isolation: another company has its own five kinds and none of ours ---------------
    let other = tenant_with_roles(w.db.migrator(), w.db.app_user(), &REGISTRY).await;
    let stranger =
        member_with_role(w.db.migrator(), w.db.app_user(), other, DefaultRole::Owner).await;
    let stranger = caller(&stranger);
    let theirs = kinds::list(&w.letters, &stranger).await.unwrap().items;
    assert_eq!(theirs.len(), 5);
    assert!(theirs.iter().all(|kind| kind.origin == KindOrigin::Builtin));
    for error in [
        kinds::versions(&w.letters, &stranger, "co_training", Language::En)
            .await
            .unwrap_err(),
        kinds::update(
            &w.letters,
            &stranger,
            &meta(),
            "co_training",
            &patch(serde_json::json!({"enabled": false})),
        )
        .await
        .unwrap_err(),
        kinds::save_version(
            &w.letters,
            &stranger,
            &meta(),
            "co_training",
            Language::En,
            &wording("{{employee.name}}"),
        )
        .await
        .unwrap_err(),
    ] {
        assert_eq!(error.code, ErrorCode::NotFound);
    }
    // The same code is free in the other company.
    kinds::create(
        &w.letters,
        &stranger,
        &meta(),
        &training_kind("co_training"),
    )
    .await
    .unwrap();

    w.db.drop_database().await;
}

/// A company kind that prints the salary (class PAY).
fn bank_kind() -> letters::kinds::LetterKindInput {
    serde_json::from_value(serde_json::json!({
        "code": "co_bank",
        "name_ar": "خطاب بنك",
        "name_en": "Bank letter",
        "self_service": true,
        "needs_addressee": false,
        "needs_purpose": false,
        "answer_fields": [],
        "date_style": "GREGORIAN",
        "templates": {
            "ar": {"title": "خطاب بنك", "body": "يتقاضى {{employee.name}} راتبا قدره {{salary.total}}."},
            "en": {"title": "Bank letter", "body": "{{employee.name}} earns {{salary.total}}."}
        }
    }))
    .unwrap()
}

/// (status, version number, letter number, failure code, PDF hash, stored classes) of a letter row.
async fn letter_row(
    w: &World,
    id: Uuid,
) -> (
    String,
    Option<i32>,
    Option<String>,
    Option<String>,
    Option<Vec<u8>>,
    Option<Vec<String>>,
) {
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let row = sqlx::query_as(
        "SELECT l.status, v.version_no, l.letter_number, l.failure_code, l.pdf_sha256, l.field_classes \
         FROM hr_letters l LEFT JOIN letter_template_versions v \
           ON v.tenant_id = l.tenant_id AND v.id = l.template_version_id \
         WHERE l.tenant_id = $1 AND l.id = $2",
    )
    .bind(w.tenant.tenant_id.as_uuid())
    .bind(id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    row
}

/// Requests the kind `code` as `who` (for `employee`), approves it and runs the issue job.
async fn request_and_approve(
    w: &World,
    who: &Principal,
    employee: Option<Uuid>,
    code: &str,
    answers: &[(&str, &str)],
) -> Uuid {
    let letter = letters::letters::request(
        &w.letters,
        &caller(who),
        &meta(),
        &kind_input(employee, code, Language::En, answers),
    )
    .await
    .unwrap();
    assert_eq!(letter.status, LetterStatus::Pending);
    decide_all(
        &w.letters.approvals,
        w,
        letter.approval_request_id.unwrap(),
        Decision::Approve,
        &[&w.hr, &w.owner],
    )
    .await;
    drain(w).await;
    letter.id
}

/// A manager (default role, no pay right) of `senior`, whose role also holds `permission`.
async fn manager_of_senior(w: &World, permission: &str) -> Principal {
    let t = *w.tenant.tenant_id.as_uuid();
    let boss = member_with_role(
        w.db.migrator(),
        w.db.app_user(),
        w.tenant,
        DefaultRole::Manager,
    )
    .await;
    let mut owner_tx = db::testing::owner_tenant_tx(w.db.migrator(), &w.tenant)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO role_permissions (tenant_id, role_id, permission_code) \
         SELECT tenant_id, id, $3 FROM roles WHERE tenant_id = $1 AND code = $2",
    )
    .bind(t)
    .bind(DefaultRole::Manager.code())
    .bind(permission)
    .execute(&mut *owner_tx)
    .await
    .unwrap();
    owner_tx.commit().await.unwrap();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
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
    boss
}

fn details(error: &kernel::AppError) -> Vec<(String, String)> {
    error
        .details
        .iter()
        .map(|d| (d.field.clone(), d.code.clone()))
        .collect()
}

fn detail(field: &str, code: &str) -> Vec<(String, String)> {
    vec![(field.to_owned(), code.to_owned())]
}

/// T-0176 S2: a letter is requested by kind with its answers; the issue records the wording
/// version, the classes and the company number and is audited; an old letter never changes when
/// the wording does; a missing value refuses the request and fails the issue until HR fixes the
/// data; numbers are consecutive without a gap or a duplicate; who may ask follows the kind
/// (switched off, self-service, audience) and the reader's rights on the data the letter prints.
#[tokio::test]
async fn requests_by_kind_are_issued_with_version_number_and_rights() {
    use letters::classes::FieldClass;
    use letters::kinds;
    use letters::numbering::{self, LetterNumberingInput, NumberingMode};

    let w = world().await;
    let (hr, officer, staff) = (caller(&w.hr), caller(&w.officer), caller(&w.staff));
    let t = *w.tenant.tenant_id.as_uuid();
    kinds::create(&w.letters, &hr, &meta(), &training_kind("co_training"))
        .await
        .unwrap();
    kinds::create(&w.letters, &hr, &meta(), &bank_kind())
        .await
        .unwrap();

    // --- what may be requested: the five built-in kinds and the company's own ------------------
    let own = letters::letters::requestable(&w.letters, &staff, None)
        .await
        .unwrap()
        .items;
    assert_eq!(own.len(), 7);
    let find = |code: &str| own.iter().find(|kind| kind.code == code).unwrap();
    assert_eq!(find("SALARY_CERTIFICATE").includes, vec![FieldClass::Pay]);
    assert_eq!(find("co_bank").includes, vec![FieldClass::Pay]);
    assert!(find("co_training").includes.is_empty());
    assert_eq!(find("co_training").answer_fields[0].key, "course");
    assert!(find("EMBASSY").needs_addressee && find("NOC").needs_purpose);
    // Another employee's list needs request-on-behalf on him.
    assert_eq!(
        letters::letters::requestable(&w.letters, &staff, Some(w.junior))
            .await
            .unwrap_err()
            .code,
        ErrorCode::Forbidden
    );

    // --- request: the kind must exist, its questions are checked --------------------------------
    let refused = |error: kernel::AppError| {
        assert_eq!(error.code, ErrorCode::ValidationFailed);
        details(&error)
    };
    let error = letters::letters::request(
        &w.letters,
        &staff,
        &meta(),
        &kind_input(None, "co_nope", Language::En, &[]),
    )
    .await
    .unwrap_err();
    assert_eq!(refused(error), detail("letter_type", "UNKNOWN"));
    let error = letters::letters::request(
        &w.letters,
        &staff,
        &meta(),
        &kind_input(None, "co_training", Language::En, &[]),
    )
    .await
    .unwrap_err();
    assert_eq!(refused(error), detail("answers.course", "REQUIRED"));
    let error = letters::letters::request(
        &w.letters,
        &staff,
        &meta(),
        &kind_input(None, "EXPERIENCE", Language::En, &[("course", "x")]),
    )
    .await
    .unwrap_err();
    assert_eq!(refused(error), detail("answers.course", "UNKNOWN"));

    // --- issue: version 1, no number while numbering is off, the answer is on the letter -------
    // The answer looks like a placeholder and like Typst code: it is printed as text (rule L7).
    let course = "Rust {{salary.total}} #import";
    let first = request_and_approve(&w, &w.staff, None, "co_training", &[("course", course)]).await;
    let letter = letters::letters::get(&w.letters, &staff, first)
        .await
        .unwrap();
    assert_eq!(letter.status, LetterStatus::Issued);
    assert_eq!(letter.letter_type, "co_training");
    assert_eq!(letter.kind_name_en, "Training letter");
    assert_eq!(letter.kind_name_ar, "خطاب تدريب");
    assert_eq!(letter.template_version_no, Some(1));
    assert_eq!(letter.letter_number, None);
    assert!(letter.pdf_available && letter.failure_code.is_none());
    assert_eq!(
        letter.answers.get("course").map(String::as_str),
        Some(course)
    );
    let pdf = letters::letters::pdf(&w.letters, &staff, &meta(), first)
        .await
        .unwrap();
    assert!(pdf.bytes.starts_with(b"%PDF-"));
    let (_, _, _, _, first_hash, first_classes) = letter_row(&w, first).await;
    assert_eq!(first_classes, Some(Vec::new()));

    // --- a new wording: the next letter takes version 2, the first one never changes -----------
    kinds::save_version(
        &w.letters,
        &hr,
        &meta(),
        "co_training",
        Language::En,
        &wording("{{employee.name}} ({{employee.job_title}}) completed {{request.course}}."),
    )
    .await
    .unwrap();
    let second = request_and_approve(&w, &w.staff, None, "co_training", &[("course", "Go")]).await;
    assert_eq!(letter_row(&w, second).await.1, Some(2));
    let (status, version, _, _, hash, _) = letter_row(&w, first).await;
    assert_eq!((status.as_str(), version), ("ISSUED", Some(1)));
    assert_eq!(hash, first_hash);
    // The database refuses to move an issued letter to another version.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let moved = sqlx::query(
        "UPDATE hr_letters SET template_version_id = (SELECT template_version_id FROM hr_letters \
         WHERE tenant_id = $1 AND id = $3) WHERE tenant_id = $1 AND id = $2",
    )
    .bind(t)
    .bind(first)
    .bind(second)
    .execute(&mut *tx)
    .await;
    assert!(moved.is_err());
    tx.rollback().await.unwrap();

    // --- numbering: off by default; HR turns it on; consecutive numbers -------------------------
    let off = numbering::get(&w.letters, &officer).await.unwrap();
    assert_eq!((off.mode, off.series.len()), (NumberingMode::Off, 0));
    let per_company: LetterNumberingInput = serde_json::from_value(serde_json::json!({
        "mode": "PER_COMPANY",
        "series": [{"prefix": "HR", "year_basis": "NONE", "padding": 3}]
    }))
    .unwrap();
    for denied in [&officer, &staff] {
        assert_eq!(
            numbering::update(&w.letters, denied, &meta(), &per_company)
                .await
                .unwrap_err()
                .code,
            ErrorCode::Forbidden
        );
    }
    assert_eq!(
        numbering::get(&w.letters, &staff).await.unwrap_err().code,
        ErrorCode::Forbidden
    );
    let on = numbering::update(&w.letters, &hr, &meta(), &per_company)
        .await
        .unwrap();
    assert_eq!(on.mode, NumberingMode::PerCompany);
    assert_eq!(on.series[0].next_number, "HR-001");
    let unknown_entity: LetterNumberingInput = serde_json::from_value(serde_json::json!({
        "mode": "PER_LEGAL_ENTITY",
        "series": [{"legal_entity_id": Uuid::now_v7(), "prefix": "RUH", "year_basis": "HIJRI", "padding": 4}]
    }))
    .unwrap();
    let error = numbering::update(&w.letters, &hr, &meta(), &unknown_entity)
        .await
        .unwrap_err();
    assert_eq!(
        refused(error),
        detail("series[0].legal_entity_id", "UNKNOWN")
    );
    // A built-in letter and a company letter share the series.
    let third = request_and_approve(&w, &w.staff, None, "EXPERIENCE", &[]).await;
    let fourth = request_and_approve(&w, &w.staff, None, "co_training", &[("course", "SQL")]).await;
    assert_eq!(letter_row(&w, third).await.2.as_deref(), Some("HR-001"));
    assert_eq!(letter_row(&w, fourth).await.2.as_deref(), Some("HR-002"));
    // The letters issued before numbering keep no number.
    assert_eq!(letter_row(&w, first).await.2, None);
    // Two approved letters issued by two workers at once: two different, consecutive numbers.
    let mut waiting = Vec::new();
    for course in ["A", "B"] {
        let letter = letters::letters::request(
            &w.letters,
            &staff,
            &meta(),
            &kind_input(None, "co_training", Language::En, &[("course", course)]),
        )
        .await
        .unwrap();
        decide_all(
            &w.letters.approvals,
            &w,
            letter.approval_request_id.unwrap(),
            Decision::Approve,
            &[&w.hr, &w.owner],
        )
        .await;
        waiting.push(letter.id);
    }
    tokio::join!(drain(&w), drain(&w));
    let mut taken = vec![
        letter_row(&w, waiting[0]).await.2.unwrap(),
        letter_row(&w, waiting[1]).await.2.unwrap(),
    ];
    taken.sort();
    assert_eq!(taken, vec!["HR-003".to_owned(), "HR-004".to_owned()]);
    assert_eq!(
        numbering::get(&w.letters, &hr).await.unwrap().series[0].next_number,
        "HR-005"
    );

    // --- a missing value: the request is refused; after approval the issue fails ----------------
    // `junior` has no contract, so the bank letter's salary has no value.
    let error = letters::letters::request(
        &w.letters,
        &hr,
        &meta(),
        &kind_input(Some(w.junior), "co_bank", Language::En, &[]),
    )
    .await
    .unwrap_err();
    assert_eq!(
        refused(error),
        detail("values.salary.total", "MISSING_VALUE")
    );
    // The job title disappears between the request and the approval.
    let pending = letters::letters::request(
        &w.letters,
        &staff,
        &meta(),
        &kind_input(None, "co_training", Language::En, &[("course", "Late")]),
    )
    .await
    .unwrap();
    let position: Uuid = {
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        let position = sqlx::query_scalar(
            "SELECT position_id FROM employees WHERE tenant_id = $1 AND id = $2",
        )
        .bind(t)
        .bind(w.senior)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        sqlx::query("UPDATE employees SET position_id = NULL WHERE tenant_id = $1 AND id = $2")
            .bind(t)
            .bind(w.senior)
            .execute(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        position
    };
    decide_all(
        &w.letters.approvals,
        &w,
        pending.approval_request_id.unwrap(),
        Decision::Approve,
        &[&w.hr, &w.owner],
    )
    .await;
    drain(&w).await;
    let failed = letters::letters::get(&w.letters, &hr, pending.id)
        .await
        .unwrap();
    assert_eq!(failed.status, LetterStatus::IssueFailed);
    assert_eq!(
        failed.failure_code.as_deref(),
        Some("MISSING_VALUE:employee.job_title")
    );
    assert!(!failed.pdf_available && failed.letter_number.is_none());
    // A failed issue took no number.
    assert_eq!(
        numbering::get(&w.letters, &hr).await.unwrap().series[0].next_number,
        "HR-005"
    );
    assert_eq!(
        letters::letters::pdf(&w.letters, &hr, &meta(), pending.id)
            .await
            .unwrap_err()
            .details[0]
            .code,
        "NOT_ISSUED"
    );
    // Issue again: not the employee; while the value is still missing it fails again.
    assert_eq!(
        letters::letters::reissue(&w.letters, &staff, &meta(), pending.id)
            .await
            .unwrap_err()
            .code,
        ErrorCode::Forbidden
    );
    letters::letters::reissue(&w.letters, &officer, &meta(), pending.id)
        .await
        .unwrap();
    drain(&w).await;
    assert_eq!(letter_row(&w, pending.id).await.0, "ISSUE_FAILED");
    // HR fixes the data and issues again: ISSUED with the next number.
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query("UPDATE employees SET position_id = $3 WHERE tenant_id = $1 AND id = $2")
        .bind(t)
        .bind(w.senior)
        .bind(position)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    letters::letters::reissue(&w.letters, &officer, &meta(), pending.id)
        .await
        .unwrap();
    drain(&w).await;
    let (status, version, number, failure, _, _) = letter_row(&w, pending.id).await;
    assert_eq!(
        (status.as_str(), version, number.as_deref(), failure),
        ("ISSUED", Some(2), Some("HR-005"), None)
    );
    // Only a failed letter is issued again; an unknown letter is not found.
    let error = letters::letters::reissue(&w.letters, &hr, &meta(), pending.id)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    assert_eq!(error.details[0].code, "NOT_FAILED");
    assert_eq!(
        letters::letters::reissue(&w.letters, &hr, &meta(), Uuid::now_v7())
            .await
            .unwrap_err()
            .code,
        ErrorCode::NotFound
    );

    // --- rights follow the data the letter prints (rule L4) -------------------------------------
    // A manager of `senior` who may also request on behalf, but holds no pay right.
    let boss = manager_of_senior(&w, "letters.letter.request_on_behalf").await;
    let manager = caller(&boss);
    // On behalf: the kinds that print pay are not offered to him and are refused with 403.
    let offered: Vec<String> = letters::letters::requestable(&w.letters, &manager, Some(w.senior))
        .await
        .unwrap()
        .items
        .into_iter()
        .map(|kind| kind.code)
        .collect();
    assert_eq!(offered, vec!["EXPERIENCE", "NOC", "co_training"]);
    let error = letters::letters::request(
        &w.letters,
        &manager,
        &meta(),
        &kind_input(Some(w.senior), "co_bank", Language::En, &[]),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    assert_eq!(details(&error), detail("letter_type", "FIELD_RIGHTS"));
    // The employee asks for his own bank letter; it stores the class PAY.
    let bank = request_and_approve(&w, &w.staff, None, "co_bank", &[]).await;
    assert_eq!(letter_row(&w, bank).await.5, Some(vec!["PAY".to_owned()]));
    letters::letters::pdf(&w.letters, &staff, &meta(), bank)
        .await
        .unwrap();
    letters::letters::pdf(&w.letters, &hr, &meta(), bank)
        .await
        .unwrap();
    assert_eq!(
        letters::letters::get(&w.letters, &manager, bank)
            .await
            .unwrap_err()
            .code,
        ErrorCode::NotFound
    );
    // The wording loses the salary: the ISSUED letter still printed it and stays closed. The
    // training wording gains it: the letters issued before stay open to the manager.
    let no_pay: letters::kinds::TemplateText = serde_json::from_value(
        serde_json::json!({"title": "Bank letter", "body": "{{employee.name}} works here."}),
    )
    .unwrap();
    kinds::save_version(&w.letters, &hr, &meta(), "co_bank", Language::En, &no_pay)
        .await
        .unwrap();
    assert_eq!(
        letters::letters::pdf(&w.letters, &manager, &meta(), bank)
            .await
            .unwrap_err()
            .code,
        ErrorCode::NotFound
    );
    kinds::save_version(
        &w.letters,
        &hr,
        &meta(),
        "co_training",
        Language::En,
        &wording("{{employee.name}} completed {{request.course}} and earns {{salary.total}}."),
    )
    .await
    .unwrap();
    letters::letters::pdf(&w.letters, &manager, &meta(), first)
        .await
        .unwrap();
    let listed = letters::letters::list(
        &w.letters,
        &manager,
        LetterFilter {
            employee_id: Some(w.senior),
            status: None,
        },
        &PageRequest::new(None, None).unwrap(),
    )
    .await
    .unwrap()
    .items;
    assert!(listed.iter().any(|letter| letter.id == first));
    assert!(listed.iter().all(|letter| letter.id != bank));

    // --- who may ask: switched off, self-service, audience --------------------------------------
    // A request that waits when its kind is switched off is still decided and issued.
    let waiting = letters::letters::request(
        &w.letters,
        &staff,
        &meta(),
        &kind_input(None, "co_bank", Language::En, &[]),
    )
    .await
    .unwrap();
    kinds::update(
        &w.letters,
        &hr,
        &meta(),
        "co_bank",
        &patch(serde_json::json!({"enabled": false})),
    )
    .await
    .unwrap();
    let error = letters::letters::request(
        &w.letters,
        &staff,
        &meta(),
        &kind_input(None, "co_bank", Language::En, &[]),
    )
    .await
    .unwrap_err();
    assert_eq!(refused(error), detail("letter_type", "KIND_OFF"));
    decide_all(
        &w.letters.approvals,
        &w,
        waiting.approval_request_id.unwrap(),
        Decision::Approve,
        &[&w.hr, &w.owner],
    )
    .await;
    drain(&w).await;
    assert_eq!(letter_row(&w, waiting.id).await.0, "ISSUED");
    // Not self-service: HR asks on behalf, the employee cannot.
    kinds::update(
        &w.letters,
        &hr,
        &meta(),
        "co_training",
        &patch(serde_json::json!({"self_service": false})),
    )
    .await
    .unwrap();
    let error = letters::letters::request(
        &w.letters,
        &staff,
        &meta(),
        &kind_input(None, "co_training", Language::En, &[("course", "x")]),
    )
    .await
    .unwrap_err();
    assert_eq!(refused(error), detail("letter_type", "NOT_ELIGIBLE"));
    letters::letters::request(
        &w.letters,
        &hr,
        &meta(),
        &kind_input(
            Some(w.senior),
            "co_training",
            Language::En,
            &[("course", "x")],
        ),
    )
    .await
    .unwrap();
    // The audience: a role that does not exist is refused; a role the employee does not hold
    // closes the kind for him.
    let error = kinds::update(
        &w.letters,
        &hr,
        &meta(),
        "co_training",
        &patch(serde_json::json!({"audience": {"role_codes": ["no_such_role"]}})),
    )
    .await
    .unwrap_err();
    assert_eq!(refused(error), detail("audience.role_codes[0]", "UNKNOWN"));
    kinds::update(
        &w.letters,
        &hr,
        &meta(),
        "co_training",
        &patch(serde_json::json!({
            "self_service": true, "audience": {"role_codes": [DefaultRole::HrAdmin.code()]}
        })),
    )
    .await
    .unwrap();
    let error = letters::letters::request(
        &w.letters,
        &staff,
        &meta(),
        &kind_input(None, "co_training", Language::En, &[("course", "x")]),
    )
    .await
    .unwrap_err();
    assert_eq!(refused(error), detail("letter_type", "NOT_ELIGIBLE"));
    let own: Vec<String> = letters::letters::requestable(&w.letters, &staff, None)
        .await
        .unwrap()
        .items
        .into_iter()
        .map(|kind| kind.code)
        .collect();
    assert!(
        !own.iter()
            .any(|code| code == "co_training" || code == "co_bank")
    );
    assert_eq!(own.len(), 5);

    // --- a built-in kind: what HR may change is enforced, the rest is refused (q895-1) -----------
    let error = kinds::update(
        &w.letters,
        &hr,
        &meta(),
        "NOC",
        &patch(serde_json::json!({"date_style": "HIJRI", "answer_fields": []})),
    )
    .await
    .unwrap_err();
    assert_eq!(
        refused(error),
        vec![
            ("answer_fields".to_owned(), "BUILTIN".to_owned()),
            ("date_style".to_owned(), "BUILTIN".to_owned()),
        ]
    );
    kinds::update(
        &w.letters,
        &hr,
        &meta(),
        "NOC",
        &patch(serde_json::json!({"enabled": false})),
    )
    .await
    .unwrap();
    kinds::update(
        &w.letters,
        &hr,
        &meta(),
        "EXPERIENCE",
        &patch(serde_json::json!({
            "needs_addressee": true, "audience": {"role_codes": [DefaultRole::HrAdmin.code()]}
        })),
    )
    .await
    .unwrap();
    let mut noc = kind_input(None, "NOC", Language::En, &[]);
    noc.purpose = Some("travel".to_owned());
    let error = letters::letters::request(&w.letters, &staff, &meta(), &noc)
        .await
        .unwrap_err();
    assert_eq!(refused(error), detail("letter_type", "KIND_OFF"));
    let error = letters::letters::request(
        &w.letters,
        &staff,
        &meta(),
        &kind_input(None, "EXPERIENCE", Language::En, &[]),
    )
    .await
    .unwrap_err();
    assert_eq!(refused(error), detail("letter_type", "NOT_ELIGIBLE"));
    // HR asks on behalf of the employee, who is outside the audience too: one rule for both.
    let error = letters::letters::request(
        &w.letters,
        &hr,
        &meta(),
        &kind_input(Some(w.senior), "EXPERIENCE", Language::En, &[]),
    )
    .await
    .unwrap_err();
    assert_eq!(refused(error), detail("letter_type", "NOT_ELIGIBLE"));
    assert_eq!(
        letters::letters::requestable(&w.letters, &staff, None)
            .await
            .unwrap()
            .items
            .len(),
        3
    );

    // --- audit: one row per issue with version, number and hash; never a value ------------------
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let rows: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT action, actor_kind, COALESCE(after_data::text, '') FROM audit_events \
         WHERE tenant_id = $1 AND action LIKE 'letters.%' ORDER BY occurred_at, id",
    )
    .bind(t)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    let issued: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM hr_letters WHERE tenant_id = $1 AND status = 'ISSUED'",
    )
    .bind(t)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    let of = |action: &str| -> Vec<&(String, String, String)> {
        rows.iter().filter(|(a, _, _)| a == action).collect()
    };
    assert_eq!(
        of("letters.letter.issue").len(),
        usize::try_from(issued).unwrap()
    );
    assert_eq!(issued, 9);
    for (_, actor, after) in of("letters.letter.issue") {
        assert_eq!(actor, "SYSTEM");
        for key in [
            "template_version_no",
            "pdf_sha256",
            "field_classes",
            "approval_request_id",
        ] {
            assert!(after.contains(key), "{key}");
        }
    }
    assert!(
        of("letters.letter.issue")
            .iter()
            .any(|(_, _, after)| after.contains("HR-005"))
    );
    assert_eq!(of("letters.letter.issue_failed").len(), 2);
    assert_eq!(of("letters.letter.reissue").len(), 2);
    assert_eq!(of("letters.numbering.update").len(), 1);
    for (action, _, after) in &rows {
        for text in ["Rust", "#import", "Late", "Synthetic", "1,250"] {
            assert!(!after.contains(text), "{action} holds {text}");
        }
    }

    w.db.drop_database().await;
}

/// q916-2: a built-in letter prints the text of the version it records, so the stored classes are
/// those of the printed text even when the head row says something else at that moment.
#[tokio::test]
async fn a_built_in_letter_prints_the_version_its_classes_come_from() {
    let w = world().await;
    let before = request_and_approve(&w, &w.staff, None, "EXPERIENCE", &[]).await;
    // The head row gains the salary and several pages, without a new version (a save between the
    // two reads of the issue job, or by the release before the versions).
    let long: String = (0..1200).map(|i| format!("word{i} ")).collect();
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    sqlx::query(
        "UPDATE letter_templates SET body = $2 WHERE tenant_id = $1 AND letter_type = 'EXPERIENCE' \
         AND language = 'EN'",
    )
    .bind(*w.tenant.tenant_id.as_uuid())
    .bind(format!("{{{{salary.total}}}} {}", &long[..7900]))
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let after = request_and_approve(&w, &w.staff, None, "EXPERIENCE", &[]).await;

    let (status, version, _, _, _, classes) = letter_row(&w, after).await;
    assert_eq!((status.as_str(), version), ("ISSUED", Some(1)));
    assert_eq!(classes, Some(Vec::new()));
    let mut sizes = Vec::new();
    for id in [before, after] {
        let pdf = letters::letters::pdf(&w.letters, &caller(&w.staff), &meta(), id)
            .await
            .unwrap();
        sizes.push(pdf.bytes.len());
    }
    // The same one-page wording: only the codes and references differ.
    assert!(sizes[0].abs_diff(sizes[1]) < 3000, "{sizes:?}");
}

/// q916-1: a number that another letter already carries fails the issue with a reason instead of
/// leaving the letter PENDING, and the series goes on after the used numbers.
#[tokio::test]
async fn a_used_number_fails_the_issue_and_does_not_block_the_series() {
    use letters::numbering::{self, LetterNumberingInput};

    let w = world().await;
    let hr = caller(&w.hr);
    let save = async |value: serde_json::Value| {
        let input: LetterNumberingInput = serde_json::from_value(value).unwrap();
        numbering::update(&w.letters, &hr, &meta(), &input)
            .await
            .unwrap()
    };
    save(serde_json::json!({
        "mode": "PER_COMPANY", "series": [{"prefix": "HR", "year_basis": "GREGORIAN", "padding": 3}]
    }))
    .await;
    let mut old = Vec::new();
    for _ in 0..2 {
        let id = request_and_approve(&w, &w.staff, None, "EXPERIENCE", &[]).await;
        old.push(letter_row(&w, id).await.2.unwrap());
    }
    assert!(old[0].ends_with("-001") && old[1].ends_with("-002"));

    // The company's series gives the prefix up and the legal entity's series takes it.
    save(serde_json::json!({
        "mode": "PER_COMPANY", "series": [{"prefix": "GEN", "year_basis": "GREGORIAN", "padding": 3}]
    }))
    .await;
    let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
    let entity: Uuid = sqlx::query_scalar(
        "SELECT legal_entity_id FROM employees WHERE tenant_id = $1 AND id = $2",
    )
    .bind(*w.tenant.tenant_id.as_uuid())
    .bind(w.senior)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    save(serde_json::json!({
        "mode": "PER_LEGAL_ENTITY",
        "series": [{"legal_entity_id": entity, "prefix": "HR", "year_basis": "GREGORIAN", "padding": 3}]
    }))
    .await;

    let refused = request_and_approve(&w, &w.staff, None, "EXPERIENCE", &[]).await;
    let (status, _, number, failure, pdf, _) = letter_row(&w, refused).await;
    assert_eq!(status, "ISSUE_FAILED");
    assert_eq!(failure, Some(format!("NUMBER_TAKEN:{}", old[0])));
    assert!(number.is_none() && pdf.is_none());

    // The series is free again, for the next letter and for the refused one.
    let next = request_and_approve(&w, &w.staff, None, "EXPERIENCE", &[]).await;
    let (status, _, number, _, _, _) = letter_row(&w, next).await;
    assert_eq!(status, "ISSUED");
    assert!(number.unwrap().ends_with("-003"));
    letters::letters::reissue(&w.letters, &caller(&w.officer), &meta(), refused)
        .await
        .unwrap();
    drain(&w).await;
    let (status, _, number, failure, _, _) = letter_row(&w, refused).await;
    assert_eq!((status.as_str(), failure), ("ISSUED", None));
    assert!(number.unwrap().ends_with("-004"));
}

/// q916-3: "issue again" answers with the letter, so it is refused like the letter itself (404)
/// for a caller who may not open it.
#[tokio::test]
async fn issue_again_is_refused_for_a_letter_the_caller_may_not_open() {
    let w = world().await;
    letters::kinds::create(&w.letters, &caller(&w.hr), &meta(), &bank_kind())
        .await
        .unwrap();
    let boss = manager_of_senior(&w, "letters.letter.reissue").await;
    let mut failed = Vec::new();
    for code in ["co_bank", "EXPERIENCE"] {
        let letter = letters::letters::request(
            &w.letters,
            &caller(&w.staff),
            &meta(),
            &kind_input(None, code, Language::En, &[]),
        )
        .await
        .unwrap();
        let mut tx = w.db.app_user().begin_tenant(&w.tenant).await.unwrap();
        sqlx::query(
            "UPDATE hr_letters SET status = 'ISSUE_FAILED', decided_at = now(), \
             failure_code = 'MISSING_VALUE:employee.job_title' WHERE tenant_id = $1 AND id = $2",
        )
        .bind(*w.tenant.tenant_id.as_uuid())
        .bind(letter.id)
        .execute(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
        failed.push(letter.id);
    }
    // The bank letter prints the salary; the manager holds no pay right.
    assert_eq!(
        letters::letters::reissue(&w.letters, &caller(&boss), &meta(), failed[0])
            .await
            .unwrap_err()
            .code,
        ErrorCode::NotFound
    );
    letters::letters::reissue(&w.letters, &caller(&boss), &meta(), failed[1])
        .await
        .unwrap();
    letters::letters::reissue(&w.letters, &caller(&w.hr), &meta(), failed[0])
        .await
        .unwrap();
}
