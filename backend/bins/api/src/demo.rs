//! LOCAL DEMO ONLY (scripts/demo-up, T-0132): the synthetic demo users and their roles, shared by
//! the `demo-seed-*` bins and the test that keeps the demo complete (`tests/demo_seed.rs`).
//!
//! Roles come from the code, never from a hand-kept list: the five default roles are created and
//! aligned with [`PERMISSION_REGISTRY`] by `access::roles::sync_system_roles` (the same call a new
//! company gets), and the one custom role of the demo (`payroll_officer`) holds every registered
//! code of the payroll module. A module that adds a permission is therefore in the demo the day it
//! is registered; the test fails when a catalog code reaches no demo user.
//!
//! The user ids are the fixed ids of `infra/docker/demo/seed.sql` (keep both in step); the
//! Keycloak accounts are created by `infra/docker/demo/keycloak-setup.mjs` with the same usernames.

use access::{DefaultRole, Registry, ScopeKind};
use audit::{AccessChangeLog, Actor, RequestMeta};
use db::TenantTx;
use kernel::AppError;
use uuid::Uuid;

use crate::routes::PERMISSION_REGISTRY;

/// The demo company (`infra/docker/demo/seed.sql`).
pub const DEMO_TENANT_ID: Uuid = Uuid::from_u128(0xd3000000_0000_4000_a000_000000000001);

/// The custom role of the payroll officer: every registered code of [`PAYROLL_MODULE`] but the reopening of a locked run.
pub const PAYROLL_OFFICER_ROLE: &str = "payroll_officer";
/// The module whose codes [`PAYROLL_OFFICER_ROLE`] holds.
pub const PAYROLL_MODULE: &str = "payroll";

/// Which employee record a demo user is linked to (`employees.membership_id`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmployeeLink {
    /// No employee record (the company owner signs in as an administrator only).
    None,
    /// The top of the hierarchy (no manager): the direct manager of everybody else. Set by the
    /// leave seed (`demo-seed-leave`, `DEMO_MANAGER_USER_ID`).
    Top,
    /// The first report of the top manager. Set by the leave seed (`DEMO_EMPLOYEE_USER_ID`).
    FirstReport,
    /// The first unlinked employee of this org unit code (`people::demo` units).
    Unit(&'static str),
    /// The first unlinked report of the top manager.
    AnotherReport,
}

/// One synthetic demo user.
#[derive(Debug, Clone, Copy)]
pub struct DemoUser {
    pub user_id: Uuid,
    /// The Keycloak username (`keycloak-setup.mjs`).
    pub username: &'static str,
    /// (role code, scope) assignments.
    pub roles: &'static [(&'static str, ScopeKind)],
    pub link: EmployeeLink,
}

const fn user(n: u128) -> Uuid {
    Uuid::from_u128(0xd3000000_0000_4000_b000_000000000000 + n)
}

pub const OWNER_USER: Uuid = user(1);
pub const EMPLOYEE_USER: Uuid = user(2);
pub const HR_USER: Uuid = user(3);
pub const PAYROLL_USER: Uuid = user(4);
pub const MANAGER_USER: Uuid = user(5);
pub const EMPLOYEE2_USER: Uuid = user(6);

