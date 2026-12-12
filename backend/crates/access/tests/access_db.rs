//! access services against a real PostgreSQL (db::testing harness, real `app_user` role + RLS).
//! Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use access::roles::{self, RoleAssignmentInput};
use access::testing::{
    CollectingLog, member, member_with_role, seed_catalog, set_membership_status, tenant_with_roles,
};
use access::users::{self, MembershipStatus};
use access::{
    AccessAction, AccessChange, AccessDenial, Caller, ChangeLog, DataScope, DefaultRole,
    DenialReason, Permission, PermissionDef, Principal, RecordFuture, Registry, RoleAccess,
    ScopeKind, Subject, Target,
};
use db::testing::TestDb;
use db::{Database, TenantTx};
use kernel::{AppError, ErrorCode, PageRequest, TenantContext};
use uuid::Uuid;

const REGISTRY: Registry = Registry::new(&[access::PERMISSIONS]);

fn caller(principal: Principal) -> Caller<'static> {
    Caller {
        principal,
        access: &RoleAccess,
    }
}

fn input(role: &str, scope: ScopeKind, legal_entity_id: Option<Uuid>) -> RoleAssignmentInput {
    RoleAssignmentInput {
        role_code: role.to_owned(),
        scope,
        legal_entity_id,
        org_unit_id: None,
    }
}

fn detail(error: &AppError) -> String {
    error
        .details
        .iter()
        .map(|d| format!("{}:{}", d.field, d.code))
        .collect::<Vec<_>>()
        .join(",")
}

