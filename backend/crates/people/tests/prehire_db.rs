//! T-0264 S1: the new hire's own space on a real PostgreSQL (TestDb, RLS, real roles) with a synthetic
//! key. The company's form; a space per draft; the person reaches only his own space (another new
//! hire, a member, another company: 404); the privacy notice before any entry; save / send rules; papers
//! need a file that passed the check; cancel ends access; finishing the draft makes him an ordinary
//! member; the draft does not end under a live space; an inviter who loses access loses his open
//! invitations (s707-1); a pre-hire membership never holds a role. The invitation and the accept door
//! are tested through the api (tests/prehire_api.rs). Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member_with_role, tenant_with_roles};
use access::{Caller, DefaultRole, Principal, Registry, RoleAccess};
use audit::RequestMeta;
use db::testing::TestDb;
use files::{FileAction, FileOwner};
use kernel::{AppError, CivilDate, ErrorCode, TenantContext, UserId};
use people::Ctx;
use people::drafts::{self, EmployeeDraftData, EmployeeDraftFinish};
use people::employees::Gender;
use people::prehire::form::{self, PrehireFormFieldInput, PrehireFormInput, PrehirePaperType};
use people::prehire::own::{self, PrehirePrivacyInput, PrehireSaveInput, PrehireSubmitInput};
use people::prehire::papers::PrehirePapers;
use people::prehire::{
    self, PRIVACY_NOTICE_VERSION, PrehireData, PrehireInviteInput, PrehireSection, PrehireStatus,
};
use secrets::{Keyring, LocalKek};
use uuid::Uuid;

const REGISTRY: Registry = Registry::new(&[access::PERMISSIONS, people::PERMISSIONS]);
static ACCESS: RoleAccess = RoleAccess;

struct Company {
    tenant: TenantContext,
    hr: Principal,
    legal_entity: Uuid,
}

async fn company(db: &TestDb) -> Company {
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let hr = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let legal_entity = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en) VALUES ($1, 'منشأة', 'Entity') RETURNING id",
    )
    .bind(tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    Company {
        tenant,
        hr,
        legal_entity,
    }
}

fn keyring() -> Keyring {
    Keyring::new(Arc::new(LocalKek::for_tests(7)))
}

fn meta() -> RequestMeta {
    RequestMeta::default()
}

macro_rules! context {
    ($ctx:ident, $db:expr, $keyring:expr, $principal:expr) => {
        let caller = Caller {
            principal: $principal,
            access: &ACCESS,
        };
        let $ctx = Ctx {
            database: $db.app_user(),
            keyring: Some(&$keyring),
            caller: &caller,
        };
    };
}

fn detail(error: &AppError) -> (ErrorCode, &str, &str) {
    let first = &error.details[0];
    (error.code, first.field.as_str(), first.code.as_str())
}

fn draft_data(company: &Company, code: &str) -> EmployeeDraftData {
    EmployeeDraftData {
        employee_code: Some(code.into()),
        first_name_ar: Some("موظف".into()),
        family_name_ar: Some("جديد".into()),
        first_name_en: Some("New".into()),
        family_name_en: Some("Hire".into()),
        nationality: Some("SAU".into()),
        gender: Some(Gender::Female),
        national_id: Some("1000000001".into()),
        hire_date: CivilDate::from_ymd(2026, 12, 1),
        legal_entity_id: Some(company.legal_entity),
        ..EmployeeDraftData::default()
    }
}

fn sections(list: &[PrehireSection]) -> PrehireInviteInput {
    PrehireInviteInput {
        email: "unused-here@example.test".into(),
        sections: list.to_vec(),
    }
}

/// HR opens the draft's space (the api sends the invitation in the same transaction).
async fn open_space(ctx: &Ctx<'_>, draft: Uuid, list: &[PrehireSection]) -> prehire::PrehireSpace {
    let (tx, space) = prehire::invite(ctx, &meta(), draft, &sections(list))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    space
}

