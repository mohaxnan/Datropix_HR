//! T-0264 S2: HR reviews a sent pre-hire file and publishes it, on a real PostgreSQL (TestDb, RLS,
//! real roles) with a synthetic key. Send back with a reason and send again; HR's own values never
//! reach the new hire; publish writes only the accepted sections (into the draft, the employee file
//! and his papers), links or drops his sign-in; a final space does not change (0096 trigger and
//! CHECKs); deleting a draft closes its space; another company and a member without the right reach
//! nothing. Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use access::testing::{member_with_role, tenant_with_roles};
use access::{
    AccessControl, Caller, DataScope, DefaultRole, Grants, GrantsFuture, Permission, Principal,
    Registry, RoleAccess,
};
use audit::RequestMeta;
use db::TenantTx;
use db::testing::TestDb;
use files::{FileAction, FileOwner};
use kernel::{AppError, CivilDate, ErrorCode, TenantContext, UserId};
use people::Ctx;
use people::drafts::{self, EmployeeDraftData};
use people::emergency::{EmergencyContactInput, EmergencyRelationship};
use people::employees::{self, Gender};
use people::home::NationalAddress;
use people::prehire::form::{self, PrehireFormFieldInput, PrehireFormInput, PrehirePaperType};
use people::prehire::own::{self, PrehirePrivacyInput, PrehireSaveInput, PrehireSubmitInput};
use people::prehire::papers::{self, HirePapers};
use people::prehire::review::{
    self, PrehirePublishInput, PrehireReturnInput, PrehireReview, PrehireSectionInput,
    PrehireSignIn,
};
use people::prehire::{
    self, PRIVACY_NOTICE_VERSION, PrehireData, PrehireInviteInput, PrehireSection, PrehireStatus,
};
use secrets::{Keyring, LocalKek};
use uuid::Uuid;

const REGISTRY: Registry = Registry::new(&[access::PERMISSIONS, people::PERMISSIONS]);
static ACCESS: RoleAccess = RoleAccess;
const IBAN: &str = "SA0380000000608010167519";

/// Every right of the company except the ones named (s750-1: an HR member without the
/// personal-data rights).
struct AllBut(&'static [Permission]);

impl AccessControl for AllBut {
    fn grants<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _principal: &'a Principal,
        permission: Permission,
    ) -> GrantsFuture<'a> {
        let allowed = !self.0.contains(&permission);
        Box::pin(async move {
            Ok(if allowed {
                Grants::new([DataScope::All])
            } else {
                Grants::none()
            })
        })
    }
}
static NO_PERSONAL: AllBut = AllBut(&[people::PERSONAL_READ, people::PERSONAL_WRITE]);
static NO_PERSONAL_WRITE: AllBut = AllBut(&[people::PERSONAL_WRITE]);
static NO_EMPLOYEE_WRITE: AllBut = AllBut(&[people::EMPLOYEE_WRITE]);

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

