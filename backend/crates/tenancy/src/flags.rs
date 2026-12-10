//! Feature flags (table `feature_flags`). A flag's effective value: the tenant's row if there is
//! one (`PLAN` = set from the subscription plan, `TENANT` = tenant override), else the default in
//! [`FLAGS`], else off. This crate offers READ access only: no tenant API writes flags, so a
//! tenant can never set a `PLAN` row itself (security note N2, PR #173). Plan provisioning and
//! overrides come with platform-admin (T-0099 / Phase 7).

use std::collections::BTreeMap;

use access::Caller;
use db::{Database, TenantTx};
use kernel::AppError;
use serde::Serialize;
use sqlx::Row;

use crate::{SETTINGS_READ, query_failed};

/// One flag known to the code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FlagDef {
    pub key: &'static str,
    pub default_enabled: bool,
}

/// Flags known to the code with their defaults. Modules add theirs when they need one; none exists
/// yet (card T-0092: no flag invented ahead of a feature).
pub const FLAGS: [FlagDef; 0] = [];

/// Where a flag's effective value comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FlagSource {
    /// No row: the default in code.
    Default,
    /// Set from the subscription plan.
    Plan,
    /// Tenant override.
    Tenant,
}

/// A feature flag with its effective value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct FeatureFlagView {
    pub key: String,
    pub enabled: bool,
    pub source: FlagSource,
}

/// The effective value of `key` for the transaction's tenant. Unknown and unset flags are off.
pub async fn is_enabled(tx: &mut TenantTx, key: &str) -> Result<bool, AppError> {
    let stored: Option<bool> =
        sqlx::query_scalar("SELECT enabled FROM feature_flags WHERE tenant_id = $1 AND key = $2")
            .bind(tx.tenant().tenant_id.as_uuid())
            .bind(key)
            .fetch_optional(&mut **tx)
            .await
            .map_err(query_failed("read feature flag"))?;
    Ok(stored.unwrap_or_else(|| default_of(key)))
}

/// Every known flag plus every flag stored for the tenant, by key. Needs `platform.settings.read`.
pub async fn list_flags(
    database: &Database,
    caller: &Caller<'_>,
) -> Result<Vec<FeatureFlagView>, AppError> {
    let mut tx = database.begin_tenant(&caller.principal.tenant).await?;
    caller.require(&mut tx, SETTINGS_READ).await?;
    let rows = sqlx::query("SELECT key, enabled, source FROM feature_flags WHERE tenant_id = $1")
        .bind(tx.tenant().tenant_id.as_uuid())
        .fetch_all(&mut *tx)
        .await
        .map_err(query_failed("list feature flags"))?;
    tx.commit().await?;

    let mut flags: BTreeMap<String, FeatureFlagView> = FLAGS
        .iter()
        .map(|def| {
            let view = FeatureFlagView {
                key: def.key.to_owned(),
                enabled: def.default_enabled,
                source: FlagSource::Default,
            };
            (view.key.clone(), view)
        })
        .collect();
    for row in rows {
        let key: String = row.try_get("key").map_err(query_failed("read flag key"))?;
        let enabled: bool = row.try_get("enabled").map_err(query_failed("read flag"))?;
        let source = match row
            .try_get::<String, _>("source")
            .map_err(query_failed("read flag"))?
            .as_str()
        {
            "PLAN" => FlagSource::Plan,
            _ => FlagSource::Tenant,
        };
        flags.insert(
            key.clone(),
            FeatureFlagView {
                key,
                enabled,
                source,
            },
        );
    }
    Ok(flags.into_values().collect())
}

fn default_of(key: &str) -> bool {
    FLAGS
        .iter()
        .find(|def| def.key == key)
        .is_some_and(|def| def.default_enabled)
}
