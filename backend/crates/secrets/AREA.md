# AREA — backend/crates/secrets (ADR-0014 change map)

Owner: **claude-backend** · second reviewer: **claude-security** (+ claude-qa) · bible: ADR-0013 (points 1–6 and
the 2026-12-11 amendment "one KMS key per tenant"), T-0040 threat model (TM-41…TM-46, AC-K1…K5), migration 0014,
specs/platform-core.md §6 "Secrets".
Human intro: [README.md](README.md).

## 1. Purpose
Per-tenant KEKs and data keys (envelope encryption), and the encryption, blind index, rotation, crypto-shred and
named-secrets store built on them.

## 2. Entry points / public interface
| Item | Where | Notes |
|------|-------|-------|
| `Keyring` (`new`, `with_config`, `provision_tenant`, `seal_field`, `open_field`, `blind_index`, `blind_index_candidates`, `rotate`, `shred_tenant`, `schedule_kek_deletion`) | `src/keyring.rs` | always in the caller's `TenantTx`; key row read on every call, unwrapped key cached (TTL); shred + KMS deletion: worker only |
| `Keyring::{put_secret, get_secret, revoke_secret}`, `SecretName`, `SECRET_*` | `src/store.rs` | tenant secrets store, every call audited |
| `KeyringConfig`, `ShredOutcome` | `src/keyring.rs` | `cache_ttl` (300 s), `max_encryptions_per_key` (2^30) |
| `FieldRef`, `ColumnRef`, `cipher::key_version` | `src/cipher.rs` | ciphertext v1 format + AAD layout (pure) |
| `Kek` (per-tenant: `create_tenant_kek`, `schedule_tenant_kek_deletion`, `wrap`/`unwrap` by `kek_ref`), `WrapContext`, `KekError`, `KekKind`, `LocalKek`, `check_kek_allowed` | `src/kek.rs` | `LocalKek::for_tests` only with feature `test-util` |
| `aws::AwsKmsKek` | `src/aws.rs` | feature `aws-kms`; one KMS key per tenant; never called in tests |
| `DataKey`, `KeyPurpose` | `src/key.rs` | zeroize on drop, redacted `Debug` |
| `impl audit::pii::PiiCipher for Keyring` | `src/audit_pii.rs` | the audit crate's PII hook |
| `SecretsError` (+ `kind()`, `From<SecretsError> for AppError`) | `src/lib.rs` | API sees a 500 (403 for `Forbidden`); the log gets the kind only |
| DB doors `secrets_register_tenant_kek`, `secrets_shred_tenant`, `secrets_record_kek_deletion` | migration 0014, `crates/db/SYSTEM_FUNCTIONS.md` | the only writers of `tenant_keks` and of destroyed keys |

## 3. Invariants
| # | Invariant | Guarded by |
|---|-----------|------------|
| 1 | A ciphertext opens only for its tenant + table + column + row + key version (AC-K1); empty row binding refused | `src/cipher.rs::tests::any_change_of_context_or_bytes_is_rejected`, `tests/keyring_db.rs::tampered_or_moved_ciphertexts_are_rejected`, `…::first_use_creates_a_wrapped_key_and_the_round_trip_works` |
| 2 | Random 96-bit nonce per encryption, versioned format, rotation before the nonce budget is spent (AC-K2) | `src/cipher.rs::tests::round_trip_with_header_and_random_nonce`, `tests/keyring_db.rs::the_nonce_budget_forces_a_rotation` |
| 3 | Blind-index key separate from the field key, per tenant (AC-K3) | `tests/keyring_db.rs::blind_indexes_use_their_own_key_and_survive_a_rotation` |
| 4 | Keys never printed; zeroized on drop (AC-K5) | `src/key.rs::tests`, `src/kek.rs::tests::debug_shows_the_id_only` |
| 5 | Rotation keeps old data readable | `tests/keyring_db.rs::rotation_keeps_old_data_readable_and_new_data_uses_the_new_version` |
| 6 | Shred: live DB unreadable at once in every process, final; backups unreadable once the tenant KEK is deleted | `tests/keyring_db.rs::shredding_makes_every_value_unreadable_for_good`, `…::the_database_guards_the_key_lifecycle_for_every_role` |
| 7 | Only `secrets_shred_tenant` (app_worker, active owner requester, audited) can destroy keys; app_user / app_worker get 42501 on every direct path | `tests/keyring_db.rs::only_the_door_shreds_and_only_for_an_active_owner` |
| 8 | One KEK per tenant; a data key is wrapped by its own tenant's KEK; another provider's key is a configuration error | `src/kek.rs::tests::wrap_unwrap_and_bound_to_the_context_and_the_tenant_kek`, `tests/keyring_db.rs::another_kek_is_reported_as_a_configuration_error`, `…::the_database_guards_the_key_lifecycle_for_every_role` |
| 9 | `LocalKek` refused in staging/production by the binary | `src/kek.rs::tests::the_local_kek_is_refused_when_deployed`, `bins/api/tests/startup_config.rs::the_local_kek_stops_the_api_in_staging_and_production` |
| 10 | Secrets store: sealed, name/version bound, revoke final, audited, tenant-isolated | `tests/keyring_db.rs::the_secrets_store_puts_gets_and_revokes_with_audit` |
| 11 | Tenant isolation of `tenant_keks`, `tenant_data_keys`, `tenant_secrets` | `tests/keyring_db.rs::tenant_rls_hides_other_tenants_keys`, db `tests/isolation.rs`, `tests/isolation` suite (registered) |

## 4. How to change safely
- Never change the v1 ciphertext or AAD layout: add format `0x02` and keep v1 readable.
- A new key purpose: migration (CHECK list) + `KeyPurpose` + a test that it is not shared with another purpose.
- Lifecycle rules live twice on purpose: in `keyring.rs` (good errors) and in the 0014 triggers/doors (owner-proof).
- A new path that destroys keys or writes `tenant_keks` = a change of a door (new migration, SYSTEM_FUNCTIONS.md
  row, claude-security review). Never grant `wrapped_key`/`destroyed_at` UPDATE to a runtime role.

## 5. Guarding tests
`cargo test -p secrets` (unit + `tests/keyring_db.rs`, needs the local/CI Postgres of `db::testing`).
`cargo clippy -p secrets --all-features` compiles the AWS KMS code. `cargo test -p api --test startup_config`.
