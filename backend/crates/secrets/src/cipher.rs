//! The field ciphertext format and the AES-256-GCM / HMAC primitives (pure: no I/O but the OS CSPRNG).
//!
//! Ciphertext v1 (T-0040 AC-K2, ADR-0013 A1.2 layout):
//! `format (1 byte = 0x01) ‖ key version (u32 BE) ‖ nonce (12 random bytes) ‖ ciphertext ‖ tag (16)`.
//!
//! AAD (AC-K1): `"datropix.field.v1" ‖ tenant id (16) ‖ lp(table) ‖ lp(column) ‖ lp(row) ‖ key version`
//! where `lp(x)` = u32 BE length ‖ bytes; GCM authenticates AAD ‖ header (format + version). Any change of tenant, table, column, row binding or key
//! version makes the tag check fail, so a ciphertext cannot be moved to another tenant, column or row.

use ring::aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use ring::hmac;
use ring::rand::{SecureRandom, SystemRandom};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::SecretsError;
use crate::key::DataKey;

pub const FORMAT_V1: u8 = 0x01;
const TAG_LEN: usize = 16;
const HEADER_LEN: usize = 1 + 4 + NONCE_LEN;
/// Shortest valid ciphertext (empty plaintext).
pub const MIN_CIPHERTEXT_LEN: usize = HEADER_LEN + TAG_LEN;

const FIELD_DOMAIN: &[u8] = b"datropix.field.v1";
const BLIND_INDEX_DOMAIN: &[u8] = b"datropix.bidx.v1";

/// Where an encrypted value lives. `row` binds the value to its row: normally the row id
/// (`id.as_bytes()`); a table whose ids the database generates after the insert uses another stable
/// binding (the audit crate binds to the event skeleton, see `audit::pii`).
#[derive(Debug, Clone, Copy)]
pub struct FieldRef<'a> {
    pub table: &'a str,
    pub column: &'a str,
    pub row: &'a [u8],
}

/// A searchable column (blind index): no row binding, the same value must give the same index.
#[derive(Debug, Clone, Copy)]
pub struct ColumnRef<'a> {
    pub table: &'a str,
    pub column: &'a str,
}

/// The key version a ciphertext was sealed with (from its header).
pub fn key_version(ciphertext: &[u8]) -> Result<u32, SecretsError> {
    if ciphertext.len() < MIN_CIPHERTEXT_LEN || ciphertext[0] != FORMAT_V1 {
        return Err(SecretsError::Rejected);
    }
    let mut version = [0u8; 4];
    version.copy_from_slice(&ciphertext[1..5]);
    Ok(u32::from_be_bytes(version))
}

pub(crate) fn field_aad(tenant_id: &Uuid, field: &FieldRef<'_>, version: u32) -> Vec<u8> {
    let mut aad = Vec::with_capacity(64 + field.row.len());
    aad.extend_from_slice(FIELD_DOMAIN);
    aad.extend_from_slice(tenant_id.as_bytes());
    for part in [field.table.as_bytes(), field.column.as_bytes(), field.row] {
        push_length_prefixed(&mut aad, part);
    }
    aad.extend_from_slice(&version.to_be_bytes());
    aad
}

/// The GCM AAD = caller AAD ‖ header (format byte + key version): the header is authenticated too,
/// so editing it fails even when the caller's AAD does not repeat the version.
fn with_header(aad: &[u8], header: &[u8]) -> Vec<u8> {
    [aad, header].concat()
}

pub(crate) fn seal(
    key: &DataKey,
    version: u32,
    aad: &[u8],
    plaintext: &[u8],
) -> Result<Vec<u8>, SecretsError> {
    let mut nonce = [0u8; NONCE_LEN];
    SystemRandom::new()
        .fill(&mut nonce)
        .map_err(|_| SecretsError::Random)?;
    let mut out = Vec::with_capacity(MIN_CIPHERTEXT_LEN + plaintext.len());
    out.push(FORMAT_V1);
    out.extend_from_slice(&version.to_be_bytes());
    out.extend_from_slice(&nonce);
    let mut body = plaintext.to_vec();
    aead_key(key)?
        .seal_in_place_append_tag(
            Nonce::assume_unique_for_key(nonce),
            Aad::from(with_header(aad, &out[..5])),
            &mut body,
        )
        .map_err(|_| SecretsError::Rejected)?;
    out.extend_from_slice(&body);
    Ok(out)
}

pub(crate) fn open(
    key: &DataKey,
    aad: &[u8],
    ciphertext: &[u8],
) -> Result<Zeroizing<Vec<u8>>, SecretsError> {
    key_version(ciphertext)?;
    let mut nonce = [0u8; NONCE_LEN];
    nonce.copy_from_slice(&ciphertext[5..HEADER_LEN]);
    let mut body = Zeroizing::new(ciphertext[HEADER_LEN..].to_vec());
    let plaintext_len = aead_key(key)?
        .open_in_place(
            Nonce::assume_unique_for_key(nonce),
            Aad::from(with_header(aad, &ciphertext[..5])),
            &mut body,
        )
        .map_err(|_| SecretsError::Rejected)?
        .len();
    body.truncate(plaintext_len);
    Ok(body)
}

