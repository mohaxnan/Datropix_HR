//! Layer 0 shared kernel (architecture/module-boundaries.md).
//!
//! Pure shared types every module uses: money, typed IDs, dates, instants, pagination,
//! request/tenant context, the standard error, the clock abstraction and PII marking.
//! Their JSON wire formats are the ones published in contracts/openapi.yaml. No business logic, no I/O, no
//! database access, no logging setup (process runtime lives in the `runtime` crate).

pub mod clock;
pub mod context;
pub mod dates;
pub mod error;
pub mod iban;
pub mod ids;
pub mod instant;
pub mod money;
#[cfg(feature = "openapi")]
mod openapi;
pub mod pagination;
pub mod people;
pub mod pii;

#[cfg(feature = "test-util")]
pub use clock::FakeClock;
pub use clock::{Clock, SystemClock};
pub use context::{ClientKind, RequestContext, RequestId, TenantContext};
pub use dates::{CalendarSource, CivilDate, HijriDate, RecordedDate};
pub use error::{AppError, ErrorCode, FieldError};
pub use ids::{TenantId, UserId};
pub use instant::Timestamp;
pub use money::Money;
pub use pagination::{InvalidCursor, PageInfo, PageRequest};
pub use people::EmployeeRef;
pub use pii::Pii;

/// Re-exports used by kernel macros (`typed_id!`) so calling crates need no extra dependencies.
#[doc(hidden)]
pub mod __private {
    pub use serde;
    pub use uuid;
}
