//! The audit crate's encryption hook (ADR-0013 §2: audit before/after values of PII-class fields).
//! Both values of one event are sealed under the same `field_enc` version (one `pii_key_version`
//! column); the AAD names table `audit_events`, the column, and the event binding of `audit::pii`.

use audit::pii::{AFTER_COLUMN, BEFORE_COLUMN, OpenedPii, PiiCipher, PiiFuture, SealedPii, TABLE};
use db::TenantTx;
use kernel::AppError;

use crate::SecretsError;
use crate::cipher::{self, FieldRef};
use crate::key::KeyPurpose;
use crate::keyring::{Keyring, tenant_of, version_to_db};

fn field<'a>(column: &'a str, binding: &'a [u8]) -> FieldRef<'a> {
    FieldRef {
        table: TABLE,
        column,
        row: binding,
    }
}

impl PiiCipher for Keyring {
    fn seal<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        binding: &'a [u8],
        before: Option<&'a [u8]>,
        after: Option<&'a [u8]>,
    ) -> PiiFuture<'a, SealedPii> {
        Box::pin(async move {
            let count = i64::from(before.is_some()) + i64::from(after.is_some());
            let (version, key) = self
                .active_key(tx, KeyPurpose::FieldEncryption, count)
                .await?;
            let tenant_id = tenant_of(tx);
            let seal = |column: &str, plaintext: Option<&[u8]>| {
                plaintext
                    .map(|plaintext| {
                        let aad = cipher::field_aad(&tenant_id, &field(column, binding), version);
                        cipher::seal(&key, version, &aad, plaintext)
                    })
                    .transpose()
            };
            Ok(SealedPii {
                before: seal(BEFORE_COLUMN, before)?,
                after: seal(AFTER_COLUMN, after)?,
                key_version: version_to_db(version)?,
            })
        })
    }

    fn open<'a>(
        &'a self,
        tx: &'a mut TenantTx,
        binding: &'a [u8],
        sealed: &'a SealedPii,
    ) -> PiiFuture<'a, OpenedPii> {
        Box::pin(async move {
            let version = u32::try_from(sealed.key_version).map_err(|_| SecretsError::Rejected)?;
            // The header version must match the row's pii_key_version column.
            for ciphertext in [&sealed.before, &sealed.after].into_iter().flatten() {
                if cipher::key_version(ciphertext)? != version {
                    return Err(AppError::from(SecretsError::Rejected));
                }
            }
            let mut opened = Vec::with_capacity(2);
            for (column, ciphertext) in [
                (BEFORE_COLUMN, &sealed.before),
                (AFTER_COLUMN, &sealed.after),
            ] {
                let Some(ciphertext) = ciphertext else {
                    opened.push(None);
                    continue;
                };
                match self
                    .open_field(tx, field(column, binding), ciphertext)
                    .await
                {
                    Ok(mut plaintext) => opened.push(Some(std::mem::take(&mut *plaintext))),
                    Err(SecretsError::Shredded) => return Ok(OpenedPii::Shredded),
                    Err(error) => return Err(AppError::from(error)),
                }
            }
            let after = opened.pop().flatten();
            let before = opened.pop().flatten();
            Ok(OpenedPii::Open { before, after })
        })
    }
}