/// A custom (non-system) role of the tenant with exactly `codes`.
async fn custom_role(app_user: &Database, tenant: TenantContext, code: &str, codes: &[&str]) {
    let mut tx = app_user.begin_tenant(&tenant).await.unwrap();
    let role_id: Uuid = sqlx::query_scalar(
        "INSERT INTO roles (tenant_id, code, name_ar, name_en) VALUES ($1, $2, 'دور', 'Custom') RETURNING id",
    )
    .bind(tenant.tenant_id.as_uuid())
    .bind(code)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    for permission in codes {
        sqlx::query(
            "INSERT INTO role_permissions (tenant_id, role_id, permission_code) VALUES ($1, $2, $3)",
        )
        .bind(tenant.tenant_id.as_uuid())
        .bind(role_id)
        .bind(permission)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
}

async fn legal_entity(app_user: &Database, tenant: TenantContext) -> Uuid {
    let mut tx = app_user.begin_tenant(&tenant).await.unwrap();
    let id = sqlx::query_scalar(
        "INSERT INTO legal_entities (tenant_id, name_ar, name_en, status) \
         VALUES ($1, 'منشأة', 'Synthetic Branch', 'active') RETURNING id",
    )
    .bind(tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

async fn grants(
    app_user: &Database,
    principal: Principal,
    permission: Permission,
) -> Vec<DataScope> {
    let mut tx = app_user.begin_tenant(&principal.tenant).await.unwrap();
    let result = caller(principal).grants(&mut tx, permission).await;
    tx.commit().await.unwrap();
    match result {
        Ok(grants) => grants.scopes().to_vec(),
        Err(error) => {
            assert_eq!(error.code, ErrorCode::Forbidden);
            Vec::new()
        }
    }
}

#[tokio::test]
async fn default_roles_are_seeded_and_sync_is_idempotent() {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;

    // Second sync: nothing to change, nothing recorded.
    let log = CollectingLog::default();
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    roles::sync_system_roles(&mut tx, &REGISTRY, &log)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert!(log.changes().is_empty());

    let owner = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::Owner).await;
    let listed = roles::list_roles(db.app_user(), &caller(owner), &REGISTRY)
        .await
        .unwrap();
    let codes: Vec<&str> = listed.iter().map(|role| role.code.as_str()).collect();
    assert_eq!(
        codes,
        ["owner", "hr_admin", "hr_officer", "manager", "employee"]
    );
    assert!(listed.iter().all(|role| role.is_system));
    assert_eq!(
        listed[0].permissions,
        [
            "platform.role.assign",
            "platform.role.manage",
            "platform.role.read",
            "platform.user.read"
        ]
    );
    assert_eq!(
        listed[1].permissions,
        ["platform.role.read", "platform.user.read"]
    );
    assert!(listed[4].permissions.is_empty());

    // A release that grants HR officers a new code and drops one from HR admins.
    const EXTRA: &[PermissionDef] = &[PermissionDef {
        permission: Permission::new("synthetic.thing.read"),
        description: "Synthetic permission",
        roles: &[DefaultRole::HrOfficer],
    }];
    const NEXT: &[PermissionDef] = &[
        access::PERMISSIONS[0],
        access::PERMISSIONS[1],
        PermissionDef {
            permission: access::USER_READ,
            description: "View the company's users and their roles",
            roles: &[],
        },
    ];
    let next = Registry::new(&[NEXT, EXTRA]);
    seed_catalog(db.migrator(), &next).await;
    let log = CollectingLog::default();
    let mut tx = db.app_user().begin_tenant(&tenant).await.unwrap();
    roles::sync_system_roles(&mut tx, &next, &log)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let changes = log.changes();
    assert_eq!(
        changes.len(),
        3,
        "owner, hr_admin, hr_officer changed: {changes:?}"
    );
    assert!(
        changes
            .iter()
            .all(|c| c.action == AccessAction::SystemRoleSync)
    );
    let listed = roles::list_roles(db.app_user(), &caller(owner), &next)
        .await
        .unwrap();
    assert_eq!(listed[1].permissions, ["platform.role.read"]);
    assert_eq!(listed[2].permissions, ["synthetic.thing.read"]);
    assert!(
        listed[0]
            .permissions
            .contains(&"synthetic.thing.read".to_owned())
    );
    db.drop_database().await;
}

#[tokio::test]
async fn grants_follow_roles_scope_and_membership_status() {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let app = db.app_user();
    let owner = member_with_role(db.migrator(), app, tenant, DefaultRole::Owner).await;
    let employee = member_with_role(db.migrator(), app, tenant, DefaultRole::Employee).await;
    let nobody = member(db.migrator(), app, tenant, &[]).await;
    let entity = legal_entity(app, tenant).await;
    let branch_admin = member(
        db.migrator(),
        app,
        tenant,
        &[("hr_admin", DataScope::LegalEntity(entity))],
    )
    .await;

    assert_eq!(
        grants(app, owner, access::ROLE_ASSIGN).await,
        [DataScope::All]
    );
    assert!(grants(app, employee, access::ROLE_READ).await.is_empty());
    assert!(grants(app, nobody, access::ROLE_READ).await.is_empty());
    assert_eq!(
        grants(app, branch_admin, access::USER_READ).await,
        [DataScope::LegalEntity(entity)]
    );

    // A LEGAL_ENTITY grant covers that entity's data, never the whole company.
    let mut tx = app.begin_tenant(&tenant).await.unwrap();
    let branch = caller(branch_admin);
    assert!(
        branch
            .require_for(&mut tx, access::USER_READ, &Target::LegalEntity(entity))
            .await
            .is_ok()
    );
    let person = Target::Subject(Subject {
        legal_entity_id: Some(entity),
        ..Subject::default()
    });
    assert!(
        branch
            .require_for(&mut tx, access::USER_READ, &person)
            .await
            .is_ok()
    );
    let denied = branch
        .require(&mut tx, access::USER_READ)
        .await
        .unwrap_err();
    assert_eq!(denied.code, ErrorCode::Forbidden);
    let other = Target::LegalEntity(Uuid::now_v7());
    assert!(
        branch
            .require_for(&mut tx, access::USER_READ, &other)
            .await
            .is_err()
    );
    drop(tx);

    // Same membership id, another user (a forged principal): nothing.
    let forged = Principal {
        user_id: employee.user_id,
        ..owner
    };
    assert!(grants(app, forged, access::ROLE_ASSIGN).await.is_empty());

    // Suspending the membership removes every permission on the next check (T-0040 AC-S5).
    set_membership_status(app, &owner, "suspended").await;
    assert!(grants(app, owner, access::ROLE_ASSIGN).await.is_empty());
    set_membership_status(app, &owner, "active").await;
    assert_eq!(
        grants(app, owner, access::ROLE_ASSIGN).await,
        [DataScope::All]
    );

    // A principal of tenant A checked in a transaction of tenant B is refused (500, not data).
    let tenant_b = tenant_with_roles(db.migrator(), app, &REGISTRY).await;
    let mut tx = app.begin_tenant(&tenant_b).await.unwrap();
    let error = caller(owner)
        .grants(&mut tx, access::ROLE_READ)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Internal);
    // Return the connection first: closing the pool waits for every open transaction.
    drop(tx);
    db.drop_database().await;
}

#[tokio::test]
async fn platform_admin_without_membership_holds_nothing() {
    // PLATFORM_ADMIN is not a tenant role (spec §13 G5): a principal without a membership row of the
    // tenant gets no permission at all, whatever ids it carries.
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let owner = member_with_role(db.migrator(), db.app_user(), tenant, DefaultRole::Owner).await;
    let outsider = Principal {
        membership_id: Uuid::now_v7(),
        ..owner
    };
    for def in REGISTRY.iter() {
        assert!(
            grants(db.app_user(), outsider, def.permission)
                .await
                .is_empty()
        );
    }
    assert!(DefaultRole::from_code("platform_admin").is_none());
    db.drop_database().await;
}

#[tokio::test]
async fn role_escalation_matrix() {
    // T-0040 AC-I1: an assigner may hand out only roles within their own grants; OWNER only by OWNER.
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let app = db.app_user();
    // A delegated role administrator: may assign, but holds only role.read + role.assign.
    custom_role(
        app,
        tenant,
        "role_admin",
        &["platform.role.assign", "platform.role.read"],
    )
    .await;
    custom_role(app, tenant, "viewer", &["platform.role.read"]).await;

    let mut assigners: Vec<(&str, Principal)> = Vec::new();
    for role in DefaultRole::ALL {
        assigners.push((
            role.code(),
            member_with_role(db.migrator(), app, tenant, role).await,
        ));
    }
    assigners.push((
        "role_admin",
        member(
            db.migrator(),
            app,
            tenant,
            &[("role_admin", DataScope::All)],
        )
        .await,
    ));
    let targets = [
        "owner",
        "hr_admin",
        "hr_officer",
        "manager",
        "employee",
        "viewer",
    ];
    for (assigner_code, assigner) in &assigners {
        for target_role in targets {
            let target = member(db.migrator(), app, tenant, &[]).await;
            let scope = match DefaultRole::from_code(target_role).map(DefaultRole::usual_scope) {
                Some(kind) => kind,
                None => ScopeKind::All,
            };
            let log = CollectingLog::default();
            let result = roles::assign_role(
                app,
                &caller(*assigner),
                &log,
                target.membership_id,
                &input(target_role, scope, None),
            )
            .await;
            let expected = match *assigner_code {
                "owner" => true,
                // role_admin holds role.read + role.assign: it may give roles granting a subset of
                // that (hr_officer/manager/employee grant no platform code; viewer = role.read),
                // never hr_admin (user.read) and never owner.
                "role_admin" => !matches!(target_role, "owner" | "hr_admin"),
                _ => false,
            };
            assert_eq!(
                result.is_ok(),
                expected,
                "{assigner_code} assigns {target_role}: {result:?}"
            );
            if let Err(error) = result {
                assert_eq!(
                    error.code,
                    ErrorCode::Forbidden,
                    "{assigner_code} → {target_role}"
                );
                assert!(log.changes().is_empty());
                // T-0107: every refusal is recorded once, with its reason.
                let reason = match (*assigner_code, target_role) {
                    ("role_admin", "owner") => DenialReason::OwnerOnly,
                    ("role_admin", _) => DenialReason::ExceedsHeld,
                    _ => DenialReason::MissingPermission,
                };
                let denials = log.denials();
                assert_eq!(denials.len(), 1, "{assigner_code} → {target_role}");
                assert_eq!(denials[0].reason, reason, "{assigner_code} → {target_role}");
                assert_eq!(denials[0].attempted, AccessAction::AssignmentCreate);
                assert_eq!(denials[0].membership_id, target.membership_id);
                assert_eq!(denials[0].target["role_code"], target_role);
            } else {
                let changes = log.changes();
                assert_eq!(changes.len(), 1);
                assert_eq!(changes[0].action, AccessAction::AssignmentCreate);
                assert!(log.denials().is_empty());
            }
        }
    }
    db.drop_database().await;
}

#[tokio::test]
async fn assignment_rules_and_errors() {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let other_tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let app = db.app_user();
    let owner = member_with_role(db.migrator(), app, tenant, DefaultRole::Owner).await;
    let target = member(db.migrator(), app, tenant, &[]).await;
    let entity = legal_entity(app, tenant).await;
    let foreign_entity = legal_entity(app, other_tenant).await;
    let foreign_member = member(db.migrator(), app, other_tenant, &[]).await;
    let log = CollectingLog::default();
    let owner_caller = caller(owner);

    let assigned = roles::assign_role(
        app,
        &owner_caller,
        &log,
        target.membership_id,
        &input("hr_admin", ScopeKind::LegalEntity, Some(entity)),
    )
    .await
    .unwrap();
    assert_eq!(assigned.scope, ScopeKind::LegalEntity);
    assert_eq!(assigned.legal_entity_id, Some(entity));
    let change: &AccessChange = &log.changes()[0];
    assert_eq!(change.entity_id, Some(assigned.id));
    assert_eq!(change.after.as_ref().unwrap()["role_code"], "hr_admin");

    let cases: [(RoleAssignmentInput, Uuid, ErrorCode, &str); 5] = [
        (
            input("hr_admin", ScopeKind::All, None),
            target.membership_id,
            ErrorCode::Conflict,
            "role_code:ALREADY_ASSIGNED",
        ),
        (
            input("ghost", ScopeKind::All, None),
            target.membership_id,
            ErrorCode::ValidationFailed,
            "role_code:UNKNOWN_ROLE",
        ),
        (
            input("manager", ScopeKind::All, None),
            foreign_member.membership_id,
            ErrorCode::NotFound,
            "",
        ),
        (
            input("manager", ScopeKind::LegalEntity, Some(foreign_entity)),
            target.membership_id,
            ErrorCode::ValidationFailed,
            "legal_entity_id:UNKNOWN",
        ),
        (
            input("manager", ScopeKind::OrgUnit, None),
            target.membership_id,
            ErrorCode::ValidationFailed,
            "org_unit_id:REQUIRED",
        ),
    ];
    for (body, membership, code, details) in cases {
        let error = roles::assign_role(app, &owner_caller, &log, membership, &body)
            .await
            .unwrap_err();
        assert_eq!(error.code, code, "{body:?}");
        assert_eq!(detail(&error), details, "{body:?}");
    }
    // Validation errors, conflicts and unknown targets are not security events.
    assert!(log.denials().is_empty());

    // Users list shows the membership with its role; paging works.
    let page = users::list_members(
        app,
        &owner_caller,
        &PageRequest::new(Some(1), None).unwrap(),
    )
    .await
    .unwrap();
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].membership_id, owner.membership_id);
    assert_eq!(page.items[0].roles[0].role_code, "owner");
    let cursor = serde_json::to_value(&page.page).unwrap()["next_cursor"]
        .as_str()
        .unwrap()
        .to_owned();
    let rest = users::list_members(
        app,
        &owner_caller,
        &PageRequest::new(None, Some(cursor)).unwrap(),
    )
    .await
    .unwrap();
    assert_eq!(rest.items.len(), 1, "foreign tenant members are not listed");
    assert_eq!(rest.items[0].membership_id, target.membership_id);
    assert_eq!(rest.items[0].status, MembershipStatus::Active);
    assert_eq!(rest.items[0].roles.len(), 1);

    // Unassign: audited, then 404 the second time.
    roles::unassign_role(app, &owner_caller, &log, target.membership_id, "hr_admin")
        .await
        .unwrap();
    assert_eq!(
        log.changes().last().unwrap().action,
        AccessAction::AssignmentDelete
    );
    let error = roles::unassign_role(app, &owner_caller, &log, target.membership_id, "hr_admin")
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    db.drop_database().await;
}

