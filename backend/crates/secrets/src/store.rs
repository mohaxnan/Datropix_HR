//! The tenant secrets store (module-boundaries `secrets`: "secrets storage (connector sessions,
//! keys)"; card T-0109 AC "put/get/revoke(tenant, name)").
//!
//! A secret is a named value of one tenant (a connector session, an API credential), stored in
//! `tenant_secrets` (migration 0014) sealed with the tenant's `field_enc` data key, AAD = tenant +
//! table + column + name + version. Every operation runs in the caller's tenant transaction and is
//! audited (spec platform-core §10 "secret create/read/revoke"); the audit row names the secret,
//! never its value. A crypto-shred makes every stored secret unreadable with the rest of the data.

use std::fmt;

use audit::{Action, Actor, AuditEvent, RequestMeta};
use db::TenantTx;
use serde_json::json;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::SecretsError;
use crate::cipher::{FieldRef, MIN_CIPHERTEXT_LEN};
use crate::keyring::{Keyring, db_error, version_to_db};

pub const SECRET_PUT: Action = Action::new("secrets.secret.create");
pub const SECRET_READ: Action = Action::new("secrets.secret.read");
pub const SECRET_REVOKE: Action = Action::new("secrets.secret.revoke");
const ENTITY: &str = "tenant_secret";
const TABLE: &str = "tenant_secrets";
const COLUMN: &str = "ciphertext";
/// `tenant_secrets.ciphertext` holds at most 64 KiB.
pub const MAX_SECRET_LEN: usize = 65_536 - MIN_CIPHERTEXT_LEN;

/// A secret's name: `^[a-z][a-z0-9_.-]{0,127}$`, e.g. `jisr.session` (the table CHECK repeats it).
/// Names are not secret and appear in audit rows: never put personal data in a name.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct SecretName(String);

impl SecretName {
    pub fn new(name: &str) -> Result<Self, SecretsError> {
        let mut chars = name.chars();
        let valid = name.len() <= 128
            && chars.next().is_some_and(|first| first.is_ascii_lowercase())
            && chars.all(|c| {
                c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '.' | '-')
            });
        if valid {
            Ok(SecretName(name.to_owned()))
        } else {
            Err(SecretsError::Invalid)
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for SecretName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("SecretName").field(&self.0).finish()
    }
}

/// Row binding of one version: `name#version` (`#` cannot occur in a name).
fn binding(name: &SecretName, version: u32) -> Vec<u8> {
    format!("{}#{version}", name.as_str()).into_bytes()
}

fn field<'a>(row: &'a [u8]) -> FieldRef<'a> {
    FieldRef {
        table: TABLE,
        column: COLUMN,
        row,
    }
}