/// What the accept door does for a pre-hire invitation: a membership of kind prehire, no role,
/// linked to the space (written as the owner: no runtime role inserts memberships).
async fn join(db: &TestDb, tenant: TenantContext, space: Uuid) -> Principal {
    let user_id = UserId::generate();
    sqlx::query(
        "INSERT INTO users (id, email, password_hash) VALUES ($1, $2, 'synthetic-not-a-hash')",
    )
    .bind(user_id.as_uuid())
    .bind(format!("hire-{}@example.test", user_id.as_uuid().simple()))
    .execute(db.migrator())
    .await
    .unwrap();
    let mut owner = db::testing::owner_tenant_tx(db.migrator(), &tenant)
        .await
        .unwrap();
    let membership_id: Uuid = sqlx::query_scalar(
        "INSERT INTO user_memberships (tenant_id, user_id, status, kind) VALUES ($1, $2, 'active', 'prehire') \
         RETURNING id",
    )
    .bind(tenant.tenant_id.as_uuid())
    .bind(user_id.as_uuid())
    .fetch_one(&mut *owner)
    .await
    .unwrap();
    sqlx::query("UPDATE prehire_spaces SET membership_id = $2 WHERE id = $1")
        .bind(space)
        .bind(membership_id)
        .execute(&mut *owner)
        .await
        .unwrap();
    owner.commit().await.unwrap();
    Principal {
        tenant,
        user_id,
        membership_id,
    }
}

/// A file of a paper, as the files module leaves it after its check.
async fn file_of(db: &TestDb, tenant: TenantContext, paper: Uuid, by: Uuid, status: &str) {
    let mut owner = db::testing::owner_tenant_tx(db.migrator(), &tenant)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO files (tenant_id, owner_type, owner_id, file_name, content_type, size_bytes, sha256, \
         uploaded_by_membership_id, status, uploaded_at, scanned_at, scanner) VALUES ($1, 'prehire_paper', $2, \
         'synthetic.pdf', 'application/pdf', 10, decode(repeat('ab', 32), 'hex'), $3, $4::text, now(), \
         CASE WHEN $4::text = 'CLEAN' THEN now() END, CASE WHEN $4::text = 'CLEAN' THEN 'test' END)",
    )
    .bind(tenant.tenant_id.as_uuid())
    .bind(paper)
    .bind(by)
    .bind(status)
    .execute(&mut *owner)
    .await
    .unwrap();
    owner.commit().await.unwrap();
}

async fn scalar_i64(db: &TestDb, tenant: TenantContext, sql: &'static str, id: Uuid) -> i64 {
    let mut owner = db::testing::owner_tenant_tx(db.migrator(), &tenant)
        .await
        .unwrap();
    let value: i64 = sqlx::query_scalar(sql)
        .bind(id)
        .fetch_one(&mut *owner)
        .await
        .unwrap();
    owner.commit().await.unwrap();
    value
}

#[tokio::test]
async fn the_company_chooses_the_fields_and_papers() {
    let db = TestDb::create().await;
    let company = company(&db).await;
    let keyring = keyring();
    context!(ctx, db, keyring, company.hr);
    let built_in = form::get(&ctx).await.unwrap();
    assert!(built_in.built_in);
    assert_eq!(built_in.fields.len(), form::CATALOGUE.len());
    assert!(built_in.papers.is_empty());

    let input = PrehireFormInput {
        fields: vec![
            PrehireFormFieldInput {
                code: "iban".into(),
                required: true,
            },
            PrehireFormFieldInput {
                code: "first_name_en".into(),
                required: false,
            },
        ],
        papers: vec![PrehirePaperType {
            name_ar: "صورة الهوية".into(),
            name_en: "ID copy".into(),
            required: true,
        }],
    };
    let saved = form::update(&ctx, &meta(), &input).await.unwrap();
    assert!(!saved.built_in);
    let codes: Vec<(&str, bool)> = saved
        .fields
        .iter()
        .map(|field| (field.code.as_str(), field.required))
        .collect();
    assert_eq!(codes, [("first_name_en", false), ("iban", true)]);
    assert_eq!(saved.papers.len(), 1);

    // Nobody without the right that owns drafts.
    let employee = member_with_role(
        db.migrator(),
        db.app_user(),
        company.tenant,
        DefaultRole::Employee,
    )
    .await;
    context!(other, db, keyring, employee);
    assert_eq!(
        form::get(&other).await.unwrap_err().code,
        ErrorCode::Forbidden
    );
    db.drop_database().await;
}