/// Six people, so nobody has to approve his own request: the owner approves payroll runs and
/// settlements, HR approves the second step of employee requests, the line manager the first.
pub const DEMO_USERS: &[DemoUser] = &[
    DemoUser {
        user_id: OWNER_USER,
        username: "tenant.admin",
        roles: &[(DefaultRole::Owner.code(), ScopeKind::All)],
        link: EmployeeLink::None,
    },
    DemoUser {
        user_id: EMPLOYEE_USER,
        username: "employee.demo",
        roles: &[(DefaultRole::Employee.code(), ScopeKind::OwnSelf)],
        link: EmployeeLink::FirstReport,
    },
    DemoUser {
        user_id: HR_USER,
        username: "hr.demo",
        roles: &[(DefaultRole::HrAdmin.code(), ScopeKind::All)],
        link: EmployeeLink::Unit("HR"),
    },
    DemoUser {
        user_id: PAYROLL_USER,
        username: "payroll.demo",
        roles: &[
            (DefaultRole::HrOfficer.code(), ScopeKind::All),
            (PAYROLL_OFFICER_ROLE, ScopeKind::All),
        ],
        link: EmployeeLink::Unit("FIN"),
    },
    DemoUser {
        user_id: MANAGER_USER,
        username: "manager.demo",
        roles: &[
            (DefaultRole::Manager.code(), ScopeKind::Team),
            (DefaultRole::Employee.code(), ScopeKind::OwnSelf),
        ],
        link: EmployeeLink::Top,
    },
    DemoUser {
        user_id: EMPLOYEE2_USER,
        username: "employee2.demo",
        roles: &[(DefaultRole::Employee.code(), ScopeKind::OwnSelf)],
        link: EmployeeLink::AnotherReport,
    },
];

/// The codes of [`PAYROLL_OFFICER_ROLE`], from the registry.
pub fn payroll_officer_codes(registry: &Registry) -> Vec<&'static str> {
    let mut codes: Vec<&'static str> = registry
        .iter()
        .filter(|def| def.permission.module() == PAYROLL_MODULE)
        // s776-3: the reopening of a locked run is held by no default role; in the demo the owner does it.
        .filter(|def| def.permission != payroll::RUN_REOPEN)
        .map(|def| def.permission.code())
        .collect();
    codes.sort_unstable();
    codes.dedup();
    codes
}

/// What [`seed_roles`] did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RolesSummary {
    pub roles: i64,
    pub grants: i64,
    pub assignments: usize,
}

fn query_failed(what: &'static str) -> impl FnOnce(sqlx::Error) -> AppError {
    move |error| {
        let error = db::DbError::from(error);
        tracing::error!(
            sqlstate = error.sqlstate().as_deref().unwrap_or("none"),
            what,
            "demo seed statement failed"
        );
        AppError::from(error)
    }
}

/// The membership of `user` in the transaction's tenant.
pub async fn membership_of(tx: &mut TenantTx, user: Uuid) -> Result<Option<Uuid>, AppError> {
    sqlx::query_scalar("SELECT id FROM user_memberships WHERE tenant_id = $1 AND user_id = $2")
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(user)
        .fetch_optional(&mut **tx)
        .await
        .map_err(query_failed("find demo membership"))
}

