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

/// Reach of one grant of a role (T-0145, `role_permissions.reach`): how far the permission goes
/// INSIDE the scope the role was assigned with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum GrantReach {
    /// Only the holder himself.
    #[serde(rename = "SELF")]
    OwnSelf,
    /// The holder's reports (manager chain).
    Team,
    /// Whatever the assignment scope is (the default: the behaviour before T-0145).
    Assigned,
}

impl GrantReach {
    pub const fn db_value(self) -> &'static str {
        match self {
            GrantReach::OwnSelf => "SELF",
            GrantReach::Team => "TEAM",
            GrantReach::Assigned => "ASSIGNED",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        Some(match value {
            "SELF" => GrantReach::OwnSelf,
            "TEAM" => GrantReach::Team,
            "ASSIGNED" => GrantReach::Assigned,
            _ => return None,
        })
    }

    /// Whether `self` reaches at least as far as `other` in every assignment (ASSIGNED ⊇ TEAM,
    /// ASSIGNED ⊇ SELF; TEAM and SELF do not contain each other: SELF is not in one's own team).
    pub fn contains(self, other: GrantReach) -> bool {
        self == other || self == GrantReach::Assigned
    }
}

/// A part of the company a TEAM / SELF reach is narrowed to by the assignment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Area {
    LegalEntity(Uuid),
    /// The unit and every unit below it.
    OrgUnit(Uuid),
}

impl Area {
    fn covers(self, subject: &Subject) -> bool {
        match self {
            Area::LegalEntity(id) => subject.legal_entity_id == Some(id),
            Area::OrgUnit(id) => subject.org_units.contains(&id),
        }
    }
}

/// One data scope of a role assignment, or the overlap of a grant reach with one (T-0145).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DataScope {
    All,
    LegalEntity(Uuid),
    OrgUnit(Uuid),
    Team,
    OwnSelf,
    /// The holder's reports who are also in the area (TEAM grant × LEGAL_ENTITY / ORG_UNIT assignment).
    TeamIn(Area),
    /// The holder himself while he is in the area (SELF grant × LEGAL_ENTITY / ORG_UNIT assignment).
    OwnSelfIn(Area),
}

impl DataScope {
    /// The kind of an ASSIGNMENT scope. An overlap (`TeamIn` / `OwnSelfIn`) is never stored as an
    /// assignment; it reports TEAM / SELF.
    pub const fn kind(self) -> ScopeKind {
        match self {
            DataScope::All => ScopeKind::All,
            DataScope::LegalEntity(_) => ScopeKind::LegalEntity,
            DataScope::OrgUnit(_) => ScopeKind::OrgUnit,
            DataScope::Team | DataScope::TeamIn(_) => ScopeKind::Team,
            DataScope::OwnSelf | DataScope::OwnSelfIn(_) => ScopeKind::OwnSelf,
        }
    }

