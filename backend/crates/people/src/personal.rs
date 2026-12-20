//! Audit of the private parts of an employee file (T-0200): every opening and every change is
//! recorded on the employee with WHICH part and which fields, never with a value.

use audit::{Action, Actor, AuditEvent, RequestMeta};
use db::TenantTx;
use kernel::AppError;
use uuid::Uuid;

use crate::Ctx;

pub(crate) const VIEW: Action = Action::new("people.personal.view");
pub(crate) const CREATE: Action = Action::new("people.personal.create");
pub(crate) const UPDATE: Action = Action::new("people.personal.update");
pub(crate) const DELETE: Action = Action::new("people.personal.delete");

/// The part of the file that was opened or changed.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Section {
    Home,
    Emergency,
    Dependants,
    /// The company's own PERSONAL fields (T-0238); changed = field ids.
    CustomFields,
}

impl Section {
    fn name(self) -> &'static str {
        match self {
            Section::Home => "HOME",
            Section::Emergency => "EMERGENCY",
            Section::Dependants => "DEPENDANTS",
            Section::CustomFields => "CUSTOM_FIELDS",
        }
    }
}

/// What was done: the part, one row of it (if any) and the names of the changed fields.
pub(crate) struct Touch<'a> {
    pub action: Action,
    pub section: Section,
    pub row: Option<Uuid>,
    pub changed: &'a [&'a str],
}

impl Touch<'_> {
    pub(crate) fn view(section: Section) -> Self {
        Touch {
            action: VIEW,
            section,
            row: None,
            changed: &[],
        }
    }
}

pub(crate) async fn record(
    tx: &mut TenantTx,
    ctx: &Ctx<'_>,
    meta: &RequestMeta,
    employee_id: Uuid,
    touch: Touch<'_>,
) -> Result<(), AppError> {
    let Touch {
        action,
        section,
        row,
        changed,
    } = touch;
    let mut detail = serde_json::Map::new();
    detail.insert("section".to_owned(), section.name().into());
    if let Some(row) = row {
        detail.insert("record_id".to_owned(), row.to_string().into());
    }
    if !changed.is_empty() {
        detail.insert("changed_fields".to_owned(), changed.to_vec().into());
    }
    audit::record(
        tx,
        &Actor::from_principal(&ctx.caller.principal),
        meta,
        AuditEvent {
            action,
            entity_type: "employee",
            entity_id: Some(employee_id),
            before: None,
            after: Some(detail.into()),
        },
    )
    .await?;
    Ok(())
}

/// The names of the fields that differ.
pub(crate) fn changed<'a>(fields: &[(&'a str, bool)]) -> Vec<&'a str> {
    fields
        .iter()
        .filter(|(_, differs)| *differs)
        .map(|(name, _)| *name)
        .collect()
}
