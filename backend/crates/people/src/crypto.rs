//! Field encryption of identity numbers and IBAN through the tenant keyring (ADR-0013).
//! The ciphertext is bound to tenant + table + column + row id; the blind index is HMAC-SHA256 of
//! the NORMALIZED value under the tenant's blind-index key. Nothing here logs a value.

use db::TenantTx;
use kernel::AppError;
use secrets::{ColumnRef, FieldRef, Keyring, SecretsError};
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

/// Why a stored ciphertext gave no value.
#[derive(Debug)]
pub(crate) enum Unopened {
    /// This one is damaged, or its key was destroyed: the others may still open.
    Unreadable,
    /// The database or the keys cannot be reached: nothing opens.
    Failed(AppError),
}

impl From<AppError> for Unopened {
    fn from(error: AppError) -> Self {
        Unopened::Failed(error)
    }
}

impl From<Unopened> for AppError {
    fn from(error: Unopened) -> Self {
        match error {
            Unopened::Unreadable => AppError::internal(),
            Unopened::Failed(error) => error,
        }
    }
}

/// Opens an optional stored ciphertext; the log names the column, never a value.
async fn open_one(
    keyring_option: Option<&Keyring>,
    tx: &mut TenantTx,
    field: FieldRef<'_>,
    ciphertext: Option<&[u8]>,
) -> Result<Option<String>, Unopened> {
    let Some(ciphertext) = ciphertext else {
        return Ok(None);
    };
    let column = field.column;
    let plaintext = match keyring(keyring_option)?
        .open_field(tx, field, ciphertext)
        .await
    {
        Ok(plaintext) => plaintext,
        Err(error @ (SecretsError::Rejected | SecretsError::Shredded)) => {
            tracing::error!(column, %error, "a stored value cannot be opened");
            return Err(Unopened::Unreadable);
        }
        Err(error) => return Err(AppError::from(error).into()),
    };
    String::from_utf8(plaintext.to_vec())
        .map(Some)
        .map_err(|_| {
            tracing::error!(column, "decrypted value is not UTF-8");
            Unopened::Unreadable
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
        Ok(self.try_open(keyring, tx, row, ciphertext).await?)
    }

    /// [`Sealed::open_opt`] that tells a damaged value from a failure.
    pub(crate) async fn try_open(
        self,
        keyring: Option<&Keyring>,
        tx: &mut TenantTx,
        row: Uuid,
        ciphertext: Option<&[u8]>,
    ) -> Result<Option<String>, Unopened> {
        let field = FieldRef {
            table: self.table,
            column: self.enc,
            row: row.as_bytes(),
        };
        open_one(keyring, tx, field, ciphertext).await
    }
}

/// One encrypted column WITHOUT a blind index: nobody searches by it (T-0200).
#[derive(Debug, Clone, Copy)]
pub(crate) struct SealedText {
    pub table: &'static str,
    pub column: &'static str,
}

impl SealedText {
    fn field(self, row: &Uuid) -> FieldRef<'_> {
        FieldRef {
            table: self.table,
            column: self.column,
            row: row.as_bytes(),
        }
    }

    /// Ciphertext of an optional value for row `row` (no value → no ciphertext).
    pub(crate) async fn seal_opt(
        self,
        keyring_option: Option<&Keyring>,
        tx: &mut TenantTx,
        row: Uuid,
        value: Option<&str>,
    ) -> Result<Option<Vec<u8>>, AppError> {
        match value {
            None => Ok(None),
            Some(value) => Ok(Some(
                keyring(keyring_option)?
                    .seal_field(tx, self.field(&row), value.as_bytes())
                    .await?,
            )),
        }
    }

    pub(crate) async fn open_opt(
        self,
        keyring: Option<&Keyring>,
        tx: &mut TenantTx,
        row: Uuid,
        ciphertext: Option<&[u8]>,
    ) -> Result<Option<String>, AppError> {
        Ok(self.try_open(keyring, tx, row, ciphertext).await?)
    }

    /// [`SealedText::open_opt`] that tells a damaged value from a failure.
    pub(crate) async fn try_open(
        self,
        keyring: Option<&Keyring>,
        tx: &mut TenantTx,
        row: Uuid,
        ciphertext: Option<&[u8]>,
    ) -> Result<Option<String>, Unopened> {
        open_one(keyring, tx, self.field(&row), ciphertext).await
    }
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