#[tokio::test]
async fn the_last_owner_cannot_be_removed() {
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let app = db.app_user();
    let first = member_with_role(db.migrator(), app, tenant, DefaultRole::Owner).await;
    let log = CollectingLog::default();

    let error = roles::unassign_role(app, &caller(first), &log, first.membership_id, "owner")
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    assert_eq!(detail(&error), "role_code:LAST_OWNER");

    // A suspended second owner does not count.
    let second = member_with_role(db.migrator(), app, tenant, DefaultRole::Owner).await;
    set_membership_status(app, &second, "suspended").await;
    let error = roles::unassign_role(app, &caller(first), &log, first.membership_id, "owner")
        .await
        .unwrap_err();
    assert_eq!(detail(&error), "role_code:LAST_OWNER");

    // With an active second owner, the first may step down.
    set_membership_status(app, &second, "active").await;
    roles::unassign_role(app, &caller(first), &log, first.membership_id, "owner")
        .await
        .unwrap();
    // ...and has now lost the right to assign.
    let error = roles::unassign_role(app, &caller(first), &log, second.membership_id, "owner")
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);

    // T-0107: two LAST_OWNER refusals, then MISSING_PERMISSION; all deletes.
    let reasons: Vec<DenialReason> = log.denials().iter().map(|d| d.reason).collect();
    assert_eq!(
        reasons,
        [
            DenialReason::LastOwner,
            DenialReason::LastOwner,
            DenialReason::MissingPermission
        ]
    );
    assert!(
        log.denials()
            .iter()
            .all(|d| d.attempted == AccessAction::AssignmentDelete)
    );
    assert_eq!(log.denials()[0].target["scope"], "ALL");
    assert_eq!(log.denials()[2].membership_id, second.membership_id);
    db.drop_database().await;
}