/// Default roles aligned with the registry (audited as `access.system_role.sync`, actor SYSTEM),
/// the payroll officer role aligned with the payroll codes, and every demo user's assignments
/// (`memberships`: user id → membership id; users without a membership are skipped). Idempotent.
pub async fn seed_roles(
    tx: &mut TenantTx,
    memberships: &[(Uuid, Uuid)],
) -> Result<RolesSummary, AppError> {
    let registry = &PERMISSION_REGISTRY;
    let log = AccessChangeLog::new(Actor::System, RequestMeta::default());
    access::roles::sync_system_roles(tx, registry, &log).await?;
    let tenant_id = *tx.tenant().tenant_id.as_uuid();

    sqlx::query(
        "INSERT INTO roles (tenant_id, code, name_ar, name_en, is_system) \
         VALUES ($1, $2, 'مسؤول الرواتب', 'Payroll officer', false) ON CONFLICT (tenant_id, code) DO NOTHING",
    )
    .bind(tenant_id)
    .bind(PAYROLL_OFFICER_ROLE)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("create payroll officer role"))?;
    let codes: Vec<String> = payroll_officer_codes(registry)
        .into_iter()
        .map(str::to_owned)
        .collect();
    sqlx::query(
        "DELETE FROM role_permissions AS rp USING roles AS r \
         WHERE rp.tenant_id = $1 AND r.tenant_id = rp.tenant_id AND r.id = rp.role_id AND r.code = $2 \
           AND rp.permission_code <> ALL($3::text[])",
    )
    .bind(tenant_id)
    .bind(PAYROLL_OFFICER_ROLE)
    .bind(&codes)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("revoke payroll officer codes"))?;
    sqlx::query(
        "INSERT INTO role_permissions (tenant_id, role_id, permission_code) \
         SELECT r.tenant_id, r.id, g.permission_code FROM roles AS r, unnest($3::text[]) AS g(permission_code) \
         WHERE r.tenant_id = $1 AND r.code = $2 ON CONFLICT (tenant_id, role_id, permission_code) DO NOTHING",
    )
    .bind(tenant_id)
    .bind(PAYROLL_OFFICER_ROLE)
    .bind(&codes)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("grant payroll officer codes"))?;

    let mut assignments = 0;
    for demo in DEMO_USERS {
        let Some((_, membership)) = memberships.iter().find(|(user, _)| *user == demo.user_id)
        else {
            continue;
        };
        for (role_code, scope) in demo.roles {
            sqlx::query(
                "INSERT INTO membership_roles (tenant_id, membership_id, role_code, role_id, scope) \
                 SELECT $1, $2, r.code, r.id, $4 FROM roles AS r WHERE r.tenant_id = $1 AND r.code = $3 \
                 ON CONFLICT (tenant_id, membership_id, role_code) DO NOTHING",
            )
            .bind(tenant_id)
            .bind(membership)
            .bind(role_code)
            .bind(scope.db_value())
            .execute(&mut **tx)
            .await
            .map_err(query_failed("assign demo role"))?;
            assignments += 1;
        }
    }
    let roles: i64 = sqlx::query_scalar("SELECT count(*) FROM roles WHERE tenant_id = $1")
        .bind(tenant_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(query_failed("count demo roles"))?;
    let grants: i64 =
        sqlx::query_scalar("SELECT count(*) FROM role_permissions WHERE tenant_id = $1")
            .bind(tenant_id)
            .fetch_one(&mut **tx)
            .await
            .map_err(query_failed("count demo grants"))?;
    Ok(RolesSummary {
        roles,
        grants,
        assignments,
    })
}

/// The `codes` that no demo user holds through any role in the transaction's tenant. Empty =
/// every screen of every module is reachable by somebody. The runtime role cannot read the global
/// `permissions` catalog, so the caller passes the codes: the seed passes the registry's, the CI
/// test (`tests/demo_seed.rs`) the whole catalog read as the migrator.
pub async fn unreachable_codes(
    tx: &mut TenantTx,
    codes: &[String],
) -> Result<Vec<String>, AppError> {
    sqlx::query_scalar(
        "SELECT c.code FROM unnest($2::text[]) AS c(code) WHERE NOT EXISTS ( \
           SELECT 1 FROM role_permissions AS rp \
           JOIN membership_roles AS mr ON mr.tenant_id = rp.tenant_id AND mr.role_id = rp.role_id \
           WHERE rp.tenant_id = $1 AND rp.permission_code = c.code) \
         ORDER BY c.code",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(codes)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("find unreachable codes"))
}

/// Every code of [`PERMISSION_REGISTRY`].
pub fn registry_codes() -> Vec<String> {
    PERMISSION_REGISTRY
        .iter()
        .map(|def| def.permission.code().to_owned())
        .collect()
}