/// HMAC-SHA256(key, domain ‖ tenant ‖ lp(table) ‖ lp(column) ‖ value).
pub(crate) fn blind_index(
    key: &DataKey,
    tenant_id: &Uuid,
    column: &ColumnRef<'_>,
    normalized_value: &[u8],
) -> [u8; 32] {
    let key = hmac::Key::new(hmac::HMAC_SHA256, key.expose_secret());
    let mut context = hmac::Context::with_key(&key);
    context.update(BLIND_INDEX_DOMAIN);
    context.update(tenant_id.as_bytes());
    let mut framed = Vec::with_capacity(16 + column.table.len() + column.column.len());
    push_length_prefixed(&mut framed, column.table.as_bytes());
    push_length_prefixed(&mut framed, column.column.as_bytes());
    context.update(&framed);
    context.update(normalized_value);
    let mut out = [0u8; 32];
    out.copy_from_slice(context.sign().as_ref());
    out
}

fn aead_key(key: &DataKey) -> Result<LessSafeKey, SecretsError> {
    UnboundKey::new(&AES_256_GCM, key.expose_secret())
        .map(LessSafeKey::new)
        .map_err(|_| SecretsError::Rejected)
}

pub(crate) fn push_length_prefixed(out: &mut Vec<u8>, part: &[u8]) {
    out.extend_from_slice(&(part.len() as u32).to_be_bytes());
    out.extend_from_slice(part);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field<'a>(column: &'a str, row: &'a [u8]) -> FieldRef<'a> {
        FieldRef {
            table: "synthetic_people",
            column,
            row,
        }
    }

    #[test]
    fn round_trip_with_header_and_random_nonce() {
        let key = DataKey::generate().unwrap();
        let tenant = Uuid::now_v7();
        let aad = field_aad(&tenant, &field("national_id_enc", b"row-1"), 7);
        let first = seal(&key, 7, &aad, b"SYNTHETIC-1000000001").unwrap();
        let second = seal(&key, 7, &aad, b"SYNTHETIC-1000000001").unwrap();
        assert_ne!(first, second, "a fresh nonce per encryption");
        assert_eq!(first[0], FORMAT_V1);
        assert_eq!(key_version(&first).unwrap(), 7);
        assert_eq!(first.len(), MIN_CIPHERTEXT_LEN + 20);
        assert_eq!(
            open(&key, &aad, &first).unwrap().as_slice(),
            b"SYNTHETIC-1000000001"
        );
    }

    #[test]
    fn any_change_of_context_or_bytes_is_rejected() {
        let key = DataKey::generate().unwrap();
        let tenant = Uuid::now_v7();
        let aad = field_aad(&tenant, &field("iban_enc", b"row-1"), 1);
        let sealed = seal(&key, 1, &aad, b"SYNTHETIC").unwrap();
        let other_aads = [
            field_aad(&Uuid::now_v7(), &field("iban_enc", b"row-1"), 1),
            field_aad(&tenant, &field("national_id_enc", b"row-1"), 1),
            field_aad(&tenant, &field("iban_enc", b"row-2"), 1),
            field_aad(&tenant, &field("iban_enc", b"row-1"), 2),
        ];
        for other in &other_aads {
            assert!(matches!(
                open(&key, other, &sealed),
                Err(SecretsError::Rejected)
            ));
        }
        for index in 0..sealed.len() {
            let mut tampered = sealed.clone();
            tampered[index] ^= 0x01;
            assert!(open(&key, &aad, &tampered).is_err(), "byte {index}");
        }
        assert!(open(&key, &aad, &sealed[..MIN_CIPHERTEXT_LEN - 1]).is_err());
        assert!(open(&DataKey::generate().unwrap(), &aad, &sealed).is_err());
    }

    #[test]
    fn length_prefixes_keep_table_and_column_apart() {
        let tenant = Uuid::now_v7();
        let a = field_aad(
            &tenant,
            &FieldRef {
                table: "ab",
                column: "c",
                row: b"",
            },
            1,
        );
        let b = field_aad(
            &tenant,
            &FieldRef {
                table: "a",
                column: "bc",
                row: b"",
            },
            1,
        );
        assert_ne!(a, b);
    }

    #[test]
    fn blind_index_is_deterministic_and_scoped() {
        let key = DataKey::generate().unwrap();
        let tenant = Uuid::now_v7();
        let column = ColumnRef {
            table: "synthetic_people",
            column: "national_id_bidx",
        };
        let first = blind_index(&key, &tenant, &column, b"1000000001");
        assert_eq!(first, blind_index(&key, &tenant, &column, b"1000000001"));
        assert_ne!(first, blind_index(&key, &tenant, &column, b"1000000002"));
        assert_ne!(
            first,
            blind_index(&key, &Uuid::now_v7(), &column, b"1000000001")
        );
        let other_column = ColumnRef {
            table: "synthetic_people",
            column: "iqama_bidx",
        };
        assert_ne!(
            first,
            blind_index(&key, &tenant, &other_column, b"1000000001")
        );
    }
}
