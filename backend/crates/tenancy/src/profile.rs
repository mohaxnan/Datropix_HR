//! Company profile (UX 02 §1 tab «بيانات الشركة»). Per T-0090 D9 the display names are tenant
//! settings keys (`company.display_name_ar/en`); `tenants.name_*` stay platform-admin only.
//! Legal identity (CR, UNN, …) is in [`crate::legal_entities`]. The logo comes with the files
//! module (later card).

use access::Caller;
use audit::{Action, Actor, AuditEvent, RequestMeta};
use db::Database;
use kernel::AppError;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::settings::{
    COMPANY_DISPLAY_NAME_AR, COMPANY_DISPLAY_NAME_EN, check_display_name, effective, load_stored,
    load_stored_for_update, write_value,
};
use crate::{COMPANY_READ, COMPANY_UPDATE, field_error};

/// Audit action of a company-profile change.
pub const PROFILE_UPDATE: Action = Action::new("tenancy.company_profile.update");

/// The company profile. A name is null until it is first set.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct CompanyProfile {
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub display_name_ar: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub display_name_en: Option<String>,
}

/// New company profile values (both names, 1–200 characters).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct CompanyProfileUpdate {
    pub display_name_ar: String,
    pub display_name_en: String,
}

/// Needs `platform.company.read`.
pub async fn get_profile(
    database: &Database,
    caller: &Caller<'_>,
) -> Result<CompanyProfile, AppError> {
    let mut tx = database.begin_tenant(&caller.principal.tenant).await?;
    caller.require(&mut tx, COMPANY_READ).await?;
    let stored = load_stored(&mut tx).await?;
    tx.commit().await?;
    Ok(profile_of(&stored))
}

/// Needs `platform.company.update`. One audit event (before/after of the changed names).
pub async fn update_profile(
    database: &Database,
    caller: &Caller<'_>,
    meta: &RequestMeta,
    update: &CompanyProfileUpdate,
) -> Result<CompanyProfile, AppError> {
    let mut tx = database.begin_tenant(&caller.principal.tenant).await?;
    caller.require(&mut tx, COMPANY_UPDATE).await?;
    let names = [
        (
            "display_name_ar",
            COMPANY_DISPLAY_NAME_AR,
            update.display_name_ar.trim(),
        ),
        (
            "display_name_en",
            COMPANY_DISPLAY_NAME_EN,
            update.display_name_en.trim(),
        ),
    ];
    let problems: Vec<_> = names
        .iter()
        .filter_map(|(field, _, value)| {
            check_display_name(&json!(value))
                .err()
                .map(|code| field_error(*field, code))
        })
        .collect();
    if !problems.is_empty() {
        return Err(AppError::validation(problems));
    }

    let stored = load_stored_for_update(&mut tx).await?;
    let before = profile_of(&stored);
    let mut changed = false;
    for (_, key, value) in names {
        let value = Value::String(value.to_owned());
        if effective(&stored, key) != value {
            write_value(&mut tx, key, Some(&value)).await?;
            changed = true;
        }
    }
    let after = CompanyProfile {
        display_name_ar: Some(names[0].2.to_owned()),
        display_name_en: Some(names[1].2.to_owned()),
    };
    if changed {
        audit::record(
            &mut tx,
            &Actor::from_principal(&caller.principal),
            meta,
            AuditEvent {
                action: PROFILE_UPDATE,
                entity_type: "company_profile",
                entity_id: None,
                before: Some(json!(before)),
                after: Some(json!(after)),
            },
        )
        .await?;
    }
    tx.commit().await?;
    Ok(after)
}

fn profile_of(stored: &crate::settings::Stored) -> CompanyProfile {
    let name = |key| effective(stored, key).as_str().map(str::to_owned);
    CompanyProfile {
        display_name_ar: name(COMPANY_DISPLAY_NAME_AR),
        display_name_en: name(COMPANY_DISPLAY_NAME_EN),
    }
}
