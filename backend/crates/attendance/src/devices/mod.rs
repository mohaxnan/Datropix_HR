//! Device binding of the phone channel (card T-0242 slice 3, migration 0080): one phone per employee.
//!
//! - **Identity of a phone.** The app makes a random 32-byte key once and sends it in [`DEVICE_KEY_HEADER`] (base64url
//!   without padding, 43 characters). Only `SHA-256(tenant id || key)` is stored ([`DeviceKey::hash_in`]): the same phone
//!   in two companies gives two unrelated values (hardening S3-8). The key and its hash are never logged, audited, put
//!   in an approval request or answered; [`DeviceKey`]'s `Debug` prints nothing of it.
//! - **The gate** ([`gate`]): decided by the session's client kind (T-0245), never by the header. A `WEB` session is
//!   never bound and never checked. A `MOBILE_APP` session, when the company's mode (`time.device_binding.mode`) is not
//!   `OFF`, is checked on every request: no / malformed / unknown key = not bound. The first phone request of an employee
//!   with no ACTIVE phone binds that key by itself. `BLOCK_APP` refuses every route of an unbound phone except an
//!   allow-list (the api's layer); `BLOCK_PUNCH` refuses only the punch ([`crate::self_punch`]).
//! - **A new phone** ([`binding`]): a binding request through the approvals engine (built-in type
//!   [`BINDING_TYPE_CODE`]); the company's chain decides, no approver is assumed here. Approved: the new phone becomes
//!   ACTIVE and the old one REPLACED, re-checked under a row lock (the key bound elsewhere meanwhile: FAILED, nothing
//!   changes).
//! - **HR** ([`manage`]): `time.device.manage` plus a reach on the employee lists his phones and releases one (reason
//!   required, audited); his next phone request binds again.

pub mod binding;
pub mod gate;
pub mod manage;

use std::fmt;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use kernel::{CivilDate, Timestamp};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

pub use binding::{BINDING_TYPE_CODE, binding_type};
pub use gate::{DeviceCheck, DeviceVerdict, check_phone};

/// The request header that carries the phone's key (app sessions only).
pub const DEVICE_KEY_HEADER: &str = "x-device-key";
/// The field name a key problem is reported under.
pub const DEVICE_KEY_FIELD: &str = "x_device_key";
/// Bytes of a device key.
pub const DEVICE_KEY_BYTES: usize = 32;
/// The longest label of a phone (e.g. "iPhone 15").
pub const MAX_LABEL: usize = 60;

/// A phone's 32-byte key, read from [`DEVICE_KEY_HEADER`]. Never printed, serialized or stored.
#[derive(Clone, PartialEq, Eq)]
pub struct DeviceKey([u8; DEVICE_KEY_BYTES]);

impl DeviceKey {
    /// The key from its header text: base64url without padding, exactly 32 bytes. `None` for anything else.
    pub fn parse(text: &str) -> Option<Self> {
        let bytes = URL_SAFE_NO_PAD.decode(text.trim()).ok()?;
        <[u8; DEVICE_KEY_BYTES]>::try_from(bytes.as_slice())
            .ok()
            .map(DeviceKey)
    }

    /// What is stored: SHA-256 of the company's id bytes followed by the key bytes.
    pub fn hash_in(&self, tenant_id: Uuid) -> [u8; 32] {
        let mut hasher = Sha256::new();
        hasher.update(tenant_id.as_bytes());
        hasher.update(self.0);
        hasher.finalize().into()
    }
}

impl fmt::Debug for DeviceKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("DeviceKey(<redacted>)")
    }
}

/// The phone's system, as the app reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DevicePlatform {
    Ios,
    Android,
}

impl DevicePlatform {
    pub const fn db_value(self) -> &'static str {
        match self {
            DevicePlatform::Ios => "IOS",
            DevicePlatform::Android => "ANDROID",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        [DevicePlatform::Ios, DevicePlatform::Android]
            .into_iter()
            .find(|platform| platform.db_value() == value)
    }
}

/// Where a phone row stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DeviceStatus {
    /// A binding request waits in approval.
    Pending,
    /// The employee's bound phone (at most one).
    Active,
    /// Was bound; another phone was approved after it.
    Replaced,
    /// Was bound; HR released it.
    Released,
    /// The binding request was rejected.
    Rejected,
    /// The binding request was withdrawn or cancelled.
    Cancelled,
    /// Approved, but the key was bound to someone else meanwhile: nothing changed.
    Failed,
}

impl DeviceStatus {
    pub const ALL: [DeviceStatus; 7] = [
        DeviceStatus::Pending,
        DeviceStatus::Active,
        DeviceStatus::Replaced,
        DeviceStatus::Released,
        DeviceStatus::Rejected,
        DeviceStatus::Cancelled,
        DeviceStatus::Failed,
    ];

    pub const fn db_value(self) -> &'static str {
        match self {
            DeviceStatus::Pending => "PENDING",
            DeviceStatus::Active => "ACTIVE",
            DeviceStatus::Replaced => "REPLACED",
            DeviceStatus::Released => "RELEASED",
            DeviceStatus::Rejected => "REJECTED",
            DeviceStatus::Cancelled => "CANCELLED",
            DeviceStatus::Failed => "FAILED",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|status| status.db_value() == value)
    }
}

