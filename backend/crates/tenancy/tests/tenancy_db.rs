//! tenancy services against a real PostgreSQL (db::testing harness, real `app_user` role + RLS).
//! Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use access::{
    AccessControl, Caller, DataScope, DenyAll, Grants, GrantsFuture, Permission, Principal,
};
use audit::RequestMeta;
use db::TenantTx;
use db::testing::TestDb;
use kernel::{CivilDate, ErrorCode, PageRequest, TenantContext, TenantId, UserId};
use serde_json::{Value, json};
use tenancy::legal_entities::{self, LegalEntityInput, LegalEntityStatus};
use tenancy::profile::{self, CompanyProfileUpdate};
use tenancy::settings::{self, SettingChange};
use tenancy::{flags, settings::MfaPolicy};
use uuid::Uuid;

/// Grants every permission (test double for the T-0094 implementation).
struct AllowAll;

impl AccessControl for AllowAll {
    fn grants<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _principal: &'a Principal,
        _permission: Permission,
    ) -> GrantsFuture<'a> {
        Box::pin(async { Ok(Grants::new([DataScope::All])) })
    }
}

/// Grants only the listed permissions (scope ALL).
struct Only(&'static [Permission]);

impl AccessControl for Only {
    fn grants<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _principal: &'a Principal,
        permission: Permission,
    ) -> GrantsFuture<'a> {
        let allowed = self.0.contains(&permission);
        Box::pin(async move {
            Ok(if allowed {
                Grants::new([DataScope::All])
            } else {
                Grants::none()
            })
        })
    }
}

async fn tenant(db: &TestDb, name: &str) -> Principal {
    let tenant_id = TenantId::generate();
    sqlx::query("INSERT INTO tenants (id, name_ar, name_en) VALUES ($1, $2, $2)")
        .bind(tenant_id.as_uuid())
        .bind(name)
        .execute(db.migrator())
        .await
        .unwrap();
    Principal {
        tenant: TenantContext { tenant_id },
        user_id: UserId::generate(),
        membership_id: Uuid::now_v7(),
    }
}

fn caller<'a>(principal: Principal, access: &'a dyn AccessControl) -> Caller<'a> {
    Caller { principal, access }
}

fn meta() -> RequestMeta {
    RequestMeta {
        request_id: Some(Uuid::now_v7()),
        ip: Some("192.0.2.10".parse().unwrap()),
    }
}

fn change(key: &str, value: Option<Value>) -> SettingChange {
    SettingChange {
        key: key.to_owned(),
        value,
    }
}

