//! Layer 2 `people` (architecture/module-boundaries.md): core HR of ONE tenant — employees, the
//! organisation tree, positions, identity documents, contracts and the employment history (tables
//! of migration 0016, domain-model §2 + gov fields §7/§10). Card T-0117.
//!
//! Every API service opens the caller's tenant transaction, checks `people.employee.read` or
//! `people.employee.write` through [`access::Caller`] FIRST, and every mutation writes its audit
//! event in the same transaction ([`audit::record`]; identity numbers and IBAN are never in an
//! audit value, only "changed" flags).
//!
//! Identity numbers (national ID, iqama, passport, document numbers) and the IBAN are stored only
//! as AES-256-GCM ciphertext + HMAC blind index through the tenant keyring ([`secrets::Keyring`],
//! ADR-0013). A process without a keyring can still serve everything that does not touch them;
//! a request that needs one answers 500 and logs `field encryption is not configured`.

pub mod areas;
pub mod business_units;
pub mod chart;
mod common;
pub mod contact;
pub mod contract_reviews;
pub mod contracts;
pub mod countries;
mod crypto;
pub mod custom_fields;
pub mod demo;
pub mod dependants;
pub mod directory;
pub mod documents;
pub mod drafts;
pub mod emergency;
pub mod employee_list;
pub mod employee_views;
pub mod employees;
pub mod employment_changes;
pub mod entities;
pub mod events;
pub mod fences;
pub mod file_update;
pub mod grades;
pub mod groups;
pub mod heads;
pub mod home;
pub mod housing_item;
pub mod identity_numbers;
pub mod insights;
mod insurance_dates;
pub mod invitations;
pub mod letters;
pub mod org_units;
pub mod overview;
pub mod papers;
pub mod pay_change_notices;
pub mod pay_changes;
pub mod payroll;
pub mod payroll_details;
mod personal;
pub mod placements;
pub mod places;
pub mod positions;
pub mod prehire;
pub mod probation;
pub mod qualifications;
pub mod reporting;
pub mod service_dates;
pub mod structure;
pub mod work_locations;

use access::{Caller, DefaultRole, Permission, PermissionDef};
use db::{Database, TenantTx};
use kernel::AppError;
use secrets::Keyring;

/// View employees, org units, positions, documents, contracts and history.
pub const EMPLOYEE_READ: Permission = Permission::new("people.employee.read");
/// Create and change employees, org units, positions, documents and contracts.
pub const EMPLOYEE_WRITE: Permission = Permission::new("people.employee.write");

/// View home address, personal e-mail, emergency contacts and dependants (T-0200): apart from the
/// file itself, and every opening is audited.
pub const PERSONAL_READ: Permission = Permission::new("people.personal.read");
/// Change home address, personal e-mail, emergency contacts and dependants (T-0200).
pub const PERSONAL_WRITE: Permission = Permission::new("people.personal.write");
/// Show a whole account number of an employee (IBAN, payroll card, foreign account), one at a time and audited
/// (T-0116 s788-1); every other read shows them masked. The same right shows a whole identity number (national ID,
/// iqama, passport, identity document; T-0116 q818-1, `identity_numbers`): the catalog text stays as migrated
/// (0103), the roles editor shows the translated label that names both.
pub const PAYROLL_DETAILS_REVEAL: Permission = Permission::new("people.payroll_details.reveal");

/// Every permission this crate checks, with its default roles (OWNER holds every permission).
pub const PERMISSIONS: &[PermissionDef] = &[
    PermissionDef {
        permission: EMPLOYEE_READ,
        description: "View employees, org units, positions, documents, contracts and history",
        roles: &[DefaultRole::HrAdmin, DefaultRole::HrOfficer],
    },
    PermissionDef {
        permission: EMPLOYEE_WRITE,
        description: "Create and change employees, org units, positions, documents and contracts",
        roles: &[DefaultRole::HrAdmin, DefaultRole::HrOfficer],
    },
    PermissionDef {
        permission: PERSONAL_READ,
        description: "View home address, personal e-mail, emergency contacts and dependants of employees",
        roles: &[DefaultRole::HrAdmin, DefaultRole::HrOfficer],
    },
    PermissionDef {
        permission: PERSONAL_WRITE,
        description: "Change home address, personal e-mail, emergency contacts and dependants of employees",
        roles: &[DefaultRole::HrAdmin, DefaultRole::HrOfficer],
    },
    // HR admin by default (orch decision on #818); every reveal is audited. A company can take it away in the roles
    // editor. Existing companies get it when the default roles are next aligned (`sync_system_roles`).
    PermissionDef {
        permission: PAYROLL_DETAILS_REVEAL,
        description: "Show the whole bank account, payroll card or foreign account number of an employee",
        roles: &[DefaultRole::HrAdmin],
    },
];

/// What every service needs: the pool, the tenant keyring (field encryption) and the caller.
#[derive(Clone, Copy)]
pub struct Ctx<'a> {
    pub database: &'a Database,
    pub keyring: Option<&'a Keyring>,
    pub caller: &'a Caller<'a>,
}

impl Ctx<'_> {
    /// The caller's tenant transaction, with `permission` checked for the whole company FIRST.
    pub(crate) async fn begin(&self, permission: Permission) -> Result<TenantTx, AppError> {
        let mut tx = self
            .database
            .begin_tenant(&self.caller.principal.tenant)
            .await?;
        self.caller.require(&mut tx, permission).await?;
        Ok(tx)
    }
}
