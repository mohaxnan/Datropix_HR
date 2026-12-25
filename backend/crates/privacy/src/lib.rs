//! Privacy (PDPL) parts every module can use (card T-0242 slice 4, migration 0078):
//!
//! - [`notice`]: the registry of privacy notices. A notice's version is the SHA-256 of its text and the values it
//!   shows, so a changed text, retention period or privacy contact is a new version that is shown again.
//! - [`acks`]: "I have read this" (`privacy_notice_acks`). A notice acknowledgement, NOT consent: insert-only, no
//!   withdraw anywhere.
//! - [`holds`]: per-employee legal holds (PDPL L 18(2)(b)). While one is active the employee's kept punch positions
//!   are not deleted. Placed by hand or from a discipline case, lifted with a reason, never deleted.
//! - [`data_map`]: the data-map rows of the personal data the self-punch keeps (spec ux/04 §3) and the privacy-policy
//!   line generated from them.
//! - [`ledger`]: the deletion-ledger port (ADR-0013 A1.8 + A2): a deletion writes an intent before it commits and one
//!   outcome after, so a restored backup can be cleaned again.
//! - [`OpenCases`]: the port through which the discipline module names the employee days an open case covers.
//!
//! Free texts (hold reasons) are personal data: never logged, never audited.

pub mod acks;
pub mod data_map;
pub mod holds;
pub mod ledger;
pub mod notice;

use std::future::Future;
use std::pin::Pin;

use access::{DefaultRole, Permission, PermissionDef};
use chrono::{DateTime, FixedOffset, NaiveDate, Utc};
use db::{DbError, TenantTx};
use kernel::{AppError, FieldError};
use uuid::Uuid;

/// Place and lift legal holds (HR admin by default).
pub const HOLD_MANAGE: Permission = Permission::new("privacy.hold.manage");

/// Every permission this crate checks, with its default roles (OWNER holds every permission). The description
/// equals the catalog row of migration 0078.
pub const PERMISSIONS: &[PermissionDef] = &[PermissionDef {
    permission: HOLD_MANAGE,
    description: "Place and lift legal holds on personal data",
    roles: &[DefaultRole::HrAdmin],
}];

/// A boxed future of this crate's ports.
pub type PortFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, AppError>> + Send + 'a>>;

/// One employee day an open case covers (the positions of that day are kept).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct CaseDay {
    pub employee_id: Uuid,
    pub day: NaiveDate,
}

/// The days open cases of other modules cover, read in the caller's tenant transaction. The discipline module
/// implements it (an open violation, an objection that waits for an answer); the binaries wire it.
pub trait OpenCases: Send + Sync {
    fn open_case_days<'a>(&'a self, tx: &'a mut TenantTx) -> PortFuture<'a, Vec<CaseDay>>;
}

/// No other module's cases (tests, and a binary that does not wire one).
#[derive(Debug, Clone, Copy, Default)]
pub struct NoOpenCases;

impl OpenCases for NoOpenCases {
    fn open_case_days<'a>(&'a self, _tx: &'a mut TenantTx) -> PortFuture<'a, Vec<CaseDay>> {
        Box::pin(async { Ok(Vec::new()) })
    }
}

/// Saudi Arabia is UTC+03:00 all year (no daylight saving time).
const SAUDI_UTC_OFFSET_SECONDS: i32 = 3 * 3600;

/// The Saudi calendar day of an instant.
pub fn saudi_date(at: DateTime<Utc>) -> NaiveDate {
    FixedOffset::east_opt(SAUDI_UTC_OFFSET_SECONDS)
        .map(|offset| at.with_timezone(&offset).date_naive())
        .unwrap_or_else(|| at.date_naive())
}

pub(crate) fn query_failed(what: &'static str) -> impl FnOnce(sqlx::Error) -> AppError {
    move |error| {
        let error = DbError::from(error);
        tracing::error!(
            sqlstate = error.sqlstate().as_deref().unwrap_or("none"),
            what,
            "privacy statement failed"
        );
        AppError::from(error)
    }
}

pub(crate) fn field_error(field: impl Into<String>, code: &str) -> FieldError {
    FieldError {
        field: field.into(),
        code: code.to_owned(),
    }
}

pub(crate) fn invalid(field: &str, code: &str) -> AppError {
    AppError::validation(vec![field_error(field, code)])
}