/// The company's form: a name, the personal e-mail, the national address, the IBAN, emergency
/// contacts, and one paper.
async fn set_form(ctx: &Ctx<'_>) {
    let field = |code: &str, required: bool| PrehireFormFieldInput {
        code: code.into(),
        required,
    };
    form::update(
        ctx,
        &meta(),
        &PrehireFormInput {
            fields: vec![
                field("first_name_ar", true),
                field("personal_email", false),
                field("national_address", false),
                field("iban", true),
                field("emergency_contacts", false),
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
}

const ALL_ASKED: [PrehireSection; 5] = [
    PrehireSection::Personal,
    PrehireSection::Address,
    PrehireSection::Bank,
    PrehireSection::EmergencyContacts,
    PrehireSection::Papers,
];

async fn open_space(ctx: &Ctx<'_>, draft: Uuid) -> prehire::PrehireSpace {
    let input = PrehireInviteInput {
        email: "unused-here@example.test".into(),
        sections: ALL_ASKED.to_vec(),
    };
    let (tx, space) = prehire::invite(ctx, &meta(), draft, &input).await.unwrap();
    tx.commit().await.unwrap();
    space
}

/// What the accept door does for a pre-hire invitation (see prehire_db.rs).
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

/// A checked file of a paper.
async fn clean_file(db: &TestDb, tenant: TenantContext, paper: Uuid, by: Uuid) -> Uuid {
    let mut owner = db::testing::owner_tenant_tx(db.migrator(), &tenant)
        .await
        .unwrap();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO files (tenant_id, owner_type, owner_id, file_name, content_type, size_bytes, sha256, \
         uploaded_by_membership_id, status, uploaded_at, scanned_at, scanner) VALUES ($1, 'prehire_paper', $2, \
         'synthetic.pdf', 'application/pdf', 10, decode(repeat('ab', 32), 'hex'), $3, 'CLEAN', now(), now(), \
         'test') RETURNING id",
    )
    .bind(tenant.tenant_id.as_uuid())
    .bind(paper)
    .bind(by)
    .fetch_one(&mut *owner)
    .await
    .unwrap();
    owner.commit().await.unwrap();
    id
}

fn his_entries() -> PrehireData {
    PrehireData {
        first_name_ar: Some("سارة".into()),
        personal_email: Some("own-address@example.test".into()),
        national_address: Some(NationalAddress {
            city: Some("Riyadh".into()),
            ..NationalAddress::default()
        }),
        iban: Some(IBAN.into()),
        emergency_contacts: Some(vec![EmergencyContactInput {
            name: "قريب".into(),
            relationship: EmergencyRelationship::Sibling,
            phone: "0500000001".into(),
            second_phone: None,
            call_order: 1,
        }]),
        ..PrehireData::default()
    }
}

/// The person accepts the notice, saves `data`, adds a checked file to every paper and sends.
async fn fill_and_send(db: &TestDb, ctx: &Ctx<'_>, person: Principal, data: PrehireData) {
    let mut mine = own::get(ctx).await.unwrap();
    if mine.space.privacy_accepted_version.is_none() {
        mine = own::accept_privacy(
            ctx,
            &meta(),
            &PrehirePrivacyInput {
                version: PRIVACY_NOTICE_VERSION.into(),
            },
        )
        .await
        .unwrap();
    }
    let saved = own::save(
        ctx,
        &meta(),
        &PrehireSaveInput {
            version: mine.space.version,
            data,
        },
    )
    .await
    .unwrap();
    for paper in &saved.space.papers {
        if paper.files.usable == 0 {
            clean_file(db, person.tenant, paper.id, person.membership_id).await;
        }
    }
    own::submit(
        ctx,
        &meta(),
        &PrehireSubmitInput {
            version: saved.space.version,
        },
    )
    .await
    .unwrap();
}

fn section_of(review: &PrehireReview, section: PrehireSection) -> &review::PrehireSectionReview {
    review
        .sections
        .iter()
        .find(|item| item.section == section)
        .unwrap()
}

async fn decide(
    ctx: &Ctx<'_>,
    draft: Uuid,
    section: PrehireSection,
    version: i32,
    data: Option<PrehireData>,
) -> PrehireReview {
    review::decide(
        ctx,
        &meta(),
        draft,
        section,
        &PrehireSectionInput {
            version,
            accepted: true,
            data,
        },
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn a_file_sent_back_is_sent_again_and_hr_edits_never_reach_the_new_hire() {
    let db = TestDb::create().await;
    let company = company(&db).await;
    let keyring = keyring();
    context!(hr, db, keyring, company.hr);
    set_form(&hr).await;
    let draft = drafts::create(&hr, &meta(), &draft_data(&company, "PR-1"))
        .await
        .unwrap();
    let space = open_space(&hr, draft.id).await;
    let person = join(&db, company.tenant, space.id).await;
    context!(me, db, keyring, person);

    // Nothing to review before he sends.
    let error = review::get(&hr, &meta(), draft.id).await.unwrap_err();
    assert_eq!(
        detail(&error),
        (ErrorCode::Conflict, "space", "NOT_SUBMITTED")
    );
    fill_and_send(&db, &me, person, his_entries()).await;

    // His values beside the draft's; nothing accepted yet.
    let first = review::get(&hr, &meta(), draft.id).await.unwrap();
    assert_eq!(first.space.status, PrehireStatus::Submitted);
    assert_eq!(first.submitted.first_name_ar.as_deref(), Some("سارة"));
    assert_eq!(first.draft.first_name_ar.as_deref(), Some("موظف"));
    assert_eq!(first.draft.personal_email, None);
    assert_eq!(first.reviewed, first.submitted);
    assert!(
        first
            .sections
            .iter()
            .all(|item| !item.accepted && !item.edited)
    );

    // HR's own IBAN: validated like his, kept apart, never shown to him.
    let wrong = review::decide(
        &hr,
        &meta(),
        draft.id,
        PrehireSection::Bank,
        &PrehireSectionInput {
            version: first.space.version,
            accepted: true,
            data: Some(PrehireData {
                mobile: Some("0500000000".into()),
                ..PrehireData::default()
            }),
        },
    )
    .await
    .unwrap_err();
    assert_eq!(
        detail(&wrong),
        (ErrorCode::ValidationFailed, "mobile", "NOT_ON_FORM")
    );
    let hr_iban = "SA4420000001234567891234";
    let edited = decide(
        &hr,
        draft.id,
        PrehireSection::Bank,
        first.space.version,
        Some(PrehireData {
            iban: Some(hr_iban.into()),
            ..PrehireData::default()
        }),
    )
    .await;
    let bank = section_of(&edited, PrehireSection::Bank);
    assert!(bank.accepted && bank.edited);
    assert_eq!(bank.changed_fields, ["iban"]);
    // HR sees both masked to the last 4 (T-0116 s818-1); his own view keeps his whole value.
    assert_eq!(
        edited.reviewed.iban.as_deref(),
        Some("********************1234")
    );
    assert_eq!(
        edited.submitted.iban.as_deref(),
        Some("********************7519")
    );
    // The mask sent back unchanged keeps HR's value; the section stays edited.
    let echoed = decide(
        &hr,
        draft.id,
        PrehireSection::Bank,
        edited.space.version,
        Some(PrehireData {
            iban: edited.reviewed.iban.clone(),
            ..PrehireData::default()
        }),
    )
    .await;
    assert_eq!(echoed.reviewed.iban, edited.reviewed.iban);
    assert_eq!(
        section_of(&echoed, PrehireSection::Bank).changed_fields,
        ["iban"]
    );
    let edited = echoed;
    let mine = own::get(&me).await.unwrap();
    assert_eq!(mine.data.iban.as_deref(), Some(IBAN));
    assert!(mine.returned.is_none());
    // At rest HR's value is ciphertext.
    let mut owner = db::testing::owner_tenant_tx(db.migrator(), &company.tenant)
        .await
        .unwrap();
    let stored: Vec<u8> = sqlx::query_scalar("SELECT review_enc FROM prehire_spaces WHERE id = $1")
        .bind(space.id)
        .fetch_one(&mut *owner)
        .await
        .unwrap();
    owner.commit().await.unwrap();
    assert!(
        !stored
            .windows(hr_iban.len())
            .any(|part| part == hr_iban.as_bytes())
    );

    // An old version, a section not asked, papers edited, an empty reason: refused.
    let stale = review::decide(
        &hr,
        &meta(),
        draft.id,
        PrehireSection::Personal,
        &PrehireSectionInput {
            version: first.space.version,
            accepted: true,
            data: None,
        },
    )
    .await
    .unwrap_err();
    assert_eq!(detail(&stale), (ErrorCode::Conflict, "version", "CHANGED"));
    let not_asked = review::decide(
        &hr,
        &meta(),
        draft.id,
        PrehireSection::Dependants,
        &PrehireSectionInput {
            version: edited.space.version,
            accepted: true,
            data: None,
        },
    )
    .await
    .unwrap_err();
    assert_eq!(
        detail(&not_asked),
        (ErrorCode::ValidationFailed, "section", "NOT_ASKED")
    );
    let papers_edit = review::decide(
        &hr,
        &meta(),
        draft.id,
        PrehireSection::Papers,
        &PrehireSectionInput {
            version: edited.space.version,
            accepted: true,
            data: Some(PrehireData::default()),
        },
    )
    .await
    .unwrap_err();
    assert_eq!(
        detail(&papers_edit),
        (ErrorCode::ValidationFailed, "data", "NOT_EDITABLE")
    );
    let blank = review::send_back(
        &hr,
        &meta(),
        draft.id,
        &PrehireReturnInput {
            version: edited.space.version,
            reason: "   ".into(),
        },
    )
    .await
    .unwrap_err();
    assert_eq!(
        detail(&blank),
        (ErrorCode::ValidationFailed, "reason", "REQUIRED")
    );

    // Sent back: OPEN again, HR's review gone, he reads the reason and sends again.
    let reason = "الآيبان لا يطابق خطاب البنك";
    let back = review::send_back(
        &hr,
        &meta(),
        draft.id,
        &PrehireReturnInput {
            version: edited.space.version,
            reason: reason.into(),
        },
    )
    .await
    .unwrap();
    assert_eq!(back.status, PrehireStatus::Open);
    assert!(back.returned_at.is_some());
    let mine = own::get(&me).await.unwrap();
    assert_eq!(mine.returned.as_ref().unwrap().reason, reason);
    assert_eq!(mine.data.iban.as_deref(), Some(IBAN));
    let mut owner = db::testing::owner_tenant_tx(db.migrator(), &company.tenant)
        .await
        .unwrap();
    let (accepted, review_enc): (Vec<String>, Option<Vec<u8>>) =
        sqlx::query_as("SELECT accepted_sections, review_enc FROM prehire_spaces WHERE id = $1")
            .bind(space.id)
            .fetch_one(&mut *owner)
            .await
            .unwrap();
    owner.commit().await.unwrap();
    assert!(accepted.is_empty() && review_enc.is_none());
    let again = PrehireData {
        iban: Some(hr_iban.into()),
        ..his_entries()
    };
    fill_and_send(&db, &me, person, again).await;
    let second = review::get(&hr, &meta(), draft.id).await.unwrap();
    assert_eq!(
        second.submitted.iban.as_deref(),
        Some("********************1234")
    );
    assert!(
        second
            .sections
            .iter()
            .all(|item| !item.accepted && !item.edited)
    );
    // While sent, he sees no reason any more.
    assert!(own::get(&me).await.unwrap().returned.is_none());

    // Published with nothing accepted and his sign-in dropped: the employee is the draft's, his
    // access ends, nothing of his reaches the file.
    let employee = review::publish(
        &hr,
        &meta(),
        draft.id,
        &PrehirePublishInput {
            version: second.space.version,
            draft_version: second.draft_version,
            sign_in: PrehireSignIn::Drop,
        },
    )
    .await
    .unwrap();
    assert_eq!(employee.first_name_ar, "موظف");
    assert_eq!(employee.iban, None);
    assert_eq!(own::get(&me).await.unwrap_err().code, ErrorCode::NotFound);
    let mut owner = db::testing::owner_tenant_tx(db.migrator(), &company.tenant)
        .await
        .unwrap();
    let (kind, status): (String, String) =
        sqlx::query_as("SELECT kind, status FROM user_memberships WHERE id = $1")
            .bind(person.membership_id)
            .fetch_one(&mut *owner)
            .await
            .unwrap();
    let linked: Option<Uuid> =
        sqlx::query_scalar("SELECT membership_id FROM employees WHERE id = $1")
            .bind(employee.id)
            .fetch_one(&mut *owner)
            .await
            .unwrap();
    owner.commit().await.unwrap();
    assert_eq!((kind.as_str(), status.as_str()), ("prehire", "suspended"));
    assert_eq!(linked, None);
    db.drop_database().await;
}

#[tokio::test]
async fn publish_writes_only_the_accepted_sections_and_moves_the_papers() {
    let db = TestDb::create().await;
    let company = company(&db).await;
    let keyring = keyring();
    context!(hr, db, keyring, company.hr);
    set_form(&hr).await;
    let draft = drafts::create(&hr, &meta(), &draft_data(&company, "PR-2"))
        .await
        .unwrap();
    let space = open_space(&hr, draft.id).await;
    let person = join(&db, company.tenant, space.id).await;
    context!(me, db, keyring, person);
    fill_and_send(&db, &me, person, his_entries()).await;
    let paper = own::get(&me).await.unwrap().space.papers[0].id;

    let start = review::get(&hr, &meta(), draft.id).await.unwrap();
    // PERSONAL with HR's spelling of his name; ADDRESS, contacts and papers as sent; BANK not accepted.
    let step = decide(
        &hr,
        draft.id,
        PrehireSection::Personal,
        start.space.version,
        Some(PrehireData {
            first_name_ar: Some("سارة م".into()),
            personal_email: Some("own-address@example.test".into()),
            ..PrehireData::default()
        }),
    )
    .await;
    let step = decide(
        &hr,
        draft.id,
        PrehireSection::Address,
        step.space.version,
        None,
    )
    .await;
    let step = decide(
        &hr,
        draft.id,
        PrehireSection::EmergencyContacts,
        step.space.version,
        None,
    )
    .await;
    let step = decide(
        &hr,
        draft.id,
        PrehireSection::Papers,
        step.space.version,
        None,
    )
    .await;
    assert!(!section_of(&step, PrehireSection::Bank).accepted);

    // A member without the right that owns drafts cannot publish.
    let member = member_with_role(
        db.migrator(),
        db.app_user(),
        company.tenant,
        DefaultRole::Employee,
    )
    .await;
    context!(plain, db, keyring, member);
    let input = PrehirePublishInput {
        version: step.space.version,
        draft_version: step.draft_version,
        sign_in: PrehireSignIn::Link,
    };
    assert_eq!(
        review::publish(&plain, &meta(), draft.id, &input)
            .await
            .unwrap_err()
            .code,
        ErrorCode::Forbidden
    );

    let employee = review::publish(&hr, &meta(), draft.id, &input)
        .await
        .unwrap();
    // Into the draft (and the employee): HR's spelling; the IBAN was not accepted.
    assert_eq!(employee.first_name_ar, "سارة م");
    assert_eq!(employee.iban, None);
    let stored = employees::get(&hr, employee.id).await.unwrap();
    assert_eq!(stored.first_name_ar, "سارة م");
    // Into the file through the people write paths.
    let home = people::home::get(&hr, &meta(), employee.id).await.unwrap();
    assert_eq!(
        home.personal_email.as_deref(),
        Some("own-address@example.test")
    );
    assert_eq!(
        home.national_address
            .and_then(|address| address.city)
            .as_deref(),
        Some("Riyadh")
    );
    let contacts = people::emergency::list(&hr, &meta(), employee.id)
        .await
        .unwrap();
    assert_eq!(contacts.items.len(), 1);
    // His paper is now a paper of the employee file.
    let listed = papers::of_employee(&hr, employee.id).await.unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!((listed[0].id, listed[0].files.usable), (paper, 1));
    let mut owner = db::testing::owner_tenant_tx(db.migrator(), &company.tenant)
        .await
        .unwrap();
    let left: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM files WHERE owner_type = 'prehire_paper' AND owner_id = $1",
    )
    .bind(paper)
    .fetch_one(&mut *owner)
    .await
    .unwrap();
    let (status, published, kind): (String, bool, String) = sqlx::query_as(
        "SELECT s.status, s.published_at IS NOT NULL, m.kind FROM prehire_spaces s \
         JOIN user_memberships m ON m.id = s.membership_id WHERE s.id = $1",
    )
    .bind(space.id)
    .fetch_one(&mut *owner)
    .await
    .unwrap();
    let linked: Option<Uuid> =
        sqlx::query_scalar("SELECT membership_id FROM employees WHERE id = $1")
            .bind(employee.id)
            .fetch_one(&mut *owner)
            .await
            .unwrap();
    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE action = 'people.prehire.publish' AND entity_id = $1",
    )
    .bind(space.id)
    .fetch_one(&mut *owner)
    .await
    .unwrap();
    owner.commit().await.unwrap();
    assert_eq!(left, 0);
    assert_eq!(
        (status.as_str(), published, kind.as_str()),
        ("HIRED", true, "member")
    );
    assert_eq!(linked, Some(person.membership_id));
    assert_eq!(audited, 1);

    // The employee file's rights now: HR opens, nobody adds; the new hire no longer reaches it.
    let mut tx = db.app_user().begin_tenant(&company.tenant).await.unwrap();
    let hr_caller = Caller {
        principal: company.hr,
        access: &ACCESS,
    };
    HirePapers
        .authorize(&mut tx, &hr_caller, paper, FileAction::Open)
        .await
        .unwrap();
    let error = HirePapers
        .authorize(&mut tx, &hr_caller, paper, FileAction::Attach)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    // s750-3: a second check of a paper is HR's work on the file (as before the hire): it needs the
    // write right; reading alone still opens the paper.
    HirePapers
        .authorize(&mut tx, &hr_caller, paper, FileAction::CheckAgain)
        .await
        .unwrap();
    let reader = Caller {
        principal: company.hr,
        access: &NO_EMPLOYEE_WRITE,
    };
    HirePapers
        .authorize(&mut tx, &reader, paper, FileAction::Open)
        .await
        .unwrap();
    let error = HirePapers
        .authorize(&mut tx, &reader, paper, FileAction::CheckAgain)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    let own_caller = Caller {
        principal: person,
        access: &ACCESS,
    };
    let error = papers::PrehirePapers
        .authorize(&mut tx, &own_caller, paper, FileAction::Open)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    tx.commit().await.unwrap();
    // The files trigger allows only that hand-over: never back, never to another record.
    for sql in [
        "UPDATE files SET owner_type = 'prehire_paper' WHERE owner_id = $1",
        "UPDATE files SET owner_id = gen_random_uuid() WHERE owner_id = $1",
    ] {
        let mut tx = db.app_user().begin_tenant(&company.tenant).await.unwrap();
        let error = sqlx::query(sql)
            .bind(paper)
            .execute(&mut *tx)
            .await
            .unwrap_err();
        drop(tx);
        assert_eq!(
            db::DbError::from(error).sqlstate().as_deref(),
            Some("23514"),
            "{sql}"
        );
    }
    db.drop_database().await;
}

#[tokio::test]
async fn a_final_space_does_not_change_and_a_deleted_draft_closes_its_space() {
    let db = TestDb::create().await;
    let company = company(&db).await;
    let keyring = keyring();
    context!(hr, db, keyring, company.hr);
    set_form(&hr).await;
    let tenant = company.tenant;
    let refused = |sql: &'static str, id: Uuid| {
        let db = &db;
        async move {
            let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
            let error = sqlx::query(sql)
                .bind(id)
                .execute(&mut *tx)
                .await
                .unwrap_err();
            drop(tx);
            db::DbError::from(error).sqlstate()
        }
    };
    let allowed = |sql: &'static str, id: Uuid| {
        let db = &db;
        async move {
            let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
            sqlx::query(sql).bind(id).execute(&mut *tx).await.unwrap();
            tx.commit().await.unwrap();
        }
    };

    // OPEN: SUBMITTED needs its time and content (d720-2); no jump to a status that is not next.
    let draft = drafts::create(&hr, &meta(), &draft_data(&company, "PR-3"))
        .await
        .unwrap();
    let space = open_space(&hr, draft.id).await;
    assert_eq!(
        refused(
            "UPDATE prehire_spaces SET status = 'SUBMITTED' WHERE id = $1",
            space.id
        )
        .await
        .as_deref(),
        Some("23514")
    );

    // SUBMITTED: what he sent does not change.
    let person = join(&db, tenant, space.id).await;
    context!(me, db, keyring, person);
    fill_and_send(&db, &me, person, his_entries()).await;
    assert_eq!(
        refused(
            "UPDATE prehire_spaces SET submission_enc = NULL WHERE id = $1",
            space.id
        )
        .await
        .as_deref(),
        Some("42501")
    );
    assert_eq!(
        refused(
            "UPDATE prehire_spaces SET sections = '{BANK}' WHERE id = $1",
            space.id
        )
        .await
        .as_deref(),
        Some("42501")
    );

    // CLOSED (cancelled): final. Only the contents may be emptied (the retention purge).
    let (tx, closed) = prehire::cancel(&hr, &meta(), draft.id).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(closed.status, PrehireStatus::Closed);
    for sql in [
        "UPDATE prehire_spaces SET status = 'OPEN', closed_at = NULL WHERE id = $1",
        "UPDATE prehire_spaces SET version = version + 1 WHERE id = $1",
        "UPDATE prehire_spaces SET accepted_sections = '{BANK}' WHERE id = $1",
    ] {
        assert_eq!(
            refused(sql, space.id).await.as_deref(),
            Some("42501"),
            "{sql}"
        );
    }
    allowed(
        "UPDATE prehire_spaces SET submission_enc = NULL WHERE id = $1",
        space.id,
    )
    .await;

    // d720-3: a draft deleted on any path closes its live space and revokes its open invitation.
    let second = drafts::create(&hr, &meta(), &draft_data(&company, "PR-4"))
        .await
        .unwrap();
    let live = open_space(&hr, second.id).await;
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    let invite: Uuid = sqlx::query_scalar(
        "INSERT INTO user_invites (tenant_id, email, role_codes, token_hash, expires_at, invited_by_membership_id, \
         kind, prehire_space_id) VALUES ($1, 'later@example.test', '{}', sha256('synthetic-pr4'::bytea), \
         now() + interval '1 hour', $2, 'prehire', $3) RETURNING id",
    )
    .bind(tenant.tenant_id.as_uuid())
    .bind(company.hr.membership_id)
    .bind(live.id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query("DELETE FROM employee_drafts WHERE id = $1")
        .bind(second.id)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let mut owner = db::testing::owner_tenant_tx(db.migrator(), &tenant)
        .await
        .unwrap();
    let (status, draft_id): (String, Option<Uuid>) =
        sqlx::query_as("SELECT status, draft_id FROM prehire_spaces WHERE id = $1")
            .bind(live.id)
            .fetch_one(&mut *owner)
            .await
            .unwrap();
    let revoked: bool =
        sqlx::query_scalar("SELECT revoked_at IS NOT NULL FROM user_invites WHERE id = $1")
            .bind(invite)
            .fetch_one(&mut *owner)
            .await
            .unwrap();
    owner.commit().await.unwrap();
    assert_eq!((status.as_str(), draft_id, revoked), ("CLOSED", None, true));
    db.drop_database().await;
}

#[tokio::test]
async fn another_company_and_a_member_without_the_right_reach_no_review() {
    let db = TestDb::create().await;
    let a = company(&db).await;
    let b = company(&db).await;
    let keyring = keyring();
    context!(hr_a, db, keyring, a.hr);
    context!(hr_b, db, keyring, b.hr);
    set_form(&hr_a).await;
    let draft = drafts::create(&hr_a, &meta(), &draft_data(&a, "PR-A"))
        .await
        .unwrap();
    let space = open_space(&hr_a, draft.id).await;
    let person = join(&db, a.tenant, space.id).await;
    context!(me, db, keyring, person);
    fill_and_send(&db, &me, person, his_entries()).await;
    let current = review::get(&hr_a, &meta(), draft.id).await.unwrap();
    let section = PrehireSectionInput {
        version: current.space.version,
        accepted: true,
        data: None,
    };
    let back = PrehireReturnInput {
        version: current.space.version,
        reason: "x".into(),
    };
    let publish = PrehirePublishInput {
        version: current.space.version,
        draft_version: current.draft_version,
        sign_in: PrehireSignIn::Link,
    };
    for result in [
        review::get(&hr_b, &meta(), draft.id).await.map(|_| ()),
        review::decide(&hr_b, &meta(), draft.id, PrehireSection::Bank, &section)
            .await
            .map(|_| ()),
        review::send_back(&hr_b, &meta(), draft.id, &back)
            .await
            .map(|_| ()),
        review::publish(&hr_b, &meta(), draft.id, &publish)
            .await
            .map(|_| ()),
    ] {
        assert_eq!(result.unwrap_err().code, ErrorCode::NotFound);
    }
    // The new hire himself and an employee have no HR side.
    let employee = member_with_role(
        db.migrator(),
        db.app_user(),
        a.tenant,
        DefaultRole::Employee,
    )
    .await;
    context!(plain, db, keyring, employee);
    for ctx in [&me, &plain] {
        assert_eq!(
            review::get(ctx, &meta(), draft.id).await.unwrap_err().code,
            ErrorCode::Forbidden
        );
        assert_eq!(
            review::send_back(ctx, &meta(), draft.id, &back)
                .await
                .unwrap_err()
                .code,
            ErrorCode::Forbidden
        );
    }

    // Published in A: B neither lists the papers nor opens them.
    let hired = review::publish(&hr_a, &meta(), draft.id, &publish)
        .await
        .unwrap();
    assert_eq!(
        papers::of_employee(&hr_b, hired.id).await.unwrap_err().code,
        ErrorCode::NotFound
    );
    let paper = space.papers[0].id;
    let caller = Caller {
        principal: b.hr,
        access: &ACCESS,
    };
    let mut tx = db.app_user().begin_tenant(&b.tenant).await.unwrap();
    let error = HirePapers
        .authorize(&mut tx, &caller, paper, FileAction::Open)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    tx.commit().await.unwrap();
    db.drop_database().await;
}

#[tokio::test]
async fn private_fields_of_a_review_need_the_personal_rights_and_their_opening_is_audited() {
    let db = TestDb::create().await;
    let company = company(&db).await;
    let keyring = keyring();
    context!(hr, db, keyring, company.hr);
    set_form(&hr).await;
    let draft = drafts::create(&hr, &meta(), &draft_data(&company, "PR-P"))
        .await
        .unwrap();
    let space = open_space(&hr, draft.id).await;
    let person = join(&db, company.tenant, space.id).await;
    context!(me, db, keyring, person);
    fill_and_send(&db, &me, person, his_entries()).await;
    let current = review::get(&hr, &meta(), draft.id).await.unwrap();
    let accept = |data: Option<PrehireData>| PrehireSectionInput {
        version: current.space.version,
        accepted: true,
        data,
    };

    // People rights without the personal ones: his form has private fields, so no review.
    let caller = Caller {
        principal: company.hr,
        access: &NO_PERSONAL,
    };
    let no_personal = Ctx {
        database: db.app_user(),
        keyring: Some(&keyring),
        caller: &caller,
    };
    assert_eq!(
        review::get(&no_personal, &meta(), draft.id)
            .await
            .unwrap_err()
            .code,
        ErrorCode::Forbidden
    );
    assert_eq!(
        review::decide(
            &no_personal,
            &meta(),
            draft.id,
            PrehireSection::Bank,
            &accept(None)
        )
        .await
        .unwrap_err()
        .code,
        ErrorCode::Forbidden
    );

    // Reading but not writing personal data: he may accept a private section as sent, not with
    // HR's own values.
    let caller = Caller {
        principal: company.hr,
        access: &NO_PERSONAL_WRITE,
    };
    let reader = Ctx {
        database: db.app_user(),
        keyring: Some(&keyring),
        caller: &caller,
    };
    let edit = PrehireData {
        national_address: Some(NationalAddress {
            city: Some("Jeddah".into()),
            ..NationalAddress::default()
        }),
        ..PrehireData::default()
    };
    assert_eq!(
        review::decide(
            &reader,
            &meta(),
            draft.id,
            PrehireSection::Address,
            &accept(Some(edit))
        )
        .await
        .unwrap_err()
        .code,
        ErrorCode::Forbidden
    );
    let accepted = review::decide(
        &reader,
        &meta(),
        draft.id,
        PrehireSection::Address,
        &accept(None),
    )
    .await
    .unwrap();
    assert!(section_of(&accepted, PrehireSection::Address).accepted);

    // Every opening that showed private fields is on the space: the codes, never a value.
    let mut owner = db::testing::owner_tenant_tx(db.migrator(), &company.tenant)
        .await
        .unwrap();
    let views: Vec<String> = sqlx::query_scalar(
        "SELECT after_data::text FROM audit_events WHERE action = 'people.personal.view' \
         AND entity_id = $1",
    )
    .bind(space.id)
    .fetch_all(&mut *owner)
    .await
    .unwrap();
    owner.commit().await.unwrap();
    // HR's get, and the reader's accepted decision; the refused calls left nothing.
    assert_eq!(views.len(), 2);
    for text in &views {
        let after: serde_json::Value = serde_json::from_str(text).unwrap();
        assert_eq!(
            after["fields"],
            serde_json::json!(["personal_email", "national_address", "emergency_contacts"])
        );
        assert!(
            !text.contains("own-address") && !text.contains("Riyadh"),
            "{text}"
        );
    }
    db.drop_database().await;
}

/// T-0116 q818-1: HR reviews the identity numbers masked to the last 4; the masks sent back with HR's decision keep
/// the values (no change, no format refusal); publishing writes the whole numbers; the new hire's own form keeps his
/// own numbers whole (orch decision #818-3).
#[tokio::test]
async fn hr_reviews_identity_numbers_masked_and_the_masks_sent_back_keep_them() {
    let db = TestDb::create().await;
    let company = company(&db).await;
    let keyring = keyring();
    context!(hr, db, keyring, company.hr);
    let field = |code: &str| PrehireFormFieldInput {
        code: code.into(),
        required: true,
    };
    form::update(
        &hr,
        &meta(),
        &PrehireFormInput {
            fields: vec![
                field("first_name_ar"),
                field("national_id"),
                field("passport_number"),
            ],
            papers: vec![],
        },
    )
    .await
    .unwrap();
    let draft = drafts::create(&hr, &meta(), &draft_data(&company, "PR-9"))
        .await
        .unwrap();
    let (tx, space) = prehire::invite(
        &hr,
        &meta(),
        draft.id,
        &PrehireInviteInput {
            email: "unused-here@example.test".into(),
            sections: vec![PrehireSection::Personal],
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let person = join(&db, company.tenant, space.id).await;
    context!(me, db, keyring, person);
    let entries = PrehireData {
        first_name_ar: Some("سارة".into()),
        national_id: Some("1000000001".into()),
        passport_number: Some("A1234567".into()),
        ..PrehireData::default()
    };
    fill_and_send(&db, &me, person, entries).await;
    let mine = own::get(&me).await.unwrap();
    assert_eq!(mine.data.national_id.as_deref(), Some("1000000001"));
    assert_eq!(mine.data.passport_number.as_deref(), Some("A1234567"));

    let start = review::get(&hr, &meta(), draft.id).await.unwrap();
    for data in [&start.submitted, &start.reviewed, &start.draft] {
        assert_eq!(data.national_id.as_deref(), Some("******0001"));
    }
    assert_eq!(start.submitted.passport_number.as_deref(), Some("****4567"));
    // HR accepts with the masked values his screen holds: kept, nothing counted as changed.
    let decided = decide(
        &hr,
        draft.id,
        PrehireSection::Personal,
        start.space.version,
        Some(PrehireData {
            first_name_ar: start.submitted.first_name_ar.clone(),
            national_id: start.submitted.national_id.clone(),
            passport_number: start.submitted.passport_number.clone(),
            ..PrehireData::default()
        }),
    )
    .await;
    let personal = section_of(&decided, PrehireSection::Personal);
    assert!(personal.accepted);
    assert!(personal.changed_fields.is_empty(), "{personal:?}");
    assert_eq!(
        decided.reviewed.passport_number.as_deref(),
        Some("****4567")
    );

    let employee = review::publish(
        &hr,
        &meta(),
        draft.id,
        &PrehirePublishInput {
            version: decided.space.version,
            draft_version: decided.draft_version,
            sign_in: PrehireSignIn::Link,
        },
    )
    .await
    .unwrap();
    assert_eq!(employee.passport_number.as_deref(), Some("****4567"));
    // The whole numbers reached the employee.
    let shown = people::identity_numbers::reveal(
        &hr,
        &meta(),
        employee.id,
        &people::identity_numbers::IdentityNumberRevealInput {
            field: people::identity_numbers::IdentityNumberField::PassportNumber,
        },
    )
    .await
    .unwrap();
    assert_eq!(shown.value.as_deref(), Some("A1234567"));
}
