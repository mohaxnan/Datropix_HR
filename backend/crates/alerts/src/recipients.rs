//! Who receives an alert about a person (card T-0130 D3): the holders of a permission whose grant
//! scope covers the person (ALL, his legal entity, an org unit above him, TEAM over him, SELF) —
//! decided by `access` alone ([`access::Grants::covers`]). The subject facts come from the module
//! that owns the person (people: `directory::subject_of_employee`).

use std::collections::BTreeSet;

use access::{Grants, Permission, Principal, Subject, Target};
use db::TenantTx;
use kernel::AppError;
use uuid::Uuid;

/// The active holders of one permission, with their grants. Read once, then asked per subject.
#[derive(Debug, Clone, Default)]
pub struct Holders(Vec<(Principal, Grants)>);

impl Holders {
    pub async fn of(tx: &mut TenantTx, permission: Permission) -> Result<Self, AppError> {
        Ok(Holders(access::permission_holders(tx, permission).await?))
    }

    pub fn new(holders: Vec<(Principal, Grants)>) -> Self {
        Holders(holders)
    }

    /// The memberships whose grants cover `subject`.
    pub fn covering(&self, subject: &Subject) -> Vec<Uuid> {
        let target = Target::Subject(subject.clone());
        self.0
            .iter()
            .filter(|(principal, grants)| grants.covers(principal, &target))
            .map(|(principal, _)| principal.membership_id)
            .collect()
    }

    /// The memberships holding the permission company-wide (an alert about no person).
    pub fn company_wide(&self) -> Vec<Uuid> {
        self.0
            .iter()
            .filter(|(_, grants)| grants.has_all())
            .map(|(principal, _)| principal.membership_id)
            .collect()
    }

    /// Whether `membership_id` holds the permission with a scope covering `subject`.
    pub fn covers(&self, membership_id: Uuid, subject: &Subject) -> bool {
        let target = Target::Subject(subject.clone());
        self.0.iter().any(|(principal, grants)| {
            principal.membership_id == membership_id && grants.covers(principal, &target)
        })
    }
}

/// The recipients of an HR alert about `subject` (D3): `hr` holders covering him, plus his DIRECT
/// manager when the manager's `manager_view` grants cover him. Sorted, no duplicates.
pub fn hr_and_direct_manager(hr: &Holders, manager_view: &Holders, subject: &Subject) -> Vec<Uuid> {
    let mut recipients: BTreeSet<Uuid> = hr.covering(subject).into_iter().collect();
    if let Some(manager) = subject.managers.first()
        && manager_view.covers(*manager, subject)
    {
        recipients.insert(*manager);
    }
    recipients.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use access::DataScope;
    use kernel::{TenantContext, TenantId, UserId};

    use super::*;

    fn principal(tenant: TenantContext) -> Principal {
        Principal {
            tenant,
            user_id: UserId::generate(),
            membership_id: Uuid::now_v7(),
        }
    }

    #[test]
    fn covering_follows_the_access_scopes() {
        let tenant = TenantContext {
            tenant_id: TenantId::generate(),
        };
        let entity = Uuid::now_v7();
        let unit = Uuid::now_v7();
        let company = principal(tenant);
        let entity_hr = principal(tenant);
        let other_entity_hr = principal(tenant);
        let unit_hr = principal(tenant);
        let manager = principal(tenant);
        let other_manager = principal(tenant);
        let hr = Holders::new(vec![
            (company, Grants::new([DataScope::All])),
            (entity_hr, Grants::new([DataScope::LegalEntity(entity)])),
            (
                other_entity_hr,
                Grants::new([DataScope::LegalEntity(Uuid::now_v7())]),
            ),
            (unit_hr, Grants::new([DataScope::OrgUnit(unit)])),
        ]);
        let manager_view = Holders::new(vec![
            (manager, Grants::new([DataScope::Team])),
            (other_manager, Grants::new([DataScope::Team])),
        ]);
        let subject = Subject {
            membership_id: None,
            legal_entity_id: Some(entity),
            org_units: vec![unit],
            managers: vec![manager.membership_id, other_manager.membership_id],
        };
        let mut expected = vec![
            company.membership_id,
            entity_hr.membership_id,
            unit_hr.membership_id,
            manager.membership_id,
        ];
        expected.sort();
        // Only the DIRECT manager, not the second level; never an HR of another entity.
        assert_eq!(
            hr_and_direct_manager(&hr, &manager_view, &subject),
            expected
        );
        assert_eq!(hr.company_wide(), vec![company.membership_id]);
        // A direct manager without a covering grant gets nothing.
        let no_view = Holders::default();
        assert!(
            !hr_and_direct_manager(&hr, &no_view, &subject).contains(&manager.membership_id)
        );
    }
}
