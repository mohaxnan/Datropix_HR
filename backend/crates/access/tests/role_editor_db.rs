//! T-0145 role editor against a real PostgreSQL (real `app_user` role + RLS): spec 06 §10 checks
//! 3–10 and the never-break rules (no granting what you lack, no adding to your own role, the
//! company keeps an owner, every change audited, effective on the next request, tenant isolation).
//! Synthetic data only.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use access::editor::{
    Editor, RestoreDefaultsInput, RoleCreateInput, RoleGrantsInput, RoleUpdateInput,
};
use access::roles::{self, AssignmentScopeInput, RoleAssignmentInput, RoleGrant};
use access::testing::{CollectingLog, member, member_with_role, tenant_with_roles};
use access::{
    AccessAction, Caller, DataScope, DefaultRole, DenialReason, EffectiveScopeKind, GrantReach,
    Permission, PermissionDef, Principal, Registry, RoleAccess, ScopeKind, Subject,
    catalog::RoleTemplate,
};
use db::Database;
use db::testing::TestDb;
use kernel::{AppError, ErrorCode, TenantContext};
use uuid::Uuid;

/// Synthetic module codes: one about people (scoped), one flat + sensitive.
const MODULE: &[PermissionDef] = &[
    PermissionDef {
        permission: Permission::new("time.attendance.read"),
        description: "View attendance",
        roles: &[
            DefaultRole::HrAdmin,
            DefaultRole::HrOfficer,
            DefaultRole::Manager,
        ],
    },
    PermissionDef {
        permission: Permission::new("payroll.run.lock"),
        description: "Lock a payroll run",
        roles: &[DefaultRole::HrAdmin],
    },
];
const REGISTRY: Registry = Registry::new(&[access::PERMISSIONS, MODULE]);
const ATTENDANCE: Permission = Permission::new("time.attendance.read");