#[tokio::test]
async fn the_owner_role_is_company_wide_only() {
    // Security S1 / QA 1: OWNER exists only at scope ALL; a narrower OWNER row (none can be created
    // through the service any more, but one may be inserted directly) counts as an owner nowhere.
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let app = db.app_user();
    let owner = member_with_role(db.migrator(), app, tenant, DefaultRole::Owner).await;
    let entity = legal_entity(app, tenant).await;
    let target = member(db.migrator(), app, tenant, &[]).await;
    let log = CollectingLog::default();

    // 1. Assigning OWNER with any scope but ALL → 400, nothing written.
    for (scope, entity_id) in [
        (ScopeKind::LegalEntity, Some(entity)),
        (ScopeKind::Team, None),
        (ScopeKind::OwnSelf, None),
    ] {
        let error = roles::assign_role(
            app,
            &caller(owner),
            &log,
            target.membership_id,
            &input("owner", scope, entity_id),
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, ErrorCode::ValidationFailed, "{scope:?}");
        assert_eq!(detail(&error), "scope:OWNER_REQUIRES_ALL", "{scope:?}");
    }
    assert!(log.changes().is_empty());

    // 2. holds_role(owner) counts scope ALL only: a caller with every owner code at ALL (custom
    //    role) plus OWNER at one legal entity may not hand out OWNER.
    custom_role(
        app,
        tenant,
        "co_admin",
        &[
            "platform.role.assign",
            "platform.role.read",
            "platform.user.read",
        ],
    )
    .await;
    let narrow_owner = member(
        db.migrator(),
        app,
        tenant,
        &[
            ("co_admin", DataScope::All),
            ("owner", DataScope::LegalEntity(entity)),
        ],
    )
    .await;
    let error = roles::assign_role(
        app,
        &caller(narrow_owner),
        &log,
        target.membership_id,
        &input("owner", ScopeKind::All, None),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    assert!(log.changes().is_empty());

    // 3. active_owners_except counts scope ALL only: the narrower owner does not keep the company
    //    owned, so the only company-wide owner cannot step down...
    let error = roles::unassign_role(app, &caller(owner), &log, owner.membership_id, "owner")
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    assert_eq!(detail(&error), "role_code:LAST_OWNER");
    // ...while the narrower owner row itself can be cleaned up by the real owner.
    roles::unassign_role(
        app,
        &caller(owner),
        &log,
        narrow_owner.membership_id,
        "owner",
    )
    .await
    .unwrap();
    assert_eq!(log.changes().len(), 1);
    db.drop_database().await;
}

#[tokio::test]
async fn scoped_escalation_stays_inside_the_held_scope() {
    // QA 4 / T-0040 AC-I1 with scopes. `platform.role.assign` itself is a company-wide right
    // (D5), so the delegated administrator holds it at ALL; the role it hands out (`viewer`) it
    // holds at legal entity A only.
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let app = db.app_user();
    let owner = member_with_role(db.migrator(), app, tenant, DefaultRole::Owner).await;
    custom_role(app, tenant, "assigner", &["platform.role.assign"]).await;
    custom_role(app, tenant, "viewer", &["platform.role.read"]).await;
    let entity_a = legal_entity(app, tenant).await;
    let entity_b = legal_entity(app, tenant).await;
    let admin_a = member(
        db.migrator(),
        app,
        tenant,
        &[
            ("assigner", DataScope::All),
            ("viewer", DataScope::LegalEntity(entity_a)),
        ],
    )
    .await;
    let log = CollectingLog::default();

    // Grant at A: allowed.
    let target = member(db.migrator(), app, tenant, &[]).await;
    roles::assign_role(
        app,
        &caller(admin_a),
        &log,
        target.membership_id,
        &input("viewer", ScopeKind::LegalEntity, Some(entity_a)),
    )
    .await
    .unwrap();
    assert_eq!(log.changes().len(), 1);

    // Grant at B, ALL, TEAM, SELF: 403, nothing written.
    for (scope, entity_id) in [
        (ScopeKind::LegalEntity, Some(entity_b)),
        (ScopeKind::All, None),
        (ScopeKind::Team, None),
        (ScopeKind::OwnSelf, None),
    ] {
        let other = member(db.migrator(), app, tenant, &[]).await;
        let error = roles::assign_role(
            app,
            &caller(admin_a),
            &log,
            other.membership_id,
            &input("viewer", scope, entity_id),
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, ErrorCode::Forbidden, "{scope:?}");
    }
    assert_eq!(log.changes().len(), 1);

    // Removing a role it does not fully hold (viewer at ALL, given by the owner): 403.
    let wide = member(db.migrator(), app, tenant, &[]).await;
    roles::assign_role(
        app,
        &caller(owner),
        &log,
        wide.membership_id,
        &input("viewer", ScopeKind::All, None),
    )
    .await
    .unwrap();
    let error = roles::unassign_role(app, &caller(admin_a), &log, wide.membership_id, "viewer")
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    // Removing the one it granted at A: allowed.
    roles::unassign_role(app, &caller(admin_a), &log, target.membership_id, "viewer")
        .await
        .unwrap();
    assert_eq!(log.changes().len(), 3);
    // T-0107: the 4 scope escalations and the removal are recorded as EXCEEDS_HELD.
    let denials = log.denials();
    assert_eq!(denials.len(), 5);
    assert!(
        denials
            .iter()
            .all(|d| d.reason == DenialReason::ExceedsHeld)
    );
    assert_eq!(denials[0].target["scope"], "LEGAL_ENTITY");
    assert_eq!(
        denials[0].target["legal_entity_id"],
        serde_json::json!(entity_b)
    );
    assert_eq!(denials[4].attempted, AccessAction::AssignmentDelete);
    assert_eq!(denials[4].membership_id, wide.membership_id);
    db.drop_database().await;
}

/// A log whose write fails, as an audit insert failure would.
struct FailingLog;

impl ChangeLog for FailingLog {
    fn record<'a>(&'a self, _tx: &'a mut TenantTx, _change: AccessChange) -> RecordFuture<'a> {
        Box::pin(async { Err(AppError::internal()) })
    }

    fn record_denial<'a>(
        &'a self,
        _tx: &'a mut TenantTx,
        _denial: AccessDenial,
    ) -> RecordFuture<'a> {
        Box::pin(async { Err(AppError::internal()) })
    }
}

