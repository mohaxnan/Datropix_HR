//! Field encryption of identity numbers and IBAN through the tenant keyring (ADR-0013).
//! The ciphertext is bound to tenant + table + column + row id; the blind index is HMAC-SHA256 of
//! the NORMALIZED value under the tenant's blind-index key. Nothing here logs a value.

use db::TenantTx;
use kernel::AppError;
use secrets::{ColumnRef, FieldRef, Keyring};
use uuid::Uuid;

/// One encrypted column pair: `<name>_enc` + `<name>_bidx` of `table`.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Sealed {
    pub table: &'static str,
    pub enc: &'static str,
    pub bidx: &'static str,
}

pub(crate) fn keyring(keyring: Option<&Keyring>) -> Result<&Keyring, AppError> {
    keyring.ok_or_else(|| {
        tracing::error!("field encryption is not configured (SECRETS_KEK)");
        AppError::internal()
    })
}

impl Sealed {
    /// (ciphertext, blind index) of `value` for row `row`.
    pub(crate) async fn seal(
        self,
        keyring: &Keyring,
        tx: &mut TenantTx,
        row: Uuid,
        value: &str,
    ) -> Result<(Vec<u8>, Vec<u8>), AppError> {
        let ciphertext = keyring
            .seal_field(
                tx,
                FieldRef {
                    table: self.table,
                    column: self.enc,
                    row: row.as_bytes(),
                },
                value.as_bytes(),
            )
            .await?;
        let index = keyring
            .blind_index(
                tx,
                ColumnRef {
                    table: self.table,
                    column: self.bidx,
                },
                value.as_bytes(),
            )
            .await?;
        Ok((ciphertext, index.mac.to_vec()))
    }

    pub(crate) async fn open(
        self,
        keyring: &Keyring,
        tx: &mut TenantTx,
        row: Uuid,
        ciphertext: &[u8],
    ) -> Result<String, AppError> {
        let plaintext = keyring
            .open_field(
                tx,
                FieldRef {
                    table: self.table,
                    column: self.enc,
                    row: row.as_bytes(),
                },
                ciphertext,
            )
            .await?;
        String::from_utf8(plaintext.to_vec()).map_err(|_| {
            tracing::error!(column = self.enc, "decrypted value is not UTF-8");
            AppError::internal()
        })
    }

    /// Every blind index `value` may be stored under (all readable key versions).
    pub(crate) async fn candidates(
        self,
        keyring: &Keyring,
        tx: &mut TenantTx,
        value: &str,
    ) -> Result<Vec<Vec<u8>>, AppError> {
        let indexes = keyring
            .blind_index_candidates(
                tx,
                ColumnRef {
                    table: self.table,
                    column: self.bidx,
                },
                value.as_bytes(),
            )
            .await?;
        Ok(indexes
            .into_iter()
            .map(|index| index.mac.to_vec())
            .collect())
    }

    /// Opens an optional stored ciphertext.
    pub(crate) async fn open_opt(
        self,
        keyring: Option<&Keyring>,
        tx: &mut TenantTx,
        row: Uuid,
        ciphertext: Option<&[u8]>,
    ) -> Result<Option<String>, AppError> {
        match ciphertext {
            None => Ok(None),
            Some(ciphertext) => Ok(Some(
                self.open(keyring_or_fail(keyring)?, tx, row, ciphertext)
                    .await?,
            )),
        }
    }
}

fn keyring_or_fail(keyring_option: Option<&Keyring>) -> Result<&Keyring, AppError> {
    keyring(keyring_option)
}

pub(crate) const NATIONAL_ID: Sealed = Sealed {
    table: "employees",
    enc: "national_id_enc",
    bidx: "national_id_bidx",
};
pub(crate) const IQAMA: Sealed = Sealed {
    table: "employees",
    enc: "iqama_number_enc",
    bidx: "iqama_number_bidx",
};
pub(crate) const PASSPORT: Sealed = Sealed {
    table: "employees",
    enc: "passport_number_enc",
    bidx: "passport_number_bidx",
};
pub(crate) const IBAN: Sealed = Sealed {
    table: "employees",
    enc: "iban_enc",
    bidx: "iban_bidx",
};
pub(crate) const DOCUMENT_NUMBER: Sealed = Sealed {
    table: "identity_documents",
    enc: "number_enc",
    bidx: "number_bidx",
};