#[tokio::test]
async fn the_person_fills_only_his_own_space_after_the_notice() {
    let db = TestDb::create().await;
    let company = company(&db).await;
    let keyring = keyring();
    context!(hr, db, keyring, company.hr);
    form::update(
        &hr,
        &meta(),
        &PrehireFormInput {
            fields: vec![
                PrehireFormFieldInput {
                    code: "iban".into(),
                    required: true,
                },
                PrehireFormFieldInput {
                    code: "mobile".into(),
                    required: false,
                },
            ],
            papers: vec![PrehirePaperType {
                name_ar: "صورة الهوية".into(),
                name_en: "ID copy".into(),
                required: true,
            }],
        },
    )
    .await
    .unwrap();
    let draft = drafts::create(&hr, &meta(), &draft_data(&company, "PH-1"))
        .await
        .unwrap();
    let space = open_space(
        &hr,
        draft.id,
        &[PrehireSection::Bank, PrehireSection::Papers],
    )
    .await;
    assert_eq!(space.status, PrehireStatus::Open);
    assert!(!space.joined);
    let codes: Vec<&str> = space.fields.iter().map(|f| f.code.as_str()).collect();
    assert_eq!(codes, ["iban"]);
    assert_eq!(space.papers.len(), 1);

    // A member of the company has no space.
    context!(hr_own, db, keyring, company.hr);
    assert_eq!(
        own::get(&hr_own).await.unwrap_err().code,
        ErrorCode::NotFound
    );

    let person = join(&db, company.tenant, space.id).await;
    context!(me, db, keyring, person);
    let mine = own::get(&me).await.unwrap();
    assert_eq!(mine.space.id, space.id);
    assert_eq!(mine.data, PrehireData::default());

    // Nothing before the notice; a stale notice version does not count.
    let entry = PrehireSaveInput {
        version: mine.space.version,
        data: PrehireData {
            iban: Some("SA03 8000 0000 6080 1016 7519".into()),
            ..PrehireData::default()
        },
    };
    let error = own::save(&me, &meta(), &entry).await.unwrap_err();
    assert_eq!(
        detail(&error),
        (ErrorCode::Conflict, "privacy", "NOT_ACCEPTED")
    );
    let stale = PrehirePrivacyInput {
        version: "old".into(),
    };
    let error = own::accept_privacy(&me, &meta(), &stale).await.unwrap_err();
    assert_eq!(
        detail(&error),
        (ErrorCode::Conflict, "version", "NOTICE_CHANGED")
    );
    let accepted = own::accept_privacy(
        &me,
        &meta(),
        &PrehirePrivacyInput {
            version: PRIVACY_NOTICE_VERSION.into(),
        },
    )
    .await
    .unwrap();
    assert_eq!(
        accepted.space.privacy_accepted_version.as_deref(),
        Some(PRIVACY_NOTICE_VERSION)
    );
    assert!(accepted.space.privacy_accepted_at.is_some());

    // A field that is not on his form, and a wrong value, are refused.
    let off_form = PrehireSaveInput {
        version: accepted.space.version,
        data: PrehireData {
            mobile: Some("0500000000".into()),
            ..PrehireData::default()
        },
    };
    let error = own::save(&me, &meta(), &off_form).await.unwrap_err();
    assert_eq!(
        detail(&error),
        (ErrorCode::ValidationFailed, "mobile", "NOT_ON_FORM")
    );
    let wrong = PrehireSaveInput {
        version: accepted.space.version,
        data: PrehireData {
            iban: Some("SA12".into()),
            ..PrehireData::default()
        },
    };
    let error = own::save(&me, &meta(), &wrong).await.unwrap_err();
    assert_eq!(
        detail(&error),
        (ErrorCode::ValidationFailed, "iban", "INVALID_FORMAT")
    );

    // Sending without the required field names it; then the required paper.
    let error = own::submit(
        &me,
        &meta(),
        &PrehireSubmitInput {
            version: accepted.space.version,
        },
    )
    .await
    .unwrap_err();
    assert_eq!(
        detail(&error),
        (ErrorCode::ValidationFailed, "iban", "REQUIRED")
    );
    let entry = PrehireSaveInput {
        version: accepted.space.version,
        ..entry
    };
    let saved = own::save(&me, &meta(), &entry).await.unwrap();
    assert_eq!(saved.data.iban.as_deref(), Some("SA0380000000608010167519"));
    assert_eq!(saved.space.version, accepted.space.version + 1);
    // At rest only ciphertext.
    let mut owner = db::testing::owner_tenant_tx(db.migrator(), &company.tenant)
        .await
        .unwrap();
    let stored: Vec<u8> =
        sqlx::query_scalar("SELECT submission_enc FROM prehire_spaces WHERE id = $1")
            .bind(space.id)
            .fetch_one(&mut *owner)
            .await
            .unwrap();
    owner.commit().await.unwrap();
    let secret = b"SA0380000000608010167519";
    assert!(!stored.windows(secret.len()).any(|part| part == secret));

    let paper = saved.space.papers[0].id;
    let send = PrehireSubmitInput {
        version: saved.space.version,
    };
    let field = format!("papers.{paper}");
    let error = own::submit(&me, &meta(), &send).await.unwrap_err();
    assert_eq!(
        detail(&error),
        (ErrorCode::ValidationFailed, field.as_str(), "REQUIRED")
    );
    // A file that has not passed the check does not count; a harmful one neither.
    file_of(
        &db,
        company.tenant,
        paper,
        person.membership_id,
        "QUARANTINED",
    )
    .await;
    let error = own::submit(&me, &meta(), &send).await.unwrap_err();
    assert_eq!(
        detail(&error),
        (ErrorCode::ValidationFailed, field.as_str(), "BEING_CHECKED")
    );
    file_of(&db, company.tenant, paper, person.membership_id, "CLEAN").await;
    let sent = own::submit(&me, &meta(), &send).await.unwrap();
    assert_eq!(sent.space.status, PrehireStatus::Submitted);
    assert!(sent.space.submitted_at.is_some());
    // Closed for changes now.
    let again = PrehireSaveInput {
        version: sent.space.version,
        data: saved.data.clone(),
    };
    let error = own::save(&me, &meta(), &again).await.unwrap_err();
    assert_eq!(detail(&error), (ErrorCode::Conflict, "space", "SUBMITTED"));

    // His papers: he sees them; HR sees them but never adds; another new hire does not learn they exist.
    let papers = PrehirePapers;
    let caller = Caller {
        principal: person,
        access: &ACCESS,
    };
    let mut tx = db.app_user().begin_tenant(&company.tenant).await.unwrap();
    papers
        .authorize(&mut tx, &caller, paper, FileAction::Open)
        .await
        .unwrap();
    let error = papers
        .authorize(&mut tx, &caller, paper, FileAction::Attach)
        .await
        .unwrap_err();
    assert_eq!(detail(&error), (ErrorCode::Conflict, "space", "SUBMITTED"));
    let hr_caller = Caller {
        principal: company.hr,
        access: &ACCESS,
    };
    papers
        .authorize(&mut tx, &hr_caller, paper, FileAction::Open)
        .await
        .unwrap();
    let error = papers
        .authorize(&mut tx, &hr_caller, paper, FileAction::Attach)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    tx.commit().await.unwrap();

    let second_draft = drafts::create(&hr, &meta(), &draft_data(&company, "PH-2"))
        .await
        .unwrap();
    let second_space = open_space(&hr, second_draft.id, &[PrehireSection::Personal]).await;
    let other = join(&db, company.tenant, second_space.id).await;
    context!(them, db, keyring, other);
    assert_eq!(own::get(&them).await.unwrap().space.id, second_space.id);
    let other_caller = Caller {
        principal: other,
        access: &ACCESS,
    };
    let mut tx = db.app_user().begin_tenant(&company.tenant).await.unwrap();
    for action in [FileAction::Open, FileAction::Attach, FileAction::Remove] {
        let error = papers
            .authorize(&mut tx, &other_caller, paper, action)
            .await
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::NotFound, "{action:?}");
    }
    tx.commit().await.unwrap();
    // Nor the HR side of any draft.
    let refused = prehire::status(&them, draft.id).await.err().unwrap();
    assert_eq!(refused.code, ErrorCode::Forbidden);
    assert_eq!(
        drafts::list(&them).await.unwrap_err().code,
        ErrorCode::Forbidden
    );
    db.drop_database().await;
}