impl Keyring {
    /// Stores a new version of secret `name` (the previous version is revoked and erased). Returns
    /// the new version. Audited as [`SECRET_PUT`].
    pub async fn put_secret(
        &self,
        tx: &mut TenantTx,
        name: &SecretName,
        value: &[u8],
        actor: &Actor,
        meta: &RequestMeta,
    ) -> Result<u32, SecretsError> {
        if value.len() > MAX_SECRET_LEN {
            return Err(SecretsError::Invalid);
        }
        let tenant_id = crate::keyring::tenant_of(tx);
        // Revoking the active version first locks it: concurrent puts of one name queue here.
        revoke_active(tx, tenant_id, name).await?;
        let last: Option<i32> = sqlx::query_scalar(
            "SELECT max(version) FROM tenant_secrets WHERE tenant_id = $1 AND name = $2",
        )
        .bind(tenant_id)
        .bind(name.as_str())
        .fetch_one(&mut **tx)
        .await
        .map_err(db_error)?;
        let version = u32::try_from(last.unwrap_or(0))
            .ok()
            .and_then(|last| last.checked_add(1))
            .ok_or(SecretsError::Busy)?;
        let row = binding(name, version);
        let ciphertext = self.seal_field(tx, field(&row), value).await?;
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO tenant_secrets (tenant_id, name, version, status, ciphertext) \
             VALUES ($1, $2, $3, 'active', $4) RETURNING id",
        )
        .bind(tenant_id)
        .bind(name.as_str())
        .bind(version_to_db(version)?)
        .bind(&ciphertext)
        .fetch_one(&mut **tx)
        .await
        .map_err(|error| match unique_violation(&error) {
            true => SecretsError::Busy,
            false => db_error(error),
        })?;
        audit_secret(tx, actor, meta, SECRET_PUT, id, name, version).await?;
        Ok(version)
    }

    /// The value of the active version of `name`, or `None` if there is none (never stored or
    /// revoked). Every successful read is audited as [`SECRET_READ`].
    pub async fn get_secret(
        &self,
        tx: &mut TenantTx,
        name: &SecretName,
        actor: &Actor,
        meta: &RequestMeta,
    ) -> Result<Option<Zeroizing<Vec<u8>>>, SecretsError> {
        let row: Option<(Uuid, i32, Option<Vec<u8>>)> = sqlx::query_as(
            "SELECT id, version, ciphertext FROM tenant_secrets \
             WHERE tenant_id = $1 AND name = $2 AND status = 'active'",
        )
        .bind(crate::keyring::tenant_of(tx))
        .bind(name.as_str())
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_error)?;
        let Some((id, version, Some(ciphertext))) = row else {
            return Ok(None);
        };
        let version = u32::try_from(version).map_err(|_| SecretsError::Rejected)?;
        let row = binding(name, version);
        let value = self.open_field(tx, field(&row), &ciphertext).await?;
        audit_secret(tx, actor, meta, SECRET_READ, id, name, version).await?;
        Ok(Some(value))
    }

    /// Revokes (erases) the active version of `name`. `false` if there was none. Audited as
    /// [`SECRET_REVOKE`].
    pub async fn revoke_secret(
        &self,
        tx: &mut TenantTx,
        name: &SecretName,
        actor: &Actor,
        meta: &RequestMeta,
    ) -> Result<bool, SecretsError> {
        let tenant_id = crate::keyring::tenant_of(tx);
        let Some((id, version)) = revoke_active(tx, tenant_id, name).await? else {
            return Ok(false);
        };
        audit_secret(tx, actor, meta, SECRET_REVOKE, id, name, version).await?;
        Ok(true)
    }
}

async fn revoke_active(
    tx: &mut TenantTx,
    tenant_id: Uuid,
    name: &SecretName,
) -> Result<Option<(Uuid, u32)>, SecretsError> {
    let row: Option<(Uuid, i32)> = sqlx::query_as(
        "UPDATE tenant_secrets SET status = 'revoked', ciphertext = NULL, revoked_at = clock_timestamp() \
         WHERE tenant_id = $1 AND name = $2 AND status = 'active' RETURNING id, version",
    )
    .bind(tenant_id)
    .bind(name.as_str())
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_error)?;
    row.map(|(id, version)| {
        u32::try_from(version)
            .map(|version| (id, version))
            .map_err(|_| SecretsError::Rejected)
    })
    .transpose()
}

fn unique_violation(error: &sqlx::Error) -> bool {
    error
        .as_database_error()
        .and_then(|error| error.code())
        .is_some_and(|code| code == "23505")
}

async fn audit_secret(
    tx: &mut TenantTx,
    actor: &Actor,
    meta: &RequestMeta,
    action: Action,
    id: Uuid,
    name: &SecretName,
    version: u32,
) -> Result<(), SecretsError> {
    audit::record(
        tx,
        actor,
        meta,
        AuditEvent {
            action,
            entity_type: ENTITY,
            entity_id: Some(id),
            before: None,
            after: Some(json!({ "name": name.as_str(), "version": version })),
        },
    )
    .await
    .map(|_| ())
    .map_err(|_| SecretsError::Audit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_follow_the_table_rule() {
        for good in ["jisr.session", "a", "clickup-token_2", &"a".repeat(128)] {
            assert!(SecretName::new(good).is_ok(), "{good}");
        }
        for bad in [
            "",
            "Jisr",
            "1abc",
            "a b",
            "a#1",
            "ج",
            ".a",
            &"a".repeat(129),
        ] {
            assert!(SecretName::new(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_binding_names_name_and_version() {
        let name = SecretName::new("jisr.session").unwrap();
        assert_eq!(binding(&name, 3), b"jisr.session#3");
        assert_ne!(binding(&name, 1), binding(&name, 11));
    }
}