    /// The overlap of this assignment scope with a grant reach; `None` when it is empty (a TEAM
    /// grant on a SELF assignment, a SELF grant on a TEAM assignment).
    pub const fn narrow(self, reach: GrantReach) -> Option<DataScope> {
        match (reach, self) {
            (GrantReach::Assigned, scope) => Some(scope),
            (GrantReach::Team, DataScope::All | DataScope::Team) => Some(DataScope::Team),
            (GrantReach::Team, DataScope::LegalEntity(id)) => {
                Some(DataScope::TeamIn(Area::LegalEntity(id)))
            }
            (GrantReach::Team, DataScope::OrgUnit(id)) => {
                Some(DataScope::TeamIn(Area::OrgUnit(id)))
            }
            (GrantReach::Team, DataScope::TeamIn(area)) => Some(DataScope::TeamIn(area)),
            (GrantReach::Team, DataScope::OwnSelf | DataScope::OwnSelfIn(_)) => None,
            (GrantReach::OwnSelf, DataScope::All | DataScope::OwnSelf) => Some(DataScope::OwnSelf),
            (GrantReach::OwnSelf, DataScope::LegalEntity(id)) => {
                Some(DataScope::OwnSelfIn(Area::LegalEntity(id)))
            }
            (GrantReach::OwnSelf, DataScope::OrgUnit(id)) => {
                Some(DataScope::OwnSelfIn(Area::OrgUnit(id)))
            }
            (GrantReach::OwnSelf, DataScope::OwnSelfIn(area)) => Some(DataScope::OwnSelfIn(area)),
            (GrantReach::OwnSelf, DataScope::Team | DataScope::TeamIn(_)) => None,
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

/// The kind of an effective scope as sent on the wire (spec 06 §4: the server computes the reach text).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EffectiveScopeKind {
    All,
    LegalEntity,
    OrgUnit,
    Team,
    #[serde(rename = "SELF")]
    OwnSelf,
    TeamInLegalEntity,
    TeamInOrgUnit,
    #[serde(rename = "SELF_IN_LEGAL_ENTITY")]
    OwnSelfInLegalEntity,
    #[serde(rename = "SELF_IN_ORG_UNIT")]
    OwnSelfInOrgUnit,
}

/// A [`DataScope`] as sent on the wire.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EffectiveScope {
    pub kind: EffectiveScopeKind,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub legal_entity_id: Option<Uuid>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub org_unit_id: Option<Uuid>,
}

impl From<DataScope> for EffectiveScope {
    fn from(scope: DataScope) -> Self {
        let (kind, legal_entity_id, org_unit_id) = match scope {
            DataScope::All => (EffectiveScopeKind::All, None, None),
            DataScope::LegalEntity(id) => (EffectiveScopeKind::LegalEntity, Some(id), None),
            DataScope::OrgUnit(id) => (EffectiveScopeKind::OrgUnit, None, Some(id)),
            DataScope::Team => (EffectiveScopeKind::Team, None, None),
            DataScope::OwnSelf => (EffectiveScopeKind::OwnSelf, None, None),
            DataScope::TeamIn(Area::LegalEntity(id)) => {
                (EffectiveScopeKind::TeamInLegalEntity, Some(id), None)
            }
            DataScope::TeamIn(Area::OrgUnit(id)) => {
                (EffectiveScopeKind::TeamInOrgUnit, None, Some(id))
            }
            DataScope::OwnSelfIn(Area::LegalEntity(id)) => {
                (EffectiveScopeKind::OwnSelfInLegalEntity, Some(id), None)
            }
            DataScope::OwnSelfIn(Area::OrgUnit(id)) => {
                (EffectiveScopeKind::OwnSelfInOrgUnit, None, Some(id))
            }
        };
        EffectiveScope {
            kind,
            legal_entity_id,
            org_unit_id,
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
        (DataScope::TeamIn(area), Target::Subject(subject)) => {
            subject.managers.contains(&principal.membership_id) && area.covers(subject)
        }
        (DataScope::OwnSelfIn(area), Target::Subject(subject)) => {
            subject.membership_id == Some(principal.membership_id) && area.covers(subject)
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
    fn grant_reach_narrows_the_assignment_scope() {
        let me = principal();
        let jeddah = Uuid::now_v7();
        let riyadh = Uuid::now_v7();
        let unit = Uuid::now_v7();
        let report_in_jeddah = Target::Subject(Subject {
            membership_id: Some(Uuid::now_v7()),
            legal_entity_id: Some(jeddah),
            org_units: vec![unit],
            managers: vec![me.membership_id],
        });
        let report_in_riyadh = Target::Subject(Subject {
            membership_id: Some(Uuid::now_v7()),
            legal_entity_id: Some(riyadh),
            org_units: vec![Uuid::now_v7()],
            managers: vec![me.membership_id],
        });
        let stranger_in_jeddah = Target::Subject(Subject {
            membership_id: Some(Uuid::now_v7()),
            legal_entity_id: Some(jeddah),
            org_units: vec![unit],
            managers: vec![Uuid::now_v7()],
        });
        let me_in_jeddah = Target::Subject(Subject {
            membership_id: Some(me.membership_id),
            legal_entity_id: Some(jeddah),
            org_units: vec![unit],
            managers: Vec::new(),
        });
        let me_in_riyadh = Target::Subject(Subject {
            membership_id: Some(me.membership_id),
            legal_entity_id: Some(riyadh),
            ..Subject::default()
        });
        let entity = DataScope::LegalEntity(jeddah);
        // (assignment, reach, target, covered)
        let cases = [
            // ASSIGNED keeps the assignment scope exactly (today's behaviour).
            (entity, GrantReach::Assigned, &stranger_in_jeddah, true),
            (entity, GrantReach::Assigned, &report_in_riyadh, false),
            (DataScope::All, GrantReach::Assigned, &Target::Tenant, true),
            // TEAM × entity = own reports in Jeddah only (spec 06 §10 check 2).
            (entity, GrantReach::Team, &report_in_jeddah, true),
            (entity, GrantReach::Team, &report_in_riyadh, false),
            (entity, GrantReach::Team, &stranger_in_jeddah, false),
            (
                entity,
                GrantReach::Team,
                &Target::LegalEntity(jeddah),
                false,
            ),
            (
                DataScope::OrgUnit(unit),
                GrantReach::Team,
                &report_in_jeddah,
                true,
            ),
            (
                DataScope::OrgUnit(unit),
                GrantReach::Team,
                &report_in_riyadh,
                false,
            ),
            (DataScope::All, GrantReach::Team, &report_in_riyadh, true),
            (DataScope::All, GrantReach::Team, &stranger_in_jeddah, false),
            (DataScope::All, GrantReach::Team, &Target::Tenant, false),
            // SELF × entity = the holder himself while he is in Jeddah.
            (entity, GrantReach::OwnSelf, &me_in_jeddah, true),
            (entity, GrantReach::OwnSelf, &me_in_riyadh, false),
            (entity, GrantReach::OwnSelf, &report_in_jeddah, false),
            (DataScope::All, GrantReach::OwnSelf, &me_in_riyadh, true),
            (DataScope::All, GrantReach::OwnSelf, &Target::Tenant, false),
        ];
        for (assignment, reach, target, expected) in cases {
            let narrowed = assignment.narrow(reach).expect("non-empty overlap");
            assert_eq!(
                Grants::new([narrowed]).covers(&me, target),
                expected,
                "{assignment:?} × {reach:?} vs {target:?}"
            );
        }
        // Empty overlaps.
        assert_eq!(DataScope::OwnSelf.narrow(GrantReach::Team), None);
        assert_eq!(DataScope::Team.narrow(GrantReach::OwnSelf), None);
        // Narrowing never widens: a narrowed scope is not company-wide and hands out nothing.
        for scope in [
            DataScope::All,
            entity,
            DataScope::OrgUnit(unit),
            DataScope::Team,
        ] {
            for reach in [GrantReach::Team, GrantReach::OwnSelf] {
                if let Some(narrowed) = scope.narrow(reach) {
                    assert!(!Grants::new([narrowed]).has_all());
                    assert!(!narrowed.covers_grant(DataScope::OwnSelf));
                }
            }
        }
        assert!(GrantReach::Assigned.contains(GrantReach::Team));
        assert!(!GrantReach::Team.contains(GrantReach::OwnSelf));
        assert!(!GrantReach::OwnSelf.contains(GrantReach::Assigned));
        for reach in [GrantReach::OwnSelf, GrantReach::Team, GrantReach::Assigned] {
            assert_eq!(GrantReach::from_db(reach.db_value()), Some(reach));
        }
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
