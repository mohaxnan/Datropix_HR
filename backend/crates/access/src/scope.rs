//! Data scopes (spec platform-core §2, domain-model §1): a role assignment grants its permissions
//! only over part of the company's data.
//!
//! | Scope | Covers |
//! |-------|--------|
//! | ALL | everything in the tenant, including company-wide data ([`Target::Tenant`]) |
//! | LEGAL_ENTITY | data of that legal entity, and people employed by it |
//! | ORG_UNIT | people in that unit or a unit below it |
//! | TEAM | people whose manager chain contains the caller |
//! | SELF | the caller's own data |
//!
//! The service that owns the data describes the target ([`Subject`]: which entity, unit, managers a
//! person has); this module alone decides whether a scope covers it. Anything not listed is denied.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::Principal;

/// The scope kind as stored in `membership_roles.scope` and sent on the wire.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ScopeKind {
    All,
    LegalEntity,
    OrgUnit,
    Team,
    #[serde(rename = "SELF")]
    OwnSelf,
}

impl ScopeKind {
    pub const fn db_value(self) -> &'static str {
        match self {
            ScopeKind::All => "ALL",
            ScopeKind::LegalEntity => "LEGAL_ENTITY",
            ScopeKind::OrgUnit => "ORG_UNIT",
            ScopeKind::Team => "TEAM",
            ScopeKind::OwnSelf => "SELF",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        Some(match value {
            "ALL" => ScopeKind::All,
            "LEGAL_ENTITY" => ScopeKind::LegalEntity,
            "ORG_UNIT" => ScopeKind::OrgUnit,
            "TEAM" => ScopeKind::Team,
            "SELF" => ScopeKind::OwnSelf,
            _ => return None,
        })
    }
}

/// One data scope of a role assignment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DataScope {
    All,
    LegalEntity(Uuid),
    OrgUnit(Uuid),
    Team,
    OwnSelf,
}

impl DataScope {
    pub const fn kind(self) -> ScopeKind {
        match self {
            DataScope::All => ScopeKind::All,
            DataScope::LegalEntity(_) => ScopeKind::LegalEntity,
            DataScope::OrgUnit(_) => ScopeKind::OrgUnit,
            DataScope::Team => ScopeKind::Team,
            DataScope::OwnSelf => ScopeKind::OwnSelf,
        }
    }

    /// From the three `membership_roles` columns; `None` when they do not fit together.
    pub fn from_parts(
        kind: ScopeKind,
        legal_entity_id: Option<Uuid>,
        org_unit_id: Option<Uuid>,
    ) -> Option<Self> {
        match (kind, legal_entity_id, org_unit_id) {
            (ScopeKind::All, None, None) => Some(DataScope::All),
            (ScopeKind::LegalEntity, Some(id), None) => Some(DataScope::LegalEntity(id)),
            (ScopeKind::OrgUnit, None, Some(id)) => Some(DataScope::OrgUnit(id)),
            (ScopeKind::Team, None, None) => Some(DataScope::Team),
            (ScopeKind::OwnSelf, None, None) => Some(DataScope::OwnSelf),
            _ => None,
        }
    }

    pub const fn legal_entity_id(self) -> Option<Uuid> {
        match self {
            DataScope::LegalEntity(id) => Some(id),
            _ => None,
        }
    }

    pub const fn org_unit_id(self) -> Option<Uuid> {
        match self {
            DataScope::OrgUnit(id) => Some(id),
            _ => None,
        }
    }

    /// Whether a holder of this scope may hand out `granted` to someone else (T-0040 AC-I1: nobody
    /// grants more than they hold). TEAM and SELF are relative to the holder, so they cover no
    /// grant to another person; only ALL covers them.
    pub fn covers_grant(self, granted: DataScope) -> bool {
        match (self, granted) {
            (DataScope::All, _) => true,
            (DataScope::LegalEntity(held), DataScope::LegalEntity(given)) => held == given,
            (DataScope::OrgUnit(held), DataScope::OrgUnit(given)) => held == given,
            _ => false,
        }
    }
}

/// Facts about a person's data, resolved by the module that owns it (people, Phase 4).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Subject {
    /// The person's membership in this tenant, if they have one (for SELF).
    pub membership_id: Option<Uuid>,
    /// The legal entity that employs the person.
    pub legal_entity_id: Option<Uuid>,
    /// The person's org unit followed by every unit above it.
    pub org_units: Vec<Uuid>,
    /// Memberships of the person's manager chain (direct manager first).
    pub managers: Vec<Uuid>,
}

/// What a permission is checked against.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// Company-wide data or configuration (settings, roles, users, all legal entities): only ALL.
    Tenant,
    /// Data of one legal entity (its record, its registrations).
    LegalEntity(Uuid),
    /// Data about one person.
    Subject(Subject),
}

/// The scopes under which a caller holds one permission. Empty = not held.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Grants(Vec<DataScope>);

impl Grants {
    pub fn none() -> Self {
        Grants(Vec::new())
    }