/// Links the demo users marked [`EmployeeLink::Unit`] / [`EmployeeLink::AnotherReport`] to
/// unlinked employees (after `demo-seed-leave`, which links Top and FirstReport). Returns how
/// many links were made. Idempotent: a user already linked is left alone.
pub async fn link_people(
    tx: &mut TenantTx,
    memberships: &[(Uuid, Uuid)],
) -> Result<usize, AppError> {
    let tenant_id = *tx.tenant().tenant_id.as_uuid();
    let mut linked = 0;
    for demo in DEMO_USERS {
        let Some((_, membership)) = memberships.iter().find(|(user, _)| *user == demo.user_id)
        else {
            continue;
        };
        let already: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM employees WHERE tenant_id = $1 AND membership_id = $2)",
        )
        .bind(tenant_id)
        .bind(membership)
        .fetch_one(&mut **tx)
        .await
        .map_err(query_failed("check demo link"))?;
        if already {
            continue;
        }
        let employee: Option<Uuid> = match demo.link {
            EmployeeLink::Unit(code) => sqlx::query_scalar(
                "SELECT e.id FROM employees AS e JOIN org_units AS u ON u.tenant_id = e.tenant_id AND u.id = e.org_unit_id \
                 WHERE e.tenant_id = $1 AND u.code = $2 AND e.membership_id IS NULL AND e.manager_id IS NOT NULL \
                 ORDER BY e.employee_code LIMIT 1",
            )
            .bind(tenant_id)
            .bind(code)
            .fetch_optional(&mut **tx)
            .await
            .map_err(query_failed("find demo unit employee"))?,
            EmployeeLink::AnotherReport => sqlx::query_scalar(
                "SELECT e.id FROM employees AS e JOIN employees AS top ON top.tenant_id = e.tenant_id \
                   AND top.id = e.manager_id AND top.manager_id IS NULL \
                 WHERE e.tenant_id = $1 AND e.membership_id IS NULL ORDER BY e.employee_code DESC LIMIT 1",
            )
            .bind(tenant_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(query_failed("find demo report"))?,
            EmployeeLink::None | EmployeeLink::Top | EmployeeLink::FirstReport => None,
        };
        if let Some(employee) = employee {
            people::directory::seed_user_link(tx, employee, *membership).await?;
            linked += 1;
        }
    }
    Ok(linked)
}

/// (user id, membership id) of every demo user that has a membership in the tenant.
pub async fn demo_memberships(tx: &mut TenantTx) -> Result<Vec<(Uuid, Uuid)>, AppError> {
    let mut found = Vec::new();
    for demo in DEMO_USERS {
        if let Some(membership) = membership_of(tx, demo.user_id).await? {
            found.push((demo.user_id, membership));
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn demo_users_are_distinct_and_cover_the_separate_roles() {
        let ids: HashSet<Uuid> = DEMO_USERS.iter().map(|u| u.user_id).collect();
        let names: HashSet<&str> = DEMO_USERS.iter().map(|u| u.username).collect();
        assert_eq!(ids.len(), DEMO_USERS.len());
        assert_eq!(names.len(), DEMO_USERS.len());
        for role in DefaultRole::ALL {
            assert!(
                DEMO_USERS
                    .iter()
                    .any(|u| u.roles.iter().any(|(c, _)| *c == role.code())),
                "no demo user holds {}",
                role.code()
            );
        }
        // Two employees with their own record, so one can see the other's data is refused.
        let linked = DEMO_USERS
            .iter()
            .filter(|u| u.link != EmployeeLink::None)
            .count();
        assert_eq!(linked, DEMO_USERS.len() - 1);
    }

    #[test]
    fn every_registered_code_reaches_a_demo_role() {
        let registry = &PERMISSION_REGISTRY;
        let mut held: HashSet<&str> = HashSet::new();
        for demo in DEMO_USERS {
            for (code, _) in demo.roles {
                if let Some(role) = DefaultRole::from_code(code) {
                    held.extend(registry.defaults_of(role));
                } else if *code == PAYROLL_OFFICER_ROLE {
                    held.extend(payroll_officer_codes(registry));
                }
            }
        }
        let missing: Vec<&str> = registry
            .iter()
            .map(|def| def.permission.code())
            .filter(|code| !held.contains(code))
            .collect();
        assert!(missing.is_empty(), "granted to no demo user: {missing:?}");
        assert!(!payroll_officer_codes(registry).is_empty());
        assert!(!payroll_officer_codes(registry).contains(&"payroll.run.reopen"));
    }

    #[test]
    fn fixed_ids_match_the_sql_seed() {
        assert_eq!(
            DEMO_TENANT_ID.to_string(),
            "d3000000-0000-4000-a000-000000000001"
        );
        assert_eq!(
            OWNER_USER.to_string(),
            "d3000000-0000-4000-b000-000000000001"
        );
        assert_eq!(
            EMPLOYEE2_USER.to_string(),
            "d3000000-0000-4000-b000-000000000006"
        );
    }
}