#[tokio::test]
async fn another_company_never_reaches_a_space() {
    let db = TestDb::create().await;
    let a = company(&db).await;
    let b = company(&db).await;
    let keyring = keyring();
    context!(hr_a, db, keyring, a.hr);
    context!(hr_b, db, keyring, b.hr);
    let draft = drafts::create(&hr_a, &meta(), &draft_data(&a, "PH-A"))
        .await
        .unwrap();
    let space = open_space(&hr_a, draft.id, &[PrehireSection::Personal]).await;
    for result in [
        prehire::status(&hr_b, draft.id).await.map(|_| ()),
        prehire::invite(&hr_b, &meta(), draft.id, &sections(&[PrehireSection::Bank]))
            .await
            .map(|_| ()),
        prehire::cancel(&hr_b, &meta(), draft.id).await.map(|_| ()),
    ] {
        assert_eq!(result.unwrap_err().code, ErrorCode::NotFound);
    }
    // A's person, presented in B, has no space there.
    let person = join(&db, a.tenant, space.id).await;
    let lost = Principal {
        tenant: b.tenant,
        ..person
    };
    context!(me_in_b, db, keyring, lost);
    assert_eq!(
        own::get(&me_in_b).await.unwrap_err().code,
        ErrorCode::NotFound
    );
    let caller = Caller {
        principal: b.hr,
        access: &ACCESS,
    };
    let mut tx = db.app_user().begin_tenant(&b.tenant).await.unwrap();
    let spaces: i64 = sqlx::query_scalar("SELECT count(*) FROM prehire_spaces")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(spaces, 0);
    let error = PrehirePapers
        .authorize(&mut tx, &caller, space.id, FileAction::Open)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    tx.commit().await.unwrap();
    db.drop_database().await;
}