fn caller(principal: Principal) -> Caller<'static> {
    Caller {
        principal,
        access: &RoleAccess,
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

fn grant(code: &str, reach: GrantReach) -> RoleGrant {
    RoleGrant {
        code: code.to_owned(),
        reach,
    }
}

fn new_role(name: &str) -> RoleCreateInput {
    RoleCreateInput {
        name_ar: format!("دور {name}"),
        name_en: name.to_owned(),
        description_ar: None,
        description_en: None,
        copy_from_role_code: None,
        template: None,
    }
}

/// A custom role with `codes` at ASSIGNED, written directly (fixture).
async fn fixture_role(app: &Database, tenant: TenantContext, code: &str, codes: &[&str]) {
    let mut tx = app.begin_tenant(&tenant).await.unwrap();
    let role_id: Uuid = sqlx::query_scalar(
        "INSERT INTO roles (tenant_id, code, name_ar, name_en) VALUES ($1, $2, $2, $2) RETURNING id",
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

async fn scopes(app: &Database, principal: Principal, permission: Permission) -> Vec<DataScope> {
    let mut tx = app.begin_tenant(&principal.tenant).await.unwrap();
    let result = caller(principal).grants(&mut tx, permission).await;
    tx.commit().await.unwrap();
    result.map(|g| g.scopes().to_vec()).unwrap_or_default()
}

#[tokio::test]
async fn default_grants_keep_todays_behaviour() {
    let db = TestDb::create().await;
    let app = db.app_user();
    let tenant = tenant_with_roles(db.migrator(), app, &REGISTRY).await;
    let manager = member(db.migrator(), app, tenant, &[("manager", DataScope::Team)]).await;
    let hr = member(db.migrator(), app, tenant, &[("hr_admin", DataScope::All)]).await;
    // Every seeded grant is ASSIGNED, so the scope is the assignment scope, as before T-0145.
    let mut tx = app.begin_tenant(&tenant).await.unwrap();
    let reaches: Vec<String> =
        sqlx::query_scalar("SELECT DISTINCT reach FROM role_permissions WHERE tenant_id = $1")
            .bind(tenant.tenant_id.as_uuid())
            .fetch_all(&mut *tx)
            .await
            .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(reaches, ["ASSIGNED"]);
    assert_eq!(scopes(app, manager, ATTENDANCE).await, [DataScope::Team]);
    assert_eq!(scopes(app, hr, ATTENDANCE).await, [DataScope::All]);
}

/// Spec 06 §10 checks 3, 4, 5, 6, 10 + the owner rule.
#[tokio::test]
async fn editing_rules_are_enforced_on_the_server() {
    let db = TestDb::create().await;
    let app = db.app_user();
    let tenant = tenant_with_roles(db.migrator(), app, &REGISTRY).await;
    let owner = member_with_role(db.migrator(), app, tenant, DefaultRole::Owner).await;
    let owner_caller = caller(owner);
    let log = CollectingLog::default();
    let as_owner = Editor {
        database: app,
        caller: &owner_caller,
        log: &log,
        registry: &REGISTRY,
    };

    // Check 3: an HR admin without platform.role.manage cannot create or save (403, recorded).
    let hr = member_with_role(db.migrator(), app, tenant, DefaultRole::HrAdmin).await;
    let hr_caller = caller(hr);
    let hr_log = CollectingLog::default();
    let as_hr = Editor {
        caller: &hr_caller,
        log: &hr_log,
        ..as_owner
    };
    let error = access::editor::create_role(as_hr, &new_role("Auditor"))
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    assert_eq!(hr_log.denials()[0].reason, DenialReason::MissingPermission);
    assert_eq!(hr_log.denials()[0].attempted, AccessAction::RoleCreate);

    // An editor who holds manage + role.read and attendance (via another role), but not payroll.run.lock.
    fixture_role(
        app,
        tenant,
        "editor",
        &[
            "platform.role.manage",
            "platform.role.read",
            "platform.user.read",
        ],
    )
    .await;
    fixture_role(app, tenant, "viewer", &["time.attendance.read"]).await;
    let editor_user = member(
        db.migrator(),
        app,
        tenant,
        &[("editor", DataScope::All), ("viewer", DataScope::All)],
    )
    .await;
    let editor_caller = caller(editor_user);
    let editor_log = CollectingLog::default();
    let as_editor = Editor {
        caller: &editor_caller,
        log: &editor_log,
        ..as_owner
    };
    let role = access::editor::create_role(as_editor, &new_role("Supervisor"))
        .await
        .unwrap();
    assert!(role.code.starts_with("c_") && role.grants.is_empty() && !role.is_system);

    // Check 4: NOT_HELD per code; nothing saved; a security alert is recorded.
    let input = |grants: Vec<RoleGrant>, version| RoleGrantsInput {
        grants,
        expected_version: version,
        reason: Some("Synthetic reason".into()),
    };
    let error = access::editor::replace_grants(
        as_editor,
        &role.code,
        &input(
            vec![
                grant("payroll.run.lock", GrantReach::Assigned),
                grant("time.attendance.read", GrantReach::Team),
            ],
            role.version,
        ),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    assert_eq!(detail(&error), "payroll.run.lock:NOT_HELD");
    let denial = editor_log.denials().pop().unwrap();
    assert_eq!(denial.reason, DenialReason::NotHeld);
    assert_eq!(denial.target["permission_codes"][0], "payroll.run.lock");
    // A held code at any reach is fine.
    let change = access::editor::replace_grants(
        as_editor,
        &role.code,
        &input(
            vec![grant("time.attendance.read", GrantReach::Team)],
            role.version,
        ),
    )
    .await
    .unwrap();
    assert_eq!(
        change.added,
        [grant("time.attendance.read", GrantReach::Team)]
    );
    assert_eq!(change.role.version, role.version + 1);

    // Check 6: a second save with the old version gets 409 STALE_VERSION.
    let error =
        access::editor::replace_grants(as_editor, &role.code, &input(Vec::new(), role.version))
            .await
            .unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    assert_eq!(detail(&error), "expected_version:STALE_VERSION");

    // Check 5: no adding to a role you hold (even a code you hold); removing is allowed.
    let own = roles::get_role(app, &editor_caller, &REGISTRY, "editor")
        .await
        .unwrap();
    let mut wider: Vec<RoleGrant> = own.grants.clone();
    wider.push(grant("time.attendance.read", GrantReach::Assigned));
    let error = access::editor::replace_grants(as_editor, "editor", &input(wider, own.version))
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);
    assert_eq!(detail(&error), "grants:SELF_ESCALATION");
    assert_eq!(
        editor_log.denials().pop().unwrap().reason,
        DenialReason::SelfEscalation
    );
    let narrower: Vec<RoleGrant> = own
        .grants
        .iter()
        .filter(|g| g.code != "platform.user.read")
        .cloned()
        .collect();
    let removed =
        access::editor::replace_grants(as_editor, "editor", &input(narrower, own.version))
            .await
            .unwrap();
    assert_eq!(removed.removed, ["platform.user.read"]);

    // Widening a reach is an addition too: TEAM → ASSIGNED on a role he holds is refused.
    let viewer = roles::get_role(app, &owner_caller, &REGISTRY, "viewer")
        .await
        .unwrap();
    let narrowed = access::editor::replace_grants(
        as_owner,
        "viewer",
        &input(
            vec![grant("time.attendance.read", GrantReach::Team)],
            viewer.version,
        ),
    )
    .await
    .unwrap();
    // A role change takes effect on the next request: the editor's attendance grant is now TEAM.
    assert_eq!(
        scopes(app, editor_user, ATTENDANCE).await,
        [DataScope::Team]
    );
    let error = access::editor::replace_grants(
        as_editor,
        "viewer",
        &input(
            vec![grant("time.attendance.read", GrantReach::Assigned)],
            narrowed.role.version,
        ),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden, "{error:?}");

    // The owner role is read-only; a flat code takes no SELF / TEAM reach.
    let error = access::editor::replace_grants(as_owner, "owner", &input(Vec::new(), 1))
        .await
        .unwrap_err();
    assert_eq!(detail(&error), "role_code:READ_ONLY");
    let error = access::editor::replace_grants(
        as_owner,
        &role.code,
        &input(
            vec![grant("payroll.run.lock", GrantReach::Team)],
            change.role.version,
        ),
    )
    .await
    .unwrap_err();
    assert_eq!(detail(&error), "payroll.run.lock:NOT_SCOPED");

    // Check 10: the owner adds a sensitive code → audited before/after + a sensitive-grant alert.
    let before = log.changes().len();
    access::editor::replace_grants(
        as_owner,
        &role.code,
        &input(
            vec![
                grant("time.attendance.read", GrantReach::Team),
                grant("payroll.run.lock", GrantReach::Assigned),
            ],
            change.role.version,
        ),
    )
    .await
    .unwrap();
    let changes = log.changes();
    let new: Vec<_> = changes[before..].iter().collect();
    assert_eq!(new[0].action, AccessAction::RoleGrantsUpdate);
    assert_eq!(
        new[0].before.as_ref().unwrap()["grants"][0]["reach"],
        "TEAM"
    );
    assert_eq!(
        new[0].after.as_ref().unwrap()["grants"][0]["code"],
        "payroll.run.lock"
    );
    assert_eq!(new[0].after.as_ref().unwrap()["reason"], "Synthetic reason");
    assert_eq!(new[1].action, AccessAction::SensitiveGrant);
    assert_eq!(
        new[1].after.as_ref().unwrap()["added_sensitive"][0],
        "payroll.run.lock"
    );
}

/// Spec 06 §10 checks 1, 7, 8, 9 + D5/D6 + atomic scope change + ORG_UNIT reach.
#[tokio::test]
async fn roles_users_and_lookups() {
    let db = TestDb::create().await;
    let app = db.app_user();
    let tenant = tenant_with_roles(db.migrator(), app, &REGISTRY).await;
    let owner = member_with_role(db.migrator(), app, tenant, DefaultRole::Owner).await;
    let owner_caller = caller(owner);
    let log = CollectingLog::default();
    let as_owner = Editor {
        database: app,
        caller: &owner_caller,
        log: &log,
        registry: &REGISTRY,
    };

    // Check 1: the read-only template holds every read code and no write code.
    let auditor = access::editor::create_role(
        as_owner,
        &RoleCreateInput {
            template: Some(RoleTemplate::ReadOnly),
            ..new_role("Auditor")
        },
    )
    .await
    .unwrap();
    assert_eq!(
        auditor.permissions,
        [
            "platform.role.read",
            "platform.user.read",
            "time.attendance.read"
        ]
    );
    // Names are unique per company, case-insensitively.
    let error = access::editor::create_role(as_owner, &new_role("AUDITOR"))
        .await
        .unwrap_err();
    // Both names collide ("دور AUDITOR" too, case-insensitively).
    assert_eq!(detail(&error), "name_ar:TAKEN,name_en:TAKEN");
    // Default role names are read-only; descriptions are not.
    let error = access::editor::update_role(
        as_owner,
        "manager",
        &RoleUpdateInput {
            name_en: Some(Some("Boss".into())),
            ..RoleUpdateInput::default()
        },
    )
    .await
    .unwrap_err();
    assert_eq!(detail(&error), "name_en:SYSTEM_ROLE");

    // ORG_UNIT assignment reach (covers sub-units) + atomic scope change keeps the assignment id.
    let mut tx = app.begin_tenant(&tenant).await.unwrap();
    let unit: Uuid = sqlx::query_scalar(
        "INSERT INTO org_units (tenant_id, name_ar, name_en) VALUES ($1, 'وحدة', 'Unit') RETURNING id",
    )
    .bind(tenant.tenant_id.as_uuid())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let user = member(db.migrator(), app, tenant, &[("manager", DataScope::Team)]).await;
    let assigned = roles::assign_role(
        app,
        &owner_caller,
        &log,
        user.membership_id,
        &RoleAssignmentInput {
            role_code: auditor.code.clone(),
            scope: ScopeKind::OrgUnit,
            legal_entity_id: None,
            org_unit_id: Some(unit),
        },
    )
    .await
    .unwrap();
    assert_eq!(assigned.org_unit_id, Some(unit));
    let changed = roles::change_scope(
        app,
        &owner_caller,
        &log,
        user.membership_id,
        &auditor.code,
        &AssignmentScopeInput {
            scope: ScopeKind::All,
            legal_entity_id: None,
            org_unit_id: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(changed.id, assigned.id);
    assert_eq!(changed.scope, ScopeKind::All);
    let audit = log.changes().pop().unwrap();
    assert_eq!(audit.action, AccessAction::AssignmentUpdate);
    assert_eq!(audit.before.unwrap()["scope"], "ORG_UNIT");
    // The owner role stays company-wide.
    let error = roles::change_scope(
        app,
        &owner_caller,
        &log,
        owner.membership_id,
        "owner",
        &AssignmentScopeInput {
            scope: ScopeKind::OwnSelf,
            legal_entity_id: None,
            org_unit_id: None,
        },
    )
    .await
    .unwrap_err();
    assert_eq!(detail(&error), "scope:OWNER_REQUIRES_ALL");

    // Check 8: two roles → the union, and "why" names both.
    let effective =
        access::effective::effective_permissions(app, &owner_caller, user.membership_id)
            .await
            .unwrap();
    let attendance = effective
        .items
        .iter()
        .find(|p| p.code == "time.attendance.read")
        .unwrap();
    let mut via: Vec<&str> = attendance
        .via
        .iter()
        .map(|v| v.role_code.as_str())
        .collect();
    via.sort_unstable();
    let mut expected = vec![auditor.code.as_str(), "manager"];
    expected.sort_unstable();
    assert_eq!(via, expected);
    let kinds: Vec<EffectiveScopeKind> = attendance.scopes.iter().map(|s| s.kind).collect();
    assert!(kinds.contains(&EffectiveScopeKind::All) && kinds.contains(&EffectiveScopeKind::Team));
    // D4: everyone may read his own; another user's needs user.read + role.read.
    let plain = member(
        db.migrator(),
        app,
        tenant,
        &[("employee", DataScope::OwnSelf)],
    )
    .await;
    assert!(
        access::effective::effective_permissions(app, &caller(plain), plain.membership_id)
            .await
            .is_ok()
    );
    let error = access::effective::effective_permissions(app, &caller(plain), user.membership_id)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Forbidden);

    // Check 9: holders of payroll.run.lock = exactly owner + hr_admin holders.
    let hr = member(db.migrator(), app, tenant, &[("hr_admin", DataScope::All)]).await;
    let holders = access::effective::holders(app, &owner_caller, &REGISTRY, "payroll.run.lock")
        .await
        .unwrap();
    let mut ids: Vec<Uuid> = holders.iter().map(|h| h.view.membership_id).collect();
    ids.sort();
    let mut want = vec![owner.membership_id, hr.membership_id];
    want.sort();
    assert_eq!(ids, want);
    // "About an employee": a TEAM holder covers only his reports.
    let team_holders =
        access::effective::holders(app, &owner_caller, &REGISTRY, "time.attendance.read")
            .await
            .unwrap();
    let manager_row = team_holders
        .iter()
        .find(|h| h.view.membership_id == user.membership_id)
        .unwrap();
    let report = Subject {
        membership_id: None,
        legal_entity_id: None,
        org_units: Vec::new(),
        managers: vec![Uuid::now_v7()],
    };
    assert!(
        manager_row.covers(&report),
        "the auditor role is company-wide"
    );
    let export = access::effective::export_holders(
        app,
        &owner_caller,
        &log,
        "payroll.run.lock",
        None,
        &holders.iter().map(|h| h.view.clone()).collect::<Vec<_>>(),
    )
    .await
    .unwrap();
    assert!(
        export
            .content
            .starts_with("membership_id,user_id,role_code")
    );
    assert_eq!(
        log.changes().pop().unwrap().action,
        AccessAction::LookupExport
    );

    // Check 7: a role with users cannot be deleted; without users it can, audited.
    let error = access::editor::delete_role(as_owner, &auditor.code)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    assert_eq!(detail(&error), "role_code:ROLE_IN_USE");
    roles::unassign_role(app, &owner_caller, &log, user.membership_id, &auditor.code)
        .await
        .unwrap();
    access::editor::delete_role(as_owner, &auditor.code)
        .await
        .unwrap();
    assert_eq!(
        log.changes().pop().unwrap().action,
        AccessAction::RoleDelete
    );
    let error = access::editor::delete_role(as_owner, "manager")
        .await
        .unwrap_err();
    assert_eq!(detail(&error), "role_code:SYSTEM_ROLE");

    // D5/D6: a customized default role is left alone by a release and shows the new code; restore.
    let officer = roles::get_role(app, &owner_caller, &REGISTRY, "hr_officer")
        .await
        .unwrap();
    assert!(!officer.customized);
    let tuned = access::editor::replace_grants(
        as_owner,
        "hr_officer",
        &RoleGrantsInput {
            grants: vec![grant("time.attendance.read", GrantReach::Team)],
            expected_version: officer.version,
            reason: None,
        },
    )
    .await
    .unwrap();
    assert!(tuned.role.customized);
    const LATER: &[PermissionDef] = &[PermissionDef {
        permission: Permission::new("synthetic.thing.read"),
        description: "Synthetic permission",
        roles: &[DefaultRole::HrOfficer, DefaultRole::Manager],
    }];
    let next = Registry::new(&[access::PERMISSIONS, MODULE, LATER]);
    access::testing::seed_catalog(db.migrator(), &next).await;
    let mut tx = app.begin_tenant(&tenant).await.unwrap();
    roles::sync_system_roles(&mut tx, &next, &CollectingLog::default())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let officer = roles::get_role(app, &owner_caller, &next, "hr_officer")
        .await
        .unwrap();
    assert!(
        !officer
            .permissions
            .contains(&"synthetic.thing.read".to_owned())
    );
    assert_eq!(officer.new_codes, ["synthetic.thing.read"]);
    let manager = roles::get_role(app, &owner_caller, &next, "manager")
        .await
        .unwrap();
    assert!(
        manager
            .permissions
            .contains(&"synthetic.thing.read".to_owned()),
        "untouched role follows the release"
    );
    let restored = access::editor::restore_defaults(
        Editor {
            registry: &next,
            ..as_owner
        },
        "hr_officer",
        &RestoreDefaultsInput {
            expected_version: officer.version,
        },
    )
    .await
    .unwrap();
    assert!(!restored.role.customized);
    assert!(
        restored
            .role
            .grants
            .iter()
            .all(|g| g.reach == GrantReach::Assigned)
    );
    assert!(
        restored
            .role
            .permissions
            .contains(&"synthetic.thing.read".to_owned())
    );
}

/// Isolation of the new columns and endpoints: another company neither sees nor changes a role.
#[tokio::test]
async fn another_company_cannot_read_or_edit_roles() {
    let db = TestDb::create().await;
    let app = db.app_user();
    let a = tenant_with_roles(db.migrator(), app, &REGISTRY).await;
    let b = tenant_with_roles(db.migrator(), app, &REGISTRY).await;
    let owner_a = member_with_role(db.migrator(), app, a, DefaultRole::Owner).await;
    let owner_b = member_with_role(db.migrator(), app, b, DefaultRole::Owner).await;
    let caller_a = caller(owner_a);
    let caller_b = caller(owner_b);
    let log = CollectingLog::default();
    let as_a = Editor {
        database: app,
        caller: &caller_a,
        log: &log,
        registry: &REGISTRY,
    };
    let role = access::editor::create_role(as_a, &new_role("Private"))
        .await
        .unwrap();
    let as_b = Editor {
        caller: &caller_b,
        ..as_a
    };
    assert_eq!(
        roles::get_role(app, &caller_b, &REGISTRY, &role.code)
            .await
            .unwrap_err()
            .code,
        ErrorCode::NotFound
    );
    let error = access::editor::replace_grants(
        as_b,
        &role.code,
        &RoleGrantsInput {
            grants: vec![grant("time.attendance.read", GrantReach::Assigned)],
            expected_version: role.version,
            reason: None,
        },
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    assert_eq!(
        access::editor::delete_role(as_b, &role.code)
            .await
            .unwrap_err()
            .code,
        ErrorCode::NotFound
    );
    // Raw SQL under B's tenant context reaches none of A's rows (RLS on the new columns too).
    let mut tx = app.begin_tenant(&b).await.unwrap();
    let touched = sqlx::query(
        "UPDATE role_permissions SET reach = 'TEAM' WHERE role_id IN \
         (SELECT id FROM roles WHERE tenant_id = $1)",
    )
    .bind(a.tenant_id.as_uuid())
    .execute(&mut *tx)
    .await
    .unwrap()
    .rows_affected();
    assert_eq!(touched, 0);
    let renamed =
        sqlx::query("UPDATE roles SET version = 99, customized = true WHERE tenant_id = $1")
            .bind(a.tenant_id.as_uuid())
            .execute(&mut *tx)
            .await
            .unwrap()
            .rows_affected();
    assert_eq!(renamed, 0);
    tx.commit().await.unwrap();
    // Holders and effective permissions of B never list A's members.
    let holders = access::effective::holders(app, &caller_b, &REGISTRY, "platform.role.manage")
        .await
        .unwrap();
    assert_eq!(
        holders
            .iter()
            .map(|h| h.view.membership_id)
            .collect::<Vec<_>>(),
        [owner_b.membership_id]
    );
    assert_eq!(
        access::effective::effective_permissions(app, &caller_b, owner_a.membership_id)
            .await
            .unwrap_err()
            .code,
        ErrorCode::NotFound
    );
    let still = roles::get_role(app, &caller_a, &REGISTRY, &role.code)
        .await
        .unwrap();
    assert_eq!(still.version, role.version);
}