/// (action, entity_type, entity_id, before, after) of the tenant's audit rows, oldest first.
async fn audit_rows(
    db: &TestDb,
    principal: &Principal,
) -> Vec<(String, String, Option<Uuid>, Option<Value>, Option<Value>)> {
    let mut tx = db.app_user().begin_tenant(&principal.tenant).await.unwrap();
    let rows = sqlx::query_as(
        "SELECT action, entity_type, entity_id, before_data, after_data FROM audit_events \
         ORDER BY occurred_at, id",
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    rows
}

async fn stored_setting_count(db: &TestDb, principal: &Principal) -> i64 {
    let mut tx = db.app_user().begin_tenant(&principal.tenant).await.unwrap();
    let count = sqlx::query_scalar("SELECT count(*) FROM tenant_settings")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    count
}

fn entity_input(unified: &str) -> LegalEntityInput {
    LegalEntityInput {
        name_ar: "شركة تجريبية".into(),
        name_en: "Synthetic Trading Co.".into(),
        status: LegalEntityStatus::Active,
        unified_number: Some(unified.into()),
        cr_number: Some("1010000001".into()),
        cr_confirmed_on: CivilDate::from_ymd(2026, 3, 1),
        mhrsd_office_code: Some("10".into()),
        mhrsd_sequence: Some("123456".into()),
        gosi_registration_no: None,
        muqeem_establishment_no: None,
        payroll_bank_sarie_id: None,
        address_building_no: Some("1234".into()),
        address_street: None,
        address_district: None,
        address_city: Some("Riyadh".into()),
        address_postal_code: Some("12345".into()),
        address_additional_no: None,
        address_short: None,
        usual_daily_hours: None,
        bank_establishment_id: None,
    }
}

#[tokio::test]
async fn settings_have_defaults_and_updates_are_typed_validated_and_audited() {
    let db = TestDb::create().await;
    let owner = tenant(&db, "Synthetic A").await;
    let allow = AllowAll;
    let caller = caller(owner, &allow);

    let listed = settings::list_settings(db.app_user(), &caller)
        .await
        .unwrap();
    assert!(listed.iter().all(|s| s.is_default));
    assert!(listed.iter().all(|s| !s.key.starts_with("company.")));
    let timezone = listed.iter().find(|s| s.key == settings::TIMEZONE).unwrap();
    assert_eq!(timezone.value, json!("Asia/Riyadh"));

    let updated = settings::update_settings(
        db.app_user(),
        &caller,
        &meta(),
        &[
            change(settings::WEEKEND_DAYS, Some(json!([6, 7]))),
            change(settings::WEEK_START, Some(json!(1))),
            change(settings::MFA_POLICY, Some(json!("ALL_USERS"))),
            // Setting a default value stores nothing and audits nothing.
            change(settings::CURRENCY, Some(json!("SAR"))),
        ],
    )
    .await
    .unwrap();
    let weekend = updated
        .iter()
        .find(|s| s.key == settings::WEEKEND_DAYS)
        .unwrap();
    assert_eq!(
        (weekend.value.clone(), weekend.is_default),
        (json!([6, 7]), false)
    );
    assert_eq!(stored_setting_count(&db, &owner).await, 3);

    let mut tx = db.app_user().begin_tenant(&owner.tenant).await.unwrap();
    let typed = tenancy::current_settings(&mut tx).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(typed.weekend_days, [6, 7]);
    assert_eq!(typed.week_start, 1);
    assert_eq!(typed.mfa_policy, MfaPolicy::AllUsers);
    assert_eq!(typed.session_idle_minutes, 30);
    assert_eq!(typed.timezone, "Asia/Riyadh");

    let rows = audit_rows(&db, &owner).await;
    assert_eq!(rows.len(), 3, "one event per changed key: {rows:?}");
    assert_eq!(rows[0].0, "tenancy.setting.update");
    assert_eq!(rows[0].1, "tenant_setting");
    assert_eq!(rows[0].3, Some(json!({"work.weekend_days": [5, 6]})));
    assert_eq!(rows[0].4, Some(json!({"work.weekend_days": [6, 7]})));
    // A security setting change is a security alert (PR #180 N4).
    assert_eq!(rows[2].0, "security_alert.setting.update");
    assert_eq!(rows[2].4, Some(json!({"security.mfa_policy": "ALL_USERS"})));

    // Restore the default: the row goes, the change is audited.
    settings::update_settings(
        db.app_user(),
        &caller,
        &meta(),
        &[change(settings::MFA_POLICY, None)],
    )
    .await
    .unwrap();
    assert_eq!(stored_setting_count(&db, &owner).await, 2);
    let rows = audit_rows(&db, &owner).await;
    assert_eq!(
        rows.last().unwrap().4,
        Some(json!({"security.mfa_policy": "ADMINS"}))
    );

    // Invalid batch: nothing is written (all or nothing), the error names fields only.
    let error = settings::update_settings(
        db.app_user(),
        &caller,
        &meta(),
        &[
            change(settings::TIMEZONE, Some(json!("Europe/London"))),
            change(settings::SESSION_IDLE_MINUTES, Some(json!(9999))),
        ],
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::ValidationFailed);
    assert_eq!(error.details[0].field, "changes[1].value");
    assert_eq!(error.details[0].code, "OUT_OF_RANGE");
    assert_eq!(audit_rows(&db, &owner).await.len(), 4);
    let mut tx = db.app_user().begin_tenant(&owner.tenant).await.unwrap();
    assert_eq!(
        tenancy::current_settings(&mut tx).await.unwrap().timezone,
        "Asia/Riyadh"
    );
    tx.commit().await.unwrap();

    // Spec §13 G4 bounds through the service: the next value after the last allowed one is
    // OUT_OF_RANGE (idle 61 min, absolute 1441 min); nothing is written.
    let error = settings::update_settings(
        db.app_user(),
        &caller,
        &meta(),
        &[
            change(settings::SESSION_IDLE_MINUTES, Some(json!(61))),
            change(settings::SESSION_ABSOLUTE_MINUTES, Some(json!(1441))),
        ],
    )
    .await
    .unwrap_err();
    let fields: Vec<(&str, &str)> = error
        .details
        .iter()
        .map(|d| (d.field.as_str(), d.code.as_str()))
        .collect();
    assert_eq!(
        fields,
        [
            ("changes[0].value", "OUT_OF_RANGE"),
            ("changes[1].value", "OUT_OF_RANGE")
        ]
    );
    assert_eq!(audit_rows(&db, &owner).await.len(), 4);

    // The last allowed values are accepted and audited as security alerts.
    settings::update_settings(
        db.app_user(),
        &caller,
        &meta(),
        &[
            change(settings::SESSION_IDLE_MINUTES, Some(json!(60))),
            change(settings::SESSION_ABSOLUTE_MINUTES, Some(json!(1440))),
        ],
    )
    .await
    .unwrap();
    let mut tx = db.app_user().begin_tenant(&owner.tenant).await.unwrap();
    let typed = tenancy::current_settings(&mut tx).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        (typed.session_idle_minutes, typed.session_absolute_minutes),
        (60, 1440)
    );
    let rows = audit_rows(&db, &owner).await;
    assert_eq!(rows.len(), 6);
    assert!(
        rows[4..]
            .iter()
            .all(|r| r.0 == "security_alert.setting.update")
    );
    db.drop_database().await;
}