#[tokio::test]
async fn cancel_ends_access_and_finishing_makes_an_ordinary_member() {
    let db = TestDb::create().await;
    let company = company(&db).await;
    let keyring = keyring();
    context!(hr, db, keyring, company.hr);

    // Cancel: closed, membership suspended, sessions ended; the draft stays.
    let draft = drafts::create(&hr, &meta(), &draft_data(&company, "PH-C"))
        .await
        .unwrap();
    let space = open_space(&hr, draft.id, &[PrehireSection::Personal]).await;
    let person = join(&db, company.tenant, space.id).await;
    sqlx::query(
        "INSERT INTO sessions (token_hash, user_id, tenant_id, expires_at, mfa_verified) \
         VALUES (decode(repeat('cd', 32), 'hex'), $1, $2, now() + interval '1 hour', true)",
    )
    .bind(person.user_id.as_uuid())
    .bind(company.tenant.tenant_id.as_uuid())
    .execute(db.migrator())
    .await
    .unwrap();
    // A re-invite once he joined is refused.
    let error = prehire::invite(&hr, &meta(), draft.id, &sections(&[PrehireSection::Bank]))
        .await
        .err()
        .unwrap();
    assert_eq!(
        detail(&error),
        (ErrorCode::Conflict, "space", "ALREADY_JOINED")
    );
    let (tx, closed) = prehire::cancel(&hr, &meta(), draft.id).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(closed.status, PrehireStatus::Closed);
    let mut owner = db::testing::owner_tenant_tx(db.migrator(), &company.tenant)
        .await
        .unwrap();
    let status: String = sqlx::query_scalar("SELECT status FROM user_memberships WHERE id = $1")
        .bind(person.membership_id)
        .fetch_one(&mut *owner)
        .await
        .unwrap();
    owner.commit().await.unwrap();
    assert_eq!(status, "suspended");
    let live: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM sessions WHERE user_id = $1 AND revoked_at IS NULL",
    )
    .bind(person.user_id.as_uuid())
    .fetch_one(db.migrator())
    .await
    .unwrap();
    assert_eq!(live, 0);
    context!(me, db, keyring, person);
    assert_eq!(own::get(&me).await.unwrap_err().code, ErrorCode::NotFound);

    // A new space for the same draft; the person joins; the draft ends its 30 days but stays live.
    let space = open_space(&hr, draft.id, &[PrehireSection::Personal]).await;
    let hire = join(&db, company.tenant, space.id).await;
    let mut tx = db.app_user().begin_tenant(&company.tenant).await.unwrap();
    sqlx::query("UPDATE employee_drafts SET expires_at = now() - interval '1 day' WHERE id = $1")
        .bind(draft.id)
        .execute(&mut *tx)
        .await
        .unwrap();
    assert_eq!(drafts::clean(&mut tx).await.unwrap(), 0);
    tx.commit().await.unwrap();
    let current = drafts::get(&hr, draft.id).await.unwrap();

    // Finished: HIRED, membership kind member (no role), linked to the new employee.
    let employee = drafts::finish(
        &hr,
        &meta(),
        draft.id,
        &EmployeeDraftFinish {
            version: current.version,
        },
    )
    .await
    .unwrap();
    // Tenant tables: FORCE RLS applies to the owner too, so these reads run in the company's context.
    let mut owner = db::testing::owner_tenant_tx(db.migrator(), &company.tenant)
        .await
        .unwrap();
    let (kind, roles): (String, i64) = sqlx::query_as(
        "SELECT m.kind, (SELECT count(*) FROM membership_roles r WHERE r.membership_id = m.id) \
         FROM user_memberships m WHERE m.id = $1",
    )
    .bind(hire.membership_id)
    .fetch_one(&mut *owner)
    .await
    .unwrap();
    assert_eq!((kind.as_str(), roles), ("member", 0));
    let linked: Option<Uuid> =
        sqlx::query_scalar("SELECT membership_id FROM employees WHERE id = $1")
            .bind(employee.id)
            .fetch_one(&mut *owner)
            .await
            .unwrap();
    assert_eq!(linked, Some(hire.membership_id));
    let (status, employee_id, draft_id): (String, Option<Uuid>, Option<Uuid>) =
        sqlx::query_as("SELECT status, employee_id, draft_id FROM prehire_spaces WHERE id = $1")
            .bind(space.id)
            .fetch_one(&mut *owner)
            .await
            .unwrap();
    owner.commit().await.unwrap();
    assert_eq!(
        (status.as_str(), employee_id, draft_id),
        ("HIRED", Some(employee.id), None)
    );
    db.drop_database().await;
}

