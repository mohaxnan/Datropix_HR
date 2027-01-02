//! Layer 2 `alerts` (architecture/module-boundaries.md: "alert instances, notification delivery
//! (in-app)"), card T-0130:
//! - [`notify`] — the producer side: a module writes a [`Notice`] for its recipients INSIDE its own
//!   tenant transaction, so the notification commits or rolls back with the change that caused it.
//!   One row per (recipient, dedupe key): re-running a job or re-delivering an event adds nothing;
//! - [`recipients`] — who gets an alert: the holders of a permission whose scope covers an employee
//!   ([`HR_ALERT_RECEIVE`] = "the HR permission"), read from the access tables;
//! - [`inbox`] — the reader side: your own notifications only (list unread first, count, mark read);
//! - [`settings`] — the company's alert settings (`alerts.*` company settings, audited by tenancy).
//!
//! NO TEXT IS STORED. A notification is a [`NotificationKind`] + an entity reference + closed typed
//! [`NotificationParams`] (codes, dates, small integers, ids); the UI writes the Arabic / English
//! sentence and names are read live through the [`EmployeeNames`] port (implemented by `people`).
//! Delivery: in-app always; by e-mail too (card T-0173, module [`email`]): the company sends through its
//! own SMTP server, the person chooses language, frequency and optional kinds; the mail holds no
//! personal data. No SMS, no other external service.

pub mod email;
pub mod inbox;
pub mod kinds;
pub mod notify;
pub mod recipients;
pub mod settings;

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use access::{DefaultRole, Permission, PermissionDef};
use chrono::{DateTime, Utc};
use db::{Database, DbError, TenantTx};
use kernel::{AppError, Clock, FieldError};
use serde::Serialize;
use uuid::Uuid;

pub use kinds::{EntityType, NotificationKind, NotificationParams};
pub use notify::{Notice, notify};

/// Receive HR alerts for the people in scope ("the HR permission" of the proactive alerts).
pub const HR_ALERT_RECEIVE: Permission = Permission::new("alerts.hr_alert.receive");

/// Read and mark one's OWN notifications. Held by every default role: it exists so that a member
/// without a role, or a suspended one, is refused like on every other endpoint.
pub const NOTIFICATION_READ_OWN: Permission = Permission::new("alerts.notification.read_own");

/// Set the company's e-mail sending (server, kinds, test mail) and, from slice 2, read its log (T-0173).
pub const EMAIL_MANAGE: Permission = Permission::new("alerts.email.manage");

/// Every permission this crate checks, with its default roles (OWNER holds every permission). The
/// descriptions equal the catalog rows of migrations 0028 and 0092.
pub const PERMISSIONS: &[PermissionDef] = &[
    PermissionDef {
        permission: HR_ALERT_RECEIVE,
        description: "Receive HR alerts (expiring documents, contract / probation ends, custody, bank account changes) for the people in scope",
        roles: &[DefaultRole::HrAdmin, DefaultRole::HrOfficer],
    },
    PermissionDef {
        permission: NOTIFICATION_READ_OWN,
        description: "Read and mark your own in-app notifications",
        roles: &[
            DefaultRole::HrAdmin,
            DefaultRole::HrOfficer,
            DefaultRole::Manager,
            DefaultRole::Employee,
        ],
    },
    PermissionDef {
        permission: EMAIL_MANAGE,
        description: "Configure the company's email sending and read its log",
        roles: &[DefaultRole::HrAdmin],
    },
];

/// The employee a notification is about, as the list shows him (read live; no identity numbers).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct NotificationEmployee {
    pub id: Uuid,
    pub employee_code: String,
    pub full_name_ar: String,
    pub full_name_en: String,
}

/// The legal entity a notification is about, read live (T-0191).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct NotificationLegalEntity {
    pub id: Uuid,
    pub name_ar: String,
    pub name_en: String,
}

/// The future returned by [`EmployeeNames::names`].
pub type NamesFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Vec<NotificationEmployee>, AppError>> + Send + 'a>>;

/// Port to the people module (layer 3): the display names of employees, read in the caller's
/// transaction. Unknown ids are simply missing from the result.
pub trait EmployeeNames: Send + Sync {
    fn names<'a>(&'a self, tx: &'a mut TenantTx, ids: &'a [Uuid]) -> NamesFuture<'a>;
}

/// What the company wrote for a notification (T-0236), read live; at least one of the two.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct NotificationMessage {
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub text_ar: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub text_en: Option<String>,
}

/// The future returned by [`NoticeTexts::texts`].
pub type NoticeTextsFuture<'a> = Pin<
    Box<
        dyn Future<Output = Result<HashMap<(Uuid, i32), NotificationMessage>, AppError>>
            + Send
            + 'a,
    >,
>;

/// Port to the approvals module: the text of the company for each (request, `message_no`), read in the caller's
/// transaction. What has none is missing from the result.
pub trait NoticeTexts: Send + Sync {
    fn texts<'a>(&'a self, tx: &'a mut TenantTx, of: &'a [(Uuid, i32)]) -> NoticeTextsFuture<'a>;
}

/// Knows no employee (tests, or a deployment without the people module).
#[derive(Debug, Clone, Copy, Default)]
pub struct NoNames;

impl EmployeeNames for NoNames {
    fn names<'a>(&'a self, _tx: &'a mut TenantTx, _ids: &'a [Uuid]) -> NamesFuture<'a> {
        Box::pin(async { Ok(Vec::new()) })
    }
}

impl NoticeTexts for NoNames {
    fn texts<'a>(&'a self, _tx: &'a mut TenantTx, _of: &'a [(Uuid, i32)]) -> NoticeTextsFuture<'a> {
        Box::pin(async { Ok(HashMap::new()) })
    }
}

/// The module: database, clock and the ports. Cheap to clone.
#[derive(Clone)]
pub struct Alerts {
    pub database: Database,
    pub clock: Arc<dyn Clock>,
    pub names: Arc<dyn EmployeeNames>,
    pub texts: Arc<dyn NoticeTexts>,
}

impl Alerts {
    pub fn new(database: Database, clock: Arc<dyn Clock>, names: Arc<dyn EmployeeNames>) -> Self {
        Alerts {
            database,
            clock,
            names,
            texts: Arc::new(NoNames),
        }
    }

    /// Without it a notification shows its fixed words only.
    pub fn with_texts(mut self, texts: Arc<dyn NoticeTexts>) -> Self {
        self.texts = texts;
        self
    }

    pub fn now(&self) -> DateTime<Utc> {
        self.clock.now()
    }
}

/// Logs a failed statement by SQLSTATE only (never values) and maps it to the API error.
pub(crate) fn query_failed(what: &'static str) -> impl FnOnce(sqlx::Error) -> AppError {
    move |error| {
        let error = DbError::from(error);
        tracing::error!(
            sqlstate = error.sqlstate().as_deref().unwrap_or("none"),
            what,
            "alerts statement failed"
        );
        AppError::from(error)
    }
}

pub(crate) fn invalid(field: &str, code: &str) -> AppError {
    AppError::validation(vec![FieldError {
        field: field.to_owned(),
        code: code.to_owned(),
    }])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permissions_are_well_formed() {
        let registry = access::Registry::new(&[PERMISSIONS]);
        assert_eq!(registry.problems(), Vec::<String>::new());
        assert!(
            PERMISSIONS
                .iter()
                .all(|def| def.permission.module() == "alerts")
        );
    }
}
