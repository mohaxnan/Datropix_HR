//! The permission registry: every module declares the codes it checks, with a description and the
//! default roles that get them (`pub const PERMISSIONS: &[PermissionDef]` in each crate). The
//! composition root (api, worker) lists the modules in one [`Registry`]; it is the source for the
//! default roles of every tenant and for the permission list of the roles screen.
//!
//! The global `permissions` table (migration 0009) must contain every registered code: a role's
//! grant is a foreign key to it. Codes reach that catalog through a migration (claude-db zone);
//! [`Registry::catalog_rows`] gives the exact rows.

use std::collections::HashSet;

use crate::{Permission, ScopeKind};

/// The roles every tenant starts with (spec platform-core §2). PLATFORM_ADMIN is NOT a tenant role
/// (spec §13 G5): it has no membership, so it holds no tenant permission.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum DefaultRole {
    /// Everything in the tenant, including roles, integrations and settings. Holds EVERY
    /// registered permission (implicitly: a new permission needs no entry for it).
    Owner,
    /// All HR data and actions; no role or integration management.
    HrAdmin,
    /// Daily HR work; payroll read-only.
    HrOfficer,
    /// Own team (scope TEAM): view, approve.
    Manager,
    /// Own data (scope SELF).
    Employee,
}

impl DefaultRole {
    pub const ALL: [DefaultRole; 5] = [
        DefaultRole::Owner,
        DefaultRole::HrAdmin,
        DefaultRole::HrOfficer,
        DefaultRole::Manager,
        DefaultRole::Employee,
    ];

    /// `roles.code` (also `membership_roles.role_code`).
    pub const fn code(self) -> &'static str {
        match self {
            DefaultRole::Owner => "owner",
            DefaultRole::HrAdmin => "hr_admin",
            DefaultRole::HrOfficer => "hr_officer",
            DefaultRole::Manager => "manager",
            DefaultRole::Employee => "employee",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        DefaultRole::ALL
            .into_iter()
            .find(|role| role.code() == code)
    }

    pub const fn name_ar(self) -> &'static str {
        match self {
            DefaultRole::Owner => "مالك الشركة",
            DefaultRole::HrAdmin => "مدير الموارد البشرية",
            DefaultRole::HrOfficer => "أخصائي الموارد البشرية",
            DefaultRole::Manager => "مدير مباشر",
            DefaultRole::Employee => "موظف",
        }
    }

    pub const fn name_en(self) -> &'static str {
        match self {
            DefaultRole::Owner => "Owner",
            DefaultRole::HrAdmin => "HR administrator",
            DefaultRole::HrOfficer => "HR officer",
            DefaultRole::Manager => "Manager",
            DefaultRole::Employee => "Employee",
        }
    }

    /// The scope this role is meant to be assigned with (the UI's suggestion; the API requires an
    /// explicit scope).
    pub const fn usual_scope(self) -> ScopeKind {
        match self {
            DefaultRole::Owner | DefaultRole::HrAdmin | DefaultRole::HrOfficer => ScopeKind::All,
            DefaultRole::Manager => ScopeKind::Team,
            DefaultRole::Employee => ScopeKind::OwnSelf,
        }
    }
}

/// One permission as declared by the module that checks it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PermissionDef {
    pub permission: Permission,
    /// English, 1–300 characters (`permissions.description`). The UI shows a translated label by code.
    pub description: &'static str,
    /// Default roles that get it, besides OWNER (who gets every permission).
    pub roles: &'static [DefaultRole],
}

impl PermissionDef {
    pub fn granted_to(&self, role: DefaultRole) -> bool {
        role == DefaultRole::Owner || self.roles.contains(&role)
    }
}

/// Every module's declarations, in a fixed order.
#[derive(Debug, Clone, Copy)]
pub struct Registry {
    modules: &'static [&'static [PermissionDef]],
}

impl Registry {
    pub const fn new(modules: &'static [&'static [PermissionDef]]) -> Self {
        Registry { modules }
    }

    pub fn iter(&self) -> impl Iterator<Item = &'static PermissionDef> + '_ {
        self.modules.iter().flat_map(|module| module.iter())
    }

    pub fn get(&self, code: &str) -> Option<&'static PermissionDef> {
        self.iter().find(|def| def.permission.code() == code)
    }

    /// The codes `role` gets by default, sorted.
    pub fn defaults_of(&self, role: DefaultRole) -> Vec<&'static str> {
        let mut codes: Vec<&'static str> = self
            .iter()
            .filter(|def| def.granted_to(role))
            .map(|def| def.permission.code())
            .collect();
        codes.sort_unstable();
        codes.dedup();
        codes
    }

    /// Rows of the global `permissions` catalog: (code, module, description).
    pub fn catalog_rows(&self) -> Vec<(&'static str, &'static str, &'static str)> {
        self.iter()
            .map(|def| {
                (
                    def.permission.code(),
                    def.permission.module(),
                    def.description,
                )
            })
            .collect()
    }

    /// Checked by a test of every composition root: codes are unique and descriptions fit the
    /// catalog. Returns the problems found.
    pub fn problems(&self) -> Vec<String> {
        let mut problems = Vec::new();
        let mut seen = HashSet::new();
        for def in self.iter() {
            let code = def.permission.code();
            if !seen.insert(code) {
                problems.push(format!("{code}: declared twice"));
            }
            let length = def.description.chars().count();
            if !(1..=300).contains(&length) {
                problems.push(format!("{code}: description must be 1-300 characters"));
            }
            if def.roles.contains(&DefaultRole::Owner) {
                problems.push(format!("{code}: OWNER is implicit, do not list it"));
            }
        }
        problems
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PERMISSIONS;

    const DUPLICATE: &[PermissionDef] = &[PermissionDef {
        permission: crate::ROLE_READ,
        description: "",
        roles: &[DefaultRole::Owner],
    }];

    #[test]
    fn access_declarations_are_valid() {
        let registry = Registry::new(&[PERMISSIONS]);
        assert_eq!(registry.problems(), Vec::<String>::new());
        assert_eq!(
            registry.defaults_of(DefaultRole::Owner),
            vec![
                "platform.role.assign",
                "platform.role.manage",
                "platform.role.read",
                "platform.user.read"
            ]
        );
        assert_eq!(
            registry.defaults_of(DefaultRole::HrAdmin),
            vec!["platform.role.read", "platform.user.read"]
        );
        assert!(registry.defaults_of(DefaultRole::Employee).is_empty());
        assert_eq!(registry.catalog_rows()[0].1, "platform");
    }

    #[test]
    fn problems_are_reported() {
        let registry = Registry::new(&[PERMISSIONS, DUPLICATE]);
        let problems = registry.problems();
        assert_eq!(problems.len(), 3, "{problems:?}");
    }

    #[test]
    fn role_codes_round_trip_and_fit_the_table() {
        for role in DefaultRole::ALL {
            assert_eq!(DefaultRole::from_code(role.code()), Some(role));
            assert!(
                role.code()
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b == b'_')
            );
            assert!(!role.name_ar().is_empty() && role.name_en().chars().count() <= 100);
        }
        assert_eq!(DefaultRole::from_code("platform_admin"), None);
    }
}