#[tokio::test]
async fn an_inviter_who_loses_access_loses_his_open_invitations_and_kinds_hold() {
    let db = TestDb::create().await;
    let company = company(&db).await;
    let tenant = company.tenant;
    let admin = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
    let invite = |email: &'static str, by: Uuid| {
        let db = &db;
        async move {
            let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
            let id: Uuid = sqlx::query_scalar(
                "INSERT INTO user_invites (tenant_id, email, role_codes, token_hash, expires_at, invited_by_membership_id) \
                 VALUES ($1, $2, ARRAY['employee'], sha256(convert_to($2, 'UTF8')), now() + interval '1 hour', $3) RETURNING id",
            )
            .bind(tenant.tenant_id.as_uuid())
            .bind(email)
            .bind(by)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            tx.commit().await.unwrap();
            id
        }
    };
    let revoked = |id: Uuid| {
        let db = &db;
        async move {
            scalar_i64(
                db,
                tenant,
                "SELECT count(*) FROM user_invites WHERE id = $1 AND revoked_at IS NOT NULL",
                id,
            )
            .await
                == 1
        }
    };
    // Deactivated: his open invitations are revoked; another inviter's stay open.
    let his = invite("a@example.test", admin.membership_id).await;
    let theirs = invite("b@example.test", company.hr.membership_id).await;
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    sqlx::query("UPDATE user_memberships SET status = 'suspended' WHERE id = $1")
        .bind(admin.membership_id)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert!(revoked(his).await);
    assert!(!revoked(theirs).await);
    // A role taken away: the same.
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    sqlx::query("DELETE FROM membership_roles WHERE membership_id = $1")
        .bind(company.hr.membership_id)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert!(revoked(theirs).await);

    // A pre-hire membership holds no role, and a member never becomes pre-hire.
    let keyring = keyring();
    let hr = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::HrAdmin).await;
    context!(ctx, db, keyring, hr);
    let draft = drafts::create(&ctx, &meta(), &draft_data(&company, "PH-K"))
        .await
        .unwrap();
    let space = open_space(&ctx, draft.id, &[PrehireSection::Personal]).await;
    let person = join(&db, tenant, space.id).await;
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let refused = sqlx::query(
        "INSERT INTO membership_roles (tenant_id, membership_id, role_code) VALUES ($1, $2, 'employee')",
    )
    .bind(tenant.tenant_id.as_uuid())
    .bind(person.membership_id)
    .execute(&mut *tx)
    .await
    .unwrap_err();
    assert_eq!(
        db::DbError::from(refused).sqlstate().as_deref(),
        Some("42501")
    );
    drop(tx);
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let refused = sqlx::query("UPDATE user_memberships SET kind = 'prehire' WHERE id = $1")
        .bind(hr.membership_id)
        .execute(&mut *tx)
        .await
        .unwrap_err();
    assert_eq!(
        db::DbError::from(refused).sqlstate().as_deref(),
        Some("42501")
    );
    drop(tx);
    db.drop_database().await;
}