#[tokio::test]
async fn concurrent_settings_writers_cannot_break_cross_setting_rules() {
    // PR #180 QA #2: each change alone is valid against the defaults (week start 7, weekend
    // [5, 6]); together they make week start a weekend day. The per-tenant write lock makes
    // the second writer re-validate against the first one's commit.
    let db = TestDb::create().await;
    let owner = tenant(&db, "Synthetic Race").await;
    let allow = AllowAll;
    let (first, second) = (caller(owner, &allow), caller(owner, &allow));

    // Hold the tenant's settings write lock so both writers queue up behind it.
    let mut blocker = db.migrator().begin().await.unwrap();
    sqlx::query("SELECT pg_advisory_xact_lock($1, hashtext($2::uuid::text))")
        .bind(settings::SETTINGS_WRITE_LOCK_CLASS)
        .bind(owner.tenant.tenant_id.as_uuid())
        .execute(&mut *blocker)
        .await
        .unwrap();

    let weekend_meta = meta();
    let week_start_meta = meta();
    let weekend_change = [change(settings::WEEKEND_DAYS, Some(json!([5, 6, 1])))];
    let week_start_change = [change(settings::WEEK_START, Some(json!(1)))];
    let (a, b, queued) = tokio::join!(
        settings::update_settings(db.app_user(), &first, &weekend_meta, &weekend_change),
        settings::update_settings(db.app_user(), &second, &week_start_meta, &week_start_change),
        async {
            // Release only once both writers wait on the lock (without the lock they never do;
            // the race itself is then timing-dependent, so this is the deterministic check).
            let mut queued = false;
            for _ in 0..250 {
                let waiting: i64 = sqlx::query_scalar(
                    "SELECT count(*) FROM pg_locks WHERE locktype = 'advisory' AND NOT granted \
                     AND database = (SELECT oid FROM pg_database WHERE datname = current_database()) \
                     AND classid::bigint = $1",
                )
                .bind(i64::from(settings::SETTINGS_WRITE_LOCK_CLASS))
                .fetch_one(db.migrator())
                .await
                .unwrap();
                if waiting == 2 {
                    queued = true;
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
            blocker.commit().await.unwrap();
            queued
        }
    );

    assert!(
        queued,
        "both writers must wait on the tenant's settings write lock"
    );
    let outcomes = [a.is_ok(), b.is_ok()];
    assert_eq!(
        outcomes.iter().filter(|ok| **ok).count(),
        1,
        "exactly one writer wins: {outcomes:?}"
    );
    let error = a.err().or(b.err()).unwrap();
    assert_eq!(error.code, ErrorCode::ValidationFailed);

    let mut tx = db.app_user().begin_tenant(&owner.tenant).await.unwrap();
    let typed = tenancy::current_settings(&mut tx).await.unwrap();
    tx.commit().await.unwrap();
    assert!(
        !typed.weekend_days.contains(&typed.week_start),
        "week start {} is a weekend day {:?}",
        typed.week_start,
        typed.weekend_days
    );
    assert_eq!(audit_rows(&db, &owner).await.len(), 1);
    db.drop_database().await;
}

#[tokio::test]
async fn a_failed_audit_insert_rolls_the_mutation_back() {
    // T-0040 AC-A2: the change and its audit row commit together or not at all.
    let db = TestDb::create().await;
    let owner = tenant(&db, "Synthetic A").await;
    let allow = AllowAll;
    let caller = caller(owner, &allow);
    // An entity that exists before the sabotage, for the update case (PR #180 N2).
    let existing =
        legal_entities::create(db.app_user(), &caller, &meta(), &entity_input("7000000002"))
            .await
            .unwrap();
    // Test-only sabotage, as the table owner: every audit insert fails.
    sqlx::raw_sql(
        "CREATE FUNCTION test_fail_audit() RETURNS trigger LANGUAGE plpgsql AS \
         $$ BEGIN RAISE EXCEPTION 'forced audit failure'; END $$; \
         CREATE TRIGGER test_fail_audit BEFORE INSERT ON audit_events \
         FOR EACH ROW EXECUTE FUNCTION test_fail_audit();",
    )
    .execute(db.migrator())
    .await
    .unwrap();

    let error = settings::update_settings(
        db.app_user(),
        &caller,
        &meta(),
        &[change(settings::TIMEZONE, Some(json!("Asia/Dubai")))],
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::Internal);
    assert_eq!(
        stored_setting_count(&db, &owner).await,
        0,
        "setting rolled back"
    );

    let error =
        legal_entities::create(db.app_user(), &caller, &meta(), &entity_input("7000000001"))
            .await
            .unwrap_err();
    assert_eq!(error.code, ErrorCode::Internal);
    let page = legal_entities::list(
        db.app_user(),
        &caller,
        &PageRequest::new(None, None).unwrap(),
    )
    .await
    .unwrap();
    assert_eq!(
        page.items.iter().map(|e| e.id).collect::<Vec<_>>(),
        [existing.id],
        "legal entity create rolled back"
    );

    let mut changed = entity_input("7000000002");
    changed.status = LegalEntityStatus::Inactive;
    changed.name_en = "Synthetic Trading Co. (closed)".into();
    let error = legal_entities::update(db.app_user(), &caller, &meta(), existing.id, &changed)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Internal);
    let after = legal_entities::get(db.app_user(), &caller, existing.id)
        .await
        .unwrap();
    assert_eq!(
        (after.status, after.name_en, after.updated_at),
        (
            LegalEntityStatus::Active,
            existing.name_en.clone(),
            existing.updated_at
        ),
        "legal entity update rolled back"
    );

    let error = profile::update_profile(
        db.app_user(),
        &caller,
        &meta(),
        &CompanyProfileUpdate {
            display_name_ar: "اسم".into(),
            display_name_en: "Name".into(),
        },
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::Internal);
    assert_eq!(
        profile::get_profile(db.app_user(), &caller)
            .await
            .unwrap()
            .display_name_en,
        None
    );
    db.drop_database().await;
}

#[tokio::test]
async fn deny_all_refuses_every_service_before_touching_data() {
    let db = TestDb::create().await;
    let owner = tenant(&db, "Synthetic A").await;
    let deny = DenyAll;
    let caller = caller(owner, &deny);
    let page = PageRequest::new(None, None).unwrap();
    let forbidden = |code: ErrorCode| assert_eq!(code, ErrorCode::Forbidden);

    forbidden(
        settings::list_settings(db.app_user(), &caller)
            .await
            .unwrap_err()
            .code,
    );
    // Even an invalid request gets 403 first: a denied caller learns nothing about validation.
    forbidden(
        settings::update_settings(db.app_user(), &caller, &meta(), &[change("bad", None)])
            .await
            .unwrap_err()
            .code,
    );
    forbidden(
        flags::list_flags(db.app_user(), &caller)
            .await
            .unwrap_err()
            .code,
    );
    forbidden(
        profile::get_profile(db.app_user(), &caller)
            .await
            .unwrap_err()
            .code,
    );
    forbidden(
        profile::update_profile(
            db.app_user(),
            &caller,
            &meta(),
            &CompanyProfileUpdate {
                display_name_ar: "x".into(),
                display_name_en: "y".into(),
            },
        )
        .await
        .unwrap_err()
        .code,
    );
    forbidden(
        legal_entities::list(db.app_user(), &caller, &page)
            .await
            .unwrap_err()
            .code,
    );
    forbidden(
        legal_entities::get(db.app_user(), &caller, Uuid::now_v7())
            .await
            .unwrap_err()
            .code,
    );
    forbidden(
        legal_entities::create(db.app_user(), &caller, &meta(), &entity_input("7000000001"))
            .await
            .unwrap_err()
            .code,
    );
    forbidden(
        legal_entities::update(
            db.app_user(),
            &caller,
            &meta(),
            Uuid::now_v7(),
            &entity_input("7000000001"),
        )
        .await
        .unwrap_err()
        .code,
    );
    assert!(audit_rows(&db, &owner).await.is_empty());
    assert_eq!(stored_setting_count(&db, &owner).await, 0);

    // Read permission alone does not allow writes.
    let read_only = Only(&[tenancy::COMPANY_READ, tenancy::SETTINGS_READ]);
    let reader = Caller {
        principal: owner,
        access: &read_only,
    };
    assert!(
        settings::list_settings(db.app_user(), &reader)
            .await
            .is_ok()
    );
    forbidden(
        settings::update_settings(
            db.app_user(),
            &reader,
            &meta(),
            &[change(settings::TIMEZONE, Some(json!("Asia/Dubai")))],
        )
        .await
        .unwrap_err()
        .code,
    );
    db.drop_database().await;
}

#[tokio::test]
async fn legal_entities_crud_pagination_conflict_and_audit() {
    let db = TestDb::create().await;
    let owner = tenant(&db, "Synthetic A").await;
    let allow = AllowAll;
    let caller = caller(owner, &allow);

    let first =
        legal_entities::create(db.app_user(), &caller, &meta(), &entity_input("7000000001"))
            .await
            .unwrap();
    assert_eq!(first.mhrsd_establishment_no.as_deref(), Some("10-123456"));
    assert_eq!(first.payroll_iban_last4, None);
    let second =
        legal_entities::create(db.app_user(), &caller, &meta(), &entity_input("7000000002"))
            .await
            .unwrap();

    // Same UNN twice in one company: 409 on the field, nothing written.
    let error =
        legal_entities::create(db.app_user(), &caller, &meta(), &entity_input("7000000001"))
            .await
            .unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    assert_eq!(error.details[0].field, "unified_number");

    // Pagination: one per page, oldest first.
    let page1 = legal_entities::list(
        db.app_user(),
        &caller,
        &PageRequest::new(Some(1), None).unwrap(),
    )
    .await
    .unwrap();
    assert_eq!(
        page1.items.iter().map(|e| e.id).collect::<Vec<_>>(),
        [first.id]
    );
    assert!(page1.page.has_more());
    let cursor = page1.page.next_cursor().map(str::to_owned);
    let page2 = legal_entities::list(
        db.app_user(),
        &caller,
        &PageRequest::new(Some(1), cursor).unwrap(),
    )
    .await
    .unwrap();
    assert_eq!(
        page2.items.iter().map(|e| e.id).collect::<Vec<_>>(),
        [second.id]
    );
    assert!(!page2.page.has_more());

    // Deactivate + rename: the audit row holds only the changed fields.
    let mut changed = entity_input("7000000001");
    changed.status = LegalEntityStatus::Inactive;
    changed.name_en = "Synthetic Trading Co. (closed)".into();
    let updated = legal_entities::update(db.app_user(), &caller, &meta(), first.id, &changed)
        .await
        .unwrap();
    assert_eq!(updated.status, LegalEntityStatus::Inactive);
    assert!(updated.updated_at >= first.updated_at);
    // An identical replace changes nothing and writes no audit event.
    legal_entities::update(db.app_user(), &caller, &meta(), first.id, &changed)
        .await
        .unwrap();

    let rows = audit_rows(&db, &owner).await;
    let actions: Vec<&str> = rows.iter().map(|r| r.0.as_str()).collect();
    assert_eq!(
        actions,
        [
            "tenancy.legal_entity.create",
            "tenancy.legal_entity.create",
            "tenancy.legal_entity.update"
        ]
    );
    let update = &rows[2];
    assert_eq!(update.2, Some(first.id));
    assert_eq!(
        update.3,
        Some(json!({"status": "ACTIVE", "name_en": "Synthetic Trading Co."}))
    );
    assert_eq!(
        update.4,
        Some(json!({"status": "INACTIVE", "name_en": "Synthetic Trading Co. (closed)"}))
    );
    // The creation event carries the values, but never an IBAN field value.
    let created = rows[0].4.as_ref().unwrap();
    assert_eq!(created["unified_number"], json!("7000000001"));
    assert_eq!(created["payroll_iban_last4"], json!(audit::redact::CHANGED));

    // Unknown id: 404 for read and replace.
    let missing = Uuid::now_v7();
    assert_eq!(
        legal_entities::get(db.app_user(), &caller, missing)
            .await
            .unwrap_err()
            .code,
        ErrorCode::NotFound
    );
    assert_eq!(
        legal_entities::update(db.app_user(), &caller, &meta(), missing, &changed)
            .await
            .unwrap_err()
            .code,
        ErrorCode::NotFound
    );
    db.drop_database().await;
}

#[tokio::test]
async fn one_company_never_sees_or_changes_another_companys_data() {
    let db = TestDb::create().await;
    let a = tenant(&db, "Synthetic A").await;
    let b = tenant(&db, "Synthetic B").await;
    let allow = AllowAll;
    let (caller_a, caller_b) = (caller(a, &allow), caller(b, &allow));
    let page = PageRequest::new(None, None).unwrap();

    let entity = legal_entities::create(
        db.app_user(),
        &caller_a,
        &meta(),
        &entity_input("7000000001"),
    )
    .await
    .unwrap();
    settings::update_settings(
        db.app_user(),
        &caller_a,
        &meta(),
        &[change(settings::TIMEZONE, Some(json!("Asia/Dubai")))],
    )
    .await
    .unwrap();
    profile::update_profile(
        db.app_user(),
        &caller_a,
        &meta(),
        &CompanyProfileUpdate {
            display_name_ar: "أ".into(),
            display_name_en: "A".into(),
        },
    )
    .await
    .unwrap();

    // B: A's entity does not exist; the same UNN is free in B (per-company uniqueness, no oracle).
    assert!(
        legal_entities::list(db.app_user(), &caller_b, &page)
            .await
            .unwrap()
            .items
            .is_empty()
    );
    assert_eq!(
        legal_entities::get(db.app_user(), &caller_b, entity.id)
            .await
            .unwrap_err()
            .code,
        ErrorCode::NotFound
    );
    assert_eq!(
        legal_entities::update(
            db.app_user(),
            &caller_b,
            &meta(),
            entity.id,
            &entity_input("7000000009")
        )
        .await
        .unwrap_err()
        .code,
        ErrorCode::NotFound
    );
    legal_entities::create(
        db.app_user(),
        &caller_b,
        &meta(),
        &entity_input("7000000001"),
    )
    .await
    .unwrap();
    let timezone_b = settings::list_settings(db.app_user(), &caller_b)
        .await
        .unwrap()
        .into_iter()
        .find(|s| s.key == settings::TIMEZONE)
        .unwrap();
    assert_eq!(timezone_b.value, json!("Asia/Riyadh"));
    assert_eq!(
        profile::get_profile(db.app_user(), &caller_b)
            .await
            .unwrap()
            .display_name_en,
        None
    );

    // A is unchanged by B's work; each audit log holds only its own events.
    assert_eq!(
        legal_entities::get(db.app_user(), &caller_a, entity.id)
            .await
            .unwrap()
            .name_en,
        "Synthetic Trading Co."
    );
    assert_eq!(audit_rows(&db, &a).await.len(), 3);
    assert_eq!(audit_rows(&db, &b).await.len(), 1);
    db.drop_database().await;
}

#[tokio::test]
async fn company_profile_read_update_and_audit() {
    let db = TestDb::create().await;
    let owner = tenant(&db, "Synthetic A").await;
    let allow = AllowAll;
    let caller = caller(owner, &allow);

    let empty = profile::get_profile(db.app_user(), &caller).await.unwrap();
    assert_eq!((empty.display_name_ar, empty.display_name_en), (None, None));

    let update = CompanyProfileUpdate {
        display_name_ar: "  شركة تجريبية  ".into(),
        display_name_en: "Synthetic Co.".into(),
    };
    let saved = profile::update_profile(db.app_user(), &caller, &meta(), &update)
        .await
        .unwrap();
    assert_eq!(saved.display_name_ar.as_deref(), Some("شركة تجريبية"));
    profile::update_profile(db.app_user(), &caller, &meta(), &update)
        .await
        .unwrap();
    let rows = audit_rows(&db, &owner).await;
    assert_eq!(rows.len(), 1, "an unchanged profile writes no second event");
    assert_eq!(rows[0].0, "tenancy.company_profile.update");
    assert_eq!(
        rows[0].3,
        Some(json!({"display_name_ar": null, "display_name_en": null}))
    );

    let error = profile::update_profile(
        db.app_user(),
        &caller,
        &meta(),
        &CompanyProfileUpdate {
            display_name_ar: " ".into(),
            display_name_en: "x".repeat(201),
        },
    )
    .await
    .unwrap_err();
    let fields: Vec<(&str, &str)> = error
        .details
        .iter()
        .map(|d| (d.field.as_str(), d.code.as_str()))
        .collect();
    assert_eq!(
        fields,
        [
            ("display_name_ar", "INVALID_VALUE"),
            ("display_name_en", "OUT_OF_RANGE")
        ]
    );

    // The profile keys are not listed or changeable as plain settings.
    let error = settings::update_settings(
        db.app_user(),
        &caller,
        &meta(),
        &[change(
            settings::COMPANY_DISPLAY_NAME_EN,
            Some(json!("Other")),
        )],
    )
    .await
    .unwrap_err();
    assert_eq!(error.details[0].code, "UNKNOWN_SETTING");
    db.drop_database().await;
}

#[tokio::test]
async fn feature_flags_are_read_with_their_source() {
    let db = TestDb::create().await;
    let owner = tenant(&db, "Synthetic A").await;
    let allow = AllowAll;
    let caller = caller(owner, &allow);

    let mut tx = db.app_user().begin_tenant(&owner.tenant).await.unwrap();
    assert!(
        !tenancy::is_enabled(&mut tx, "synthetic.unknown_flag")
            .await
            .unwrap()
    );
    sqlx::query(
        "INSERT INTO feature_flags (tenant_id, key, enabled, source) VALUES \
         ($1, 'synthetic.plan_flag', true, 'PLAN'), ($1, 'synthetic.tenant_flag', false, 'TENANT')",
    )
    .bind(owner.tenant.tenant_id.as_uuid())
    .execute(&mut *tx)
    .await
    .unwrap();
    assert!(
        tenancy::is_enabled(&mut tx, "synthetic.plan_flag")
            .await
            .unwrap()
    );
    tx.commit().await.unwrap();

    let listed = flags::list_flags(db.app_user(), &caller).await.unwrap();
    let got: Vec<(String, bool, flags::FlagSource)> = listed
        .into_iter()
        .map(|f| (f.key, f.enabled, f.source))
        .collect();
    assert_eq!(
        got,
        [
            ("synthetic.plan_flag".into(), true, flags::FlagSource::Plan),
            (
                "synthetic.tenant_flag".into(),
                false,
                flags::FlagSource::Tenant
            ),
        ]
    );
    // Another company sees none of them.
    let other = tenant(&db, "Synthetic B").await;
    assert!(
        flags::list_flags(
            db.app_user(),
            &Caller {
                principal: other,
                access: &allow
            }
        )
        .await
        .unwrap()
        .is_empty()
    );
    db.drop_database().await;
}

/// T-0146 (spec 08 §5.2 D2, §9 checks 2 and 4): change rights per key group, read through the
/// group's change permission, NOT_ALLOWED per key with nothing written, and the last change from audit.
#[tokio::test]
async fn setting_rights_follow_the_key_group_and_meta_comes_from_audit() {
    let db = TestDb::create().await;
    let owner = tenant(&db, "Synthetic A").await;
    // A shift manager alone: reads the attendance rules, changes the roster notice, but not the keys
    // that change pay (T-0158, s379-1) — refused per key, nothing written.
    let shift_only = Only(&[settings::ATTENDANCE_SETTINGS_CHANGE]);
    let shift_manager = Principal {
        membership_id: Uuid::now_v7(),
        ..owner
    };
    let shift_caller = caller(shift_manager, &shift_only);
    let visible = settings::list_visible_settings(db.app_user(), &shift_caller)
        .await
        .unwrap();
    let rights: Vec<(&str, bool)> = visible
        .iter()
        .map(|v| (v.key.as_str(), v.can_change))
        .collect();
    assert_eq!(
        rights,
        [
            (settings::LATE_DEDUCTION, false),
            (settings::LATE_ALLOWANCE_MINUTES, false),
            (settings::SHEET_CLOSE_DAY, false),
            (settings::ATTENDANCE_DIFFERENCE_RECOVERY, false),
            (settings::ATTENDANCE_SOURCE, false),
            (settings::EARLY_LEAVE_DEDUCTION, false),
            (settings::SHORT_HOURS_DEDUCTION, false),
            (settings::MISSING_PUNCH_DEDUCTION, false),
            (settings::SHEET_OPEN_EXCEPTIONS, true),
            (settings::SHEET_REVIEW_BY_CHAIN, true),
            (settings::LATE_ROUNDING_MINUTES, false),
            // They limit what may be asked for; each request is still approved by a person (T-0207).
            (settings::SHORT_ABSENCE_MONTH_MINUTES, true),
            (settings::SHORT_ABSENCE_OVER_LIMIT, true),
            (settings::OVERTIME_TIME_OFF_VALID_DAYS, true),
            (settings::NOTIFY_ON_PUBLISH, true),
            // Not a pay rule (T-0242 S4).
            (settings::PUNCH_POSITION_RETENTION_DAYS, true),
            // The self-punch switches (T-0242 S2): the shift manager's own keys.
            (settings::SELF_PUNCH_ENABLED, true),
            (settings::SELF_PUNCH_MAX_ACCURACY_M, true),
            // Punch reminders to the employee (T-0265): not a pay rule.
            (settings::PUNCH_REMINDER_BEFORE_START_MINUTES, true),
            (settings::PUNCH_REMINDER_BEFORE_LATE_MINUTES, true),
            (settings::PUNCH_REMINDER_BEFORE_END_MINUTES, true),
            (settings::PUNCH_REMINDER_AFTER_END_MINUTES, true),
            // Device binding (T-0242 S3): only with time.device.manage as well.
            (settings::DEVICE_BINDING_MODE, false),
        ]
    );
    let error = settings::update_settings(
        db.app_user(),
        &shift_caller,
        &meta(),
        &[change(settings::LATE_ALLOWANCE_MINUTES, Some(json!(15)))],
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    assert_eq!(error.details[0].field, "changes[0].key");
    assert_eq!(stored_setting_count(&db, &owner).await, 0);

    // An attendance officer with the payroll-component right as well changes every attendance key.
    let shift_and_pay = Only(&[
        settings::ATTENDANCE_SETTINGS_CHANGE,
        settings::PAYROLL_SETTINGS_CHANGE,
    ]);
    let officer = Principal {
        membership_id: Uuid::now_v7(),
        ..owner
    };
    let officer_caller = caller(officer, &shift_and_pay);

    let visible = settings::list_visible_settings(db.app_user(), &officer_caller)
        .await
        .unwrap();
    let keys: Vec<&str> = visible.iter().map(|v| v.key.as_str()).collect();
    assert_eq!(
        keys,
        [
            settings::LATE_DEDUCTION,
            settings::LATE_ALLOWANCE_MINUTES,
            settings::OVERTIME_DAY_HOURS,
            settings::OVERTIME_WHOLE_FORMULA,
            settings::RECEIPT_REMINDER_DAYS,
            settings::CASH_EXEMPTION_REFERENCE,
            settings::CASH_EXEMPTION_DATE,
            settings::SHEET_CLOSE_DAY,
            settings::ATTENDANCE_DIFFERENCE_RECOVERY,
            settings::ATTENDANCE_SOURCE,
            settings::EARLY_LEAVE_DEDUCTION,
            settings::SHORT_HOURS_DEDUCTION,
            settings::MISSING_PUNCH_DEDUCTION,
            settings::SHEET_OPEN_EXCEPTIONS,
            settings::SHEET_REVIEW_BY_CHAIN,
            settings::LATE_ROUNDING_MINUTES,
            settings::SHORT_ABSENCE_MONTH_MINUTES,
            settings::SHORT_ABSENCE_OVER_LIMIT,
            settings::OVERTIME_TIME_OFF_VALID_DAYS,
            settings::NOTIFY_ON_PUBLISH,
            settings::PUNCH_POSITION_RETENTION_DAYS,
            settings::SELF_PUNCH_ENABLED,
            settings::SELF_PUNCH_MAX_ACCURACY_M,
            settings::PUNCH_REMINDER_BEFORE_START_MINUTES,
            settings::PUNCH_REMINDER_BEFORE_LATE_MINUTES,
            settings::PUNCH_REMINDER_BEFORE_END_MINUTES,
            settings::PUNCH_REMINDER_AFTER_END_MINUTES,
            settings::DEVICE_BINDING_MODE,
        ]
    );
    // Every key but the device binding mode, which needs time.device.manage (T-0242 S3).
    assert!(visible.iter().all(
        |v| v.changed_at.is_none() && v.can_change == (v.key != settings::DEVICE_BINDING_MODE)
    ));

    // His own keys change; a work-week key in the same request is refused per key, nothing written.
    let error = settings::update_settings(
        db.app_user(),
        &officer_caller,
        &meta(),
        &[
            change(settings::LATE_ALLOWANCE_MINUTES, Some(json!(15))),
            change(settings::WEEKEND_DAYS, Some(json!([5]))),
        ],
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    let fields: Vec<(String, String)> = error
        .details
        .into_iter()
        .map(|d| (d.field, d.code))
        .collect();
    assert_eq!(
        fields,
        [("changes[1].key".to_owned(), "NOT_ALLOWED".to_owned())]
    );
    assert_eq!(stored_setting_count(&db, &owner).await, 0);
    assert!(audit_rows(&db, &owner).await.is_empty());

    settings::update_settings(
        db.app_user(),
        &officer_caller,
        &meta(),
        &[change(settings::LATE_ALLOWANCE_MINUTES, Some(json!(15)))],
    )
    .await
    .unwrap();
    let visible = settings::list_visible_settings(db.app_user(), &officer_caller)
        .await
        .unwrap();
    let allowance = visible
        .iter()
        .find(|v| v.key == settings::LATE_ALLOWANCE_MINUTES)
        .unwrap();
    assert!(!allowance.is_default);
    assert!(allowance.changed_at.is_some());
    assert_eq!(
        allowance.changed_by.as_ref().map(|by| by.membership_id),
        Some(officer.membership_id)
    );
    // Same audit as before T-0146: one `tenancy.setting.update` with before/after.
    let rows = audit_rows(&db, &owner).await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].0, "tenancy.setting.update");
    assert_eq!(
        rows[0].3,
        Some(json!({"payroll.late_allowance_minutes": 0}))
    );
    assert_eq!(
        rows[0].4,
        Some(json!({"payroll.late_allowance_minutes": 15}))
    );

    // The owner (every permission) sees every group; a security change keeps its security alert.
    let allow = AllowAll;
    let owner_caller = caller(owner, &allow);
    settings::update_settings(
        db.app_user(),
        &owner_caller,
        &meta(),
        &[
            change(settings::MFA_POLICY, Some(json!("ALL_USERS"))),
            change(settings::SETUP_CHECKLIST_HIDDEN, Some(json!(true))),
        ],
    )
    .await
    .unwrap();
    let all = settings::list_visible_settings(db.app_user(), &owner_caller)
        .await
        .unwrap();
    assert_eq!(
        all.len(),
        settings::SETTINGS
            .iter()
            .filter(|d| d.group != settings::SettingGroup::Company)
            .count()
    );
    assert!(all.iter().all(|v| v.can_change));
    let mfa = all.iter().find(|v| v.key == settings::MFA_POLICY).unwrap();
    assert_eq!(
        mfa.changed_by.as_ref().map(|by| by.membership_id),
        Some(owner.membership_id)
    );
    let actions: Vec<String> = audit_rows(&db, &owner)
        .await
        .into_iter()
        .map(|r| r.0)
        .collect();
    assert_eq!(
        actions,
        [
            "tenancy.setting.update",
            "security_alert.setting.update",
            "tenancy.setting.update"
        ]
    );
    let mut tx = db.app_user().begin_tenant(&owner.tenant).await.unwrap();
    assert!(
        tenancy::current_settings(&mut tx)
            .await
            .unwrap()
            .setup_checklist_hidden
    );
    tx.commit().await.unwrap();

    // Read alone: every group visible, nothing changeable; no right at all: 403.
    let read_only = Only(&[tenancy::SETTINGS_READ]);
    let reader = caller(owner, &read_only);
    let seen = settings::list_visible_settings(db.app_user(), &reader)
        .await
        .unwrap();
    assert!(seen.iter().all(|v| !v.can_change));
    let deny = DenyAll;
    assert_eq!(
        settings::list_visible_settings(db.app_user(), &caller(owner, &deny))
            .await
            .unwrap_err()
            .code,
        ErrorCode::Forbidden
    );
    db.drop_database().await;
}

/// T-0116 q788-2: the payroll IBAN of a legal entity is sealed, read back only by the bank file, shown as its last 4,
/// audited without the number, refused without the right and invisible to another company.
#[tokio::test]
async fn the_payroll_iban_is_sealed_and_read_only_by_the_bank_file() {
    let db = TestDb::create().await;
    let owner = tenant(&db, "Synthetic A").await;
    let allow = AllowAll;
    let caller_a = caller(owner, &allow);
    let keys = secrets::Keyring::new(std::sync::Arc::new(secrets::LocalKek::for_tests(7)));
    let entity = legal_entities::create(
        db.app_user(),
        &caller_a,
        &meta(),
        &entity_input("7000000011"),
    )
    .await
    .unwrap();
    let iban = |value: Option<&str>| legal_entities::PayrollIbanInput {
        payroll_iban: value.map(str::to_owned),
    };

    let saved = legal_entities::set_payroll_iban(
        db.app_user(),
        &caller_a,
        Some(&keys),
        &meta(),
        entity.id,
        &iban(Some("sa44 2000 0001 2345 6789 1234")),
    )
    .await
    .unwrap();
    assert_eq!(saved.payroll_iban_last4.as_deref(), Some("1234"));
    let mut tx = db.app_user().begin_tenant(&owner.tenant).await.unwrap();
    let (sealed, index, version): (Vec<u8>, Vec<u8>, i32) = sqlx::query_as(
        "SELECT payroll_iban_enc, payroll_iban_bidx, payroll_iban_key_version FROM legal_entities WHERE id = $1",
    )
    .bind(entity.id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert!(!sealed.windows(10).any(|part| part == b"2000000123"));
    assert_eq!((index.len(), version >= 1), (32, true));
    assert_eq!(
        legal_entities::payroll_iban(&mut tx, Some(&keys), entity.id)
            .await
            .unwrap()
            .as_deref(),
        Some("SA4420000001234567891234")
    );
    let audit: Value = sqlx::query_scalar(
        "SELECT after_data FROM audit_events WHERE entity_id = $1 AND action = 'tenancy.legal_entity.payroll_iban.update'",
    )
    .bind(entity.id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(audit, json!({"account_recorded": true}));
    tx.rollback().await.unwrap();

    // A replace of the entity keeps it; a wrong number is a field error; null clears it.
    let replaced = legal_entities::update(
        db.app_user(),
        &caller_a,
        &meta(),
        entity.id,
        &entity_input("7000000011"),
    )
    .await
    .unwrap();
    assert_eq!(replaced.payroll_iban_last4.as_deref(), Some("1234"));
    let error = legal_entities::set_payroll_iban(
        db.app_user(),
        &caller_a,
        Some(&keys),
        &meta(),
        entity.id,
        &iban(Some("SA4420000001234567891235")),
    )
    .await
    .unwrap_err();
    assert_eq!(
        (
            error.code,
            error.details[0].field.as_str(),
            error.details[0].code.as_str()
        ),
        (
            ErrorCode::ValidationFailed,
            "payroll_iban",
            "INVALID_FORMAT"
        )
    );
    let cleared = legal_entities::set_payroll_iban(
        db.app_user(),
        &caller_a,
        Some(&keys),
        &meta(),
        entity.id,
        &iban(None),
    )
    .await
    .unwrap();
    assert_eq!(cleared.payroll_iban_last4, None);
    let mut tx = db.app_user().begin_tenant(&owner.tenant).await.unwrap();
    assert_eq!(
        legal_entities::payroll_iban(&mut tx, Some(&keys), entity.id)
            .await
            .unwrap(),
        None
    );
    tx.rollback().await.unwrap();

    // Read rights are not enough; another company gets 404.
    let reader = Only(&[tenancy::COMPANY_READ]);
    let error = legal_entities::set_payroll_iban(
        db.app_user(),
        &caller(owner, &reader),
        Some(&keys),
        &meta(),
        entity.id,
        &iban(None),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    let other = tenant(&db, "Synthetic B").await;
    let error = legal_entities::set_payroll_iban(
        db.app_user(),
        &caller(other, &allow),
        Some(&keys),
        &meta(),
        entity.id,
        &iban(None),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    db.drop_database().await;
}