#[tokio::test]
async fn a_failed_denial_write_keeps_the_refusal() {
    // T-0107: the alert write failing never turns a refusal into a 500 or into an allowed change.
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let app = db.app_user();
    let employee = member_with_role(db.migrator(), app, tenant, DefaultRole::Employee).await;
    let target = member(db.migrator(), app, tenant, &[]).await;
    let error = roles::assign_role(
        app,
        &caller(employee),
        &FailingLog,
        target.membership_id,
        &input("manager", ScopeKind::Team, None),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    db.drop_database().await;
}

#[tokio::test]
async fn a_failed_audit_write_rolls_the_change_back() {
    // T-0040 AC-A2: no role change without its audit row.
    let db = TestDb::create().await;
    let tenant = tenant_with_roles(db.migrator(), db.app_user(), &REGISTRY).await;
    let app = db.app_user();
    let owner = member_with_role(db.migrator(), app, tenant, DefaultRole::Owner).await;
    let target = member(db.migrator(), app, tenant, &[]).await;
    let error = roles::assign_role(
        app,
        &caller(owner),
        &FailingLog,
        target.membership_id,
        &input("manager", ScopeKind::Team, None),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::Internal);
    let page = users::list_members(app, &caller(owner), &PageRequest::new(None, None).unwrap())
        .await
        .unwrap();
    let target_row = page
        .items
        .iter()
        .find(|m| m.membership_id == target.membership_id)
        .unwrap();
    assert!(target_row.roles.is_empty());
    db.drop_database().await;
}