    pub fn new(scopes: impl IntoIterator<Item = DataScope>) -> Self {
        let mut scopes: Vec<DataScope> = scopes.into_iter().collect();
        scopes.dedup();
        Grants(scopes)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn scopes(&self) -> &[DataScope] {
        &self.0
    }

    /// Holds the permission over the whole company.
    pub fn has_all(&self) -> bool {
        self.0.contains(&DataScope::All)
    }

    /// Whether any grant covers `target` for `principal`.
    pub fn covers(&self, principal: &Principal, target: &Target) -> bool {
        self.0
            .iter()
            .any(|scope| scope_covers(*scope, principal, target))
    }
}

fn scope_covers(scope: DataScope, principal: &Principal, target: &Target) -> bool {
    match (scope, target) {
        (DataScope::All, _) => true,
        (DataScope::LegalEntity(held), Target::LegalEntity(id)) => held == *id,
        (DataScope::LegalEntity(held), Target::Subject(subject)) => {
            subject.legal_entity_id == Some(held)
        }
        (DataScope::OrgUnit(held), Target::Subject(subject)) => subject.org_units.contains(&held),
        (DataScope::Team, Target::Subject(subject)) => {
            subject.managers.contains(&principal.membership_id)
        }
        (DataScope::OwnSelf, Target::Subject(subject)) => {
            subject.membership_id == Some(principal.membership_id)
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use kernel::{TenantContext, TenantId, UserId};

    use super::*;

    fn principal() -> Principal {
        Principal {
            tenant: TenantContext {
                tenant_id: TenantId::generate(),
            },
            user_id: UserId::generate(),
            membership_id: Uuid::now_v7(),
        }
    }

    #[test]
    fn coverage_table() {
        let me = principal();
        let entity = Uuid::now_v7();
        let other_entity = Uuid::now_v7();
        let unit = Uuid::now_v7();
        let parent_unit = Uuid::now_v7();
        let myself = Target::Subject(Subject {
            membership_id: Some(me.membership_id),
            ..Subject::default()
        });
        let my_report = Target::Subject(Subject {
            membership_id: Some(Uuid::now_v7()),
            legal_entity_id: Some(entity),
            org_units: vec![unit, parent_unit],
            managers: vec![Uuid::now_v7(), me.membership_id],
        });
        let stranger = Target::Subject(Subject {
            membership_id: Some(Uuid::now_v7()),
            legal_entity_id: Some(other_entity),
            org_units: vec![Uuid::now_v7()],
            managers: vec![Uuid::now_v7()],
        });
        let cases = [
            (DataScope::All, &Target::Tenant, true),
            (DataScope::All, &stranger, true),
            (DataScope::LegalEntity(entity), &Target::Tenant, false),
            (
                DataScope::LegalEntity(entity),
                &Target::LegalEntity(entity),
                true,
            ),
            (
                DataScope::LegalEntity(entity),
                &Target::LegalEntity(other_entity),
                false,
            ),
            (DataScope::LegalEntity(entity), &my_report, true),
            (DataScope::LegalEntity(entity), &stranger, false),
            (DataScope::OrgUnit(parent_unit), &my_report, true),
            (DataScope::OrgUnit(parent_unit), &stranger, false),
            (DataScope::OrgUnit(parent_unit), &Target::Tenant, false),
            (DataScope::Team, &my_report, true),
            (DataScope::Team, &stranger, false),
            (DataScope::Team, &myself, false),
            (DataScope::Team, &Target::Tenant, false),
            (DataScope::OwnSelf, &myself, true),
            (DataScope::OwnSelf, &my_report, false),
            (DataScope::OwnSelf, &Target::Tenant, false),
            (DataScope::OwnSelf, &Target::LegalEntity(entity), false),
        ];
        for (scope, target, expected) in cases {
            assert_eq!(
                Grants::new([scope]).covers(&me, target),
                expected,
                "{scope:?} vs {target:?}"
            );
        }
        assert!(!Grants::none().covers(&me, &myself));
    }

    #[test]
    fn a_holder_grants_only_what_they_hold() {
        let a = Uuid::now_v7();
        let b = Uuid::now_v7();
        assert!(DataScope::All.covers_grant(DataScope::All));
        assert!(DataScope::All.covers_grant(DataScope::Team));
        assert!(DataScope::LegalEntity(a).covers_grant(DataScope::LegalEntity(a)));
        assert!(!DataScope::LegalEntity(a).covers_grant(DataScope::LegalEntity(b)));
        assert!(!DataScope::LegalEntity(a).covers_grant(DataScope::All));
        assert!(!DataScope::LegalEntity(a).covers_grant(DataScope::OwnSelf));
        assert!(!DataScope::Team.covers_grant(DataScope::Team));
        assert!(!DataScope::OwnSelf.covers_grant(DataScope::OwnSelf));
        assert!(DataScope::OrgUnit(a).covers_grant(DataScope::OrgUnit(a)));
    }

    #[test]
    fn scope_parts_round_trip() {
        let id = Uuid::now_v7();
        for scope in [
            DataScope::All,
            DataScope::LegalEntity(id),
            DataScope::OrgUnit(id),
            DataScope::Team,
            DataScope::OwnSelf,
        ] {
            let kind = ScopeKind::from_db(scope.kind().db_value()).unwrap();
            assert_eq!(
                DataScope::from_parts(kind, scope.legal_entity_id(), scope.org_unit_id()),
                Some(scope)
            );
        }
        assert_eq!(DataScope::from_parts(ScopeKind::All, Some(id), None), None);
        assert_eq!(
            DataScope::from_parts(ScopeKind::LegalEntity, None, None),
            None
        );
        assert_eq!(ScopeKind::from_db("all"), None);
        assert_eq!(
            serde_json::to_value(ScopeKind::OwnSelf).unwrap(),
            serde_json::json!("SELF")
        );
    }
}
