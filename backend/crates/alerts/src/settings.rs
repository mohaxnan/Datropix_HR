//! The company's alert settings (card T-0130): four company settings of the tenancy module
//! (`alerts.lead_days`, `alerts.custody_ack_days`, `alerts.approval_pending_days`, `alerts.disabled_kinds`,
//! group ALERTS), shown
//! and changed here as one typed object. Reading needs `platform.settings.read`, changing needs
//! `platform.settings.update` (checked by tenancy, which also writes one audit event per changed key).

use access::Caller;
use audit::RequestMeta;
use db::{Database, TenantTx};
use kernel::{AppError, FieldError};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tenancy::settings::{
    ALERT_APPROVAL_PENDING_DAYS, ALERT_CUSTODY_ACK_DAYS, ALERT_DISABLED_KINDS, ALERT_LEAD_DAYS,
    SettingChange, SettingView,
};

use crate::kinds::NotificationKind;

/// Proactive alerts of the daily scan. In-app only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct AlertSettings {
    /// Days before an expiry / contract end / probation end at which HR and the direct manager are
    /// alerted (1–5 distinct values, each 1–365; default 60, 30, 7). An alert also comes on the date itself.
    pub lead_days: Vec<i32>,
    /// Alert when a custody handover is still not acknowledged this many days later (1–90; default 3).
    pub custody_ack_days: i32,
    /// Remind the approvers when a request still waits this many days after it was submitted (1–90; default 3).
    pub approval_pending_days: i32,
    /// Daily-scan alert kinds switched off (default none): DOCUMENT_EXPIRING, CONTRACT_ENDING,
    /// PROBATION_ENDING, CUSTODY_UNACKNOWLEDGED, APPROVAL_PENDING_LONG. BANK_ACCOUNT_CHANGED is never
    /// switchable (422 NOT_SWITCHABLE); personal event kinds neither (422 INVALID_VALUE). Omitted = none.
    #[serde(default)]
    pub disabled_kinds: Vec<NotificationKind>,
}

impl AlertSettings {
    /// Whether the daily scan writes alerts of `kind`.
    pub fn is_enabled(&self, kind: NotificationKind) -> bool {
        !self.disabled_kinds.contains(&kind)
    }
}

/// (field of [`AlertSettings`], company setting key).
const FIELDS: [(&str, &str); 4] = [
    ("lead_days", ALERT_LEAD_DAYS),
    ("custody_ack_days", ALERT_CUSTODY_ACK_DAYS),
    ("approval_pending_days", ALERT_APPROVAL_PENDING_DAYS),
    ("disabled_kinds", ALERT_DISABLED_KINDS),
];

/// The settings of the transaction's tenant, defaults filled in (lead days largest first). For jobs.
pub async fn current(tx: &mut TenantTx) -> Result<AlertSettings, AppError> {
    let settings = tenancy::settings::current_settings(tx).await?;
    Ok(AlertSettings {
        lead_days: settings
            .alert_lead_days
            .into_iter()
            .map(i32::from)
            .collect(),
        custody_ack_days: i32::from(settings.alert_custody_ack_days),
        approval_pending_days: i32::from(settings.alert_approval_pending_days),
        disabled_kinds: settings
            .alert_disabled_kinds
            .iter()
            .filter_map(|code| NotificationKind::from_db(code))
            .collect(),
    })
}

/// Needs `platform.settings.read`.
pub async fn get(database: &Database, caller: &Caller<'_>) -> Result<AlertSettings, AppError> {
    let views = tenancy::settings::list_settings(database, caller).await?;
    from_views(&views)
}

/// Needs `platform.settings.update`. All three values are replaced atomically (a value equal to
/// the default restores the default). 422 with the field of this object when a value is refused.
pub async fn update(
    database: &Database,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    input: &AlertSettings,
) -> Result<AlertSettings, AppError> {
    let values = [
        json!(input.lead_days),
        json!(input.custody_ack_days),
        json!(input.approval_pending_days),
        json!(input.disabled_kinds),
    ];
    let changes: Vec<SettingChange> = FIELDS
        .iter()
        .zip(values)
        .map(|((_, key), value)| SettingChange {
            key: (*key).to_owned(),
            value: Some(value),
        })
        .collect();
    // tenancy checks the permission first, then the values; its field paths (`changes[i].value`)
    // are renamed to the fields of this object.
    let views = tenancy::settings::update_settings(database, caller, meta, &changes)
        .await
        .map_err(rename_fields)?;
    from_views(&views)
}

/// `changes[i].value` → the i-th field of [`AlertSettings`].
fn rename_fields(mut error: AppError) -> AppError {
    for detail in &mut error.details {
        let renamed = FIELDS
            .iter()
            .enumerate()
            .find(|(index, _)| detail.field == format!("changes[{index}].value"))
            .map(|(_, (field, _))| (*field).to_owned());
        if let Some(field) = renamed {
            *detail = FieldError {
                field,
                code: detail.code.clone(),
            };
        }
    }
    error
}

fn from_views(views: &[SettingView]) -> Result<AlertSettings, AppError> {
    let value = |key: &str| -> Result<&Value, AppError> {
        views
            .iter()
            .find(|view| view.key == key)
            .map(|view| &view.value)
            .ok_or_else(|| {
                tracing::error!("alert setting missing from the settings list");
                AppError::internal()
            })
    };
    let int = |key: &str| -> Result<i32, AppError> {
        value(key)?
            .as_i64()
            .and_then(|n| i32::try_from(n).ok())
            .ok_or_else(AppError::internal)
    };
    let mut lead_days: Vec<i32> = value(ALERT_LEAD_DAYS)?
        .as_array()
        .ok_or_else(AppError::internal)?
        .iter()
        .filter_map(|d| d.as_i64().and_then(|d| i32::try_from(d).ok()))
        .collect();
    lead_days.sort_unstable_by(|a, b| b.cmp(a));
    Ok(AlertSettings {
        lead_days,
        custody_ack_days: int(ALERT_CUSTODY_ACK_DAYS)?,
        approval_pending_days: int(ALERT_APPROVAL_PENDING_DAYS)?,
        disabled_kinds: value(ALERT_DISABLED_KINDS)?
            .as_array()
            .ok_or_else(AppError::internal)?
            .iter()
            .filter_map(|code| code.as_str().and_then(NotificationKind::from_db))
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_field_is_a_known_setting() {
        for (_, key) in FIELDS {
            assert!(tenancy::settings::definition(key).is_some(), "{key}");
        }
    }

    #[test]
    fn tenancy_field_paths_are_renamed() {
        let error = AppError::validation(vec![
            FieldError {
                field: "changes[0].value".into(),
                code: "DUPLICATE".into(),
            },
            FieldError {
                field: "changes[2].value".into(),
                code: "OUT_OF_RANGE".into(),
            },
        ]);
        let renamed = rename_fields(error);
        let fields: Vec<(&str, &str)> = renamed
            .details
            .iter()
            .map(|d| (d.field.as_str(), d.code.as_str()))
            .collect();
        assert_eq!(
            fields,
            vec![
                ("lead_days", "DUPLICATE"),
                ("approval_pending_days", "OUT_OF_RANGE")
            ]
        );
    }
}
