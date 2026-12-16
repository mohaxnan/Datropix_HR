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

mod common;
pub mod contracts;
mod crypto;
pub mod demo;
pub mod directory;
pub mod documents;
pub mod employees;
pub mod entities;
pub mod events;
pub mod heads;
pub mod insights;
pub mod letters;
pub mod org_units;
pub mod payroll;
pub mod positions;
pub mod reporting;
pub mod service_dates;

use access::{Caller, DefaultRole, Permission, PermissionDef};
use db::Database;
use secrets::Keyring;

/// View employees, org units, positions, documents, contracts and history.
pub const EMPLOYEE_READ: Permission = Permission::new("people.employee.read");
/// Create and change employees, org units, positions, documents and contracts.
pub const EMPLOYEE_WRITE: Permission = Permission::new("people.employee.write");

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
];

/// What every service needs: the pool, the tenant keyring (field encryption) and the caller.
#[derive(Clone, Copy)]
pub struct Ctx<'a> {
    pub database: &'a Database,
    pub keyring: Option<&'a Keyring>,
    pub caller: &'a Caller<'a>,
}