/// How a phone row came to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DeviceOrigin {
    /// Bound by itself on the first phone request of an employee with no bound phone.
    FirstBind,
    /// Through an approved binding request.
    Request,
}

impl DeviceOrigin {
    pub const fn db_value(self) -> &'static str {
        match self {
            DeviceOrigin::FirstBind => "FIRST_BIND",
            DeviceOrigin::Request => "REQUEST",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        [DeviceOrigin::FirstBind, DeviceOrigin::Request]
            .into_iter()
            .find(|origin| origin.db_value() == value)
    }
}

/// One phone of an employee (or his binding request). No key, no hash.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Device {
    pub id: Uuid,
    pub status: DeviceStatus,
    pub origin: DeviceOrigin,
    /// Null for a phone bound on its first request (the app sends no platform then).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub platform: Option<DevicePlatform>,
    /// The phone's model name as the app reported it, e.g. "iPhone 15"; null when bound on its first request.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub label: Option<String>,
    pub requested_at: Timestamp,
    /// When it became the bound phone; null while pending or when never bound.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub bound_at: Option<Timestamp>,
    /// The Saudi date of its last request (a date only, never a time).
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub last_seen_on: Option<CivilDate>,
    /// When it stopped being bound or pending.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub ended_at: Option<Timestamp>,
    /// The approval request of a binding request.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub approval_request_id: Option<Uuid>,
}

/// Columns of [`to_device`], prefixed for a `time_devices d` alias.
macro_rules! device_columns {
    () => {
        "d.id, d.status, d.origin, d.platform, d.label, d.requested_at, d.bound_at, d.last_seen_on, d.ended_at, \
         d.approval_request_id"
    };
}
pub(crate) use device_columns;

pub(crate) fn to_device(row: &sqlx::postgres::PgRow) -> Result<Device, sqlx::Error> {
    use chrono::{DateTime, NaiveDate, Utc};
    use sqlx::Row;
    let decode = |column: &str| sqlx::Error::ColumnDecode {
        index: column.to_owned(),
        source: "unknown value".into(),
    };
    let status: String = row.try_get("status")?;
    let origin: String = row.try_get("origin")?;
    let platform: Option<String> = row.try_get("platform")?;
    Ok(Device {
        id: row.try_get("id")?,
        status: DeviceStatus::from_db(&status).ok_or_else(|| decode("status"))?,
        origin: DeviceOrigin::from_db(&origin).ok_or_else(|| decode("origin"))?,
        platform: platform
            .map(|value| DevicePlatform::from_db(&value).ok_or_else(|| decode("platform")))
            .transpose()?,
        label: row.try_get("label")?,
        requested_at: Timestamp::from_datetime(row.try_get::<DateTime<Utc>, _>("requested_at")?),
        bound_at: row
            .try_get::<Option<DateTime<Utc>>, _>("bound_at")?
            .map(Timestamp::from_datetime),
        last_seen_on: row
            .try_get::<Option<NaiveDate>, _>("last_seen_on")?
            .map(CivilDate::from_naive),
        ended_at: row
            .try_get::<Option<DateTime<Utc>>, _>("ended_at")?
            .map(Timestamp::from_datetime),
        approval_request_id: row.try_get("approval_request_id")?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_43_base64url_characters_of_32_bytes() {
        let text = URL_SAFE_NO_PAD.encode([7u8; 32]);
        assert_eq!(text.len(), 43);
        assert!(DeviceKey::parse(&text).is_some());
        // Padding, the standard alphabet, other lengths and junk are refused.
        assert!(DeviceKey::parse(&format!("{text}=")).is_none());
        assert!(DeviceKey::parse(&URL_SAFE_NO_PAD.encode([7u8; 31])).is_none());
        assert!(DeviceKey::parse(&URL_SAFE_NO_PAD.encode([7u8; 33])).is_none());
        assert!(DeviceKey::parse("").is_none());
        assert!(DeviceKey::parse("not a key").is_none());
        let plus = "+".repeat(43);
        assert!(DeviceKey::parse(&plus).is_none());
    }

    #[test]
    fn the_hash_depends_on_the_company_and_debug_prints_no_key() {
        let key = DeviceKey::parse(&URL_SAFE_NO_PAD.encode([9u8; 32])).unwrap();
        let (a, b) = (Uuid::now_v7(), Uuid::now_v7());
        assert_eq!(key.hash_in(a), key.hash_in(a));
        assert_ne!(key.hash_in(a), key.hash_in(b));
        let printed = format!("{key:?}");
        assert!(!printed.contains('9'), "{printed}");
        assert!(printed.contains("redacted"));
    }

    #[test]
    fn codes_match_their_database_text() {
        for status in DeviceStatus::ALL {
            assert_eq!(DeviceStatus::from_db(status.db_value()), Some(status));
        }
        for platform in [DevicePlatform::Ios, DevicePlatform::Android] {
            assert_eq!(DevicePlatform::from_db(platform.db_value()), Some(platform));
        }
        for origin in [DeviceOrigin::FirstBind, DeviceOrigin::Request] {
            assert_eq!(DeviceOrigin::from_db(origin.db_value()), Some(origin));
        }
    }
}
