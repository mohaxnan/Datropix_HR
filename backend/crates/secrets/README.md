# secrets — layer 1: per-tenant envelope encryption

Change map (entry points, invariants, how to change safely, guarding tests): [AREA.md](AREA.md).

Purpose: the tenant keys of ADR-0013 (with its 2026-12-11 amendment: **one KMS key per tenant**) and everything
built directly on them. Card T-0109; threat model T-0040 (TM-41…TM-45, AC-K1…K5); migration
`0014_secrets_tenant_data_keys.sql`.

How it works:
- Each tenant has its own **key-encryption key (KEK)**, registered in `tenant_keks` (reference only, never key
  material): in staging/production its own AWS KMS key (`AwsKmsKek`, feature `aws-kms`: alias
  `<prefix><tenant uuid>`, tag `tenant_id`, automatic rotation); in `local`/`test` a key derived from the
  `LocalKek` dev key (a random 32-byte key, base64, in a file outside the repo — `LocalKek::generate_base64()`).
  The KEK is created on the tenant's first key use, or at tenant creation through `Keyring::provision_tenant`.
- Each tenant has one **data key** per purpose — `field_enc` (AES-256-GCM) and `blind_index` (HMAC-SHA256) —
  stored in `tenant_data_keys` only **wrapped** by the tenant's KEK; the wrap is bound to tenant + purpose +
  version (KMS encryption context `{tenant_id, purpose, key_version}`).
- `Keyring::seal_field` / `open_field` — ciphertext `0x01 ‖ version ‖ nonce ‖ ct ‖ tag`, AAD = tenant + table +
  column + row binding + version (`FieldRef`, the row binding must not be empty). Moved, copied or edited values
  do not decrypt.
- `Keyring::blind_index` / `blind_index_candidates` — exact-match search values under the separate `blind_index` key.
- `Keyring::rotate` — the next version becomes active; older versions stay `decrypt_only` and still open old data.
  Past `max_encryptions_per_key` (default 2^30) a `field_enc` key rotates by itself.
- `Keyring::put_secret` / `get_secret` / `revoke_secret` — the tenant **secrets store** (`tenant_secrets`):
  named values (connector sessions, credentials) sealed with `field_enc`, AAD binds name + version; put = new
  version (the old one is erased), revoke = erase (final); create/read/revoke audited (`secrets.secret.*`, name
  and version only). `SecretName` = `^[a-z][a-z0-9_.-]{0,127}$`, never personal data in a name.
- **Crypto-shred** (tenant deletion) — two steps, both in the worker:
  1. `Keyring::shred_tenant(tx, requested_by, meta)` calls the ONLY door that can destroy keys,
     `secrets_shred_tenant` (EXECUTE for `app_worker` only; the runtime roles cannot write `wrapped_key` /
     `destroyed_at` or `tenant_keks`). The door checks that `requested_by` is an active company-wide `owner`
     (else `SecretsError::Forbidden`), destroys every data key version, marks the KEK `shredded` (no key can ever
     be created again) and writes `security_alert.data_key.destroy`. **The live database is unreadable at once.**
  2. After commit, `Keyring::schedule_kek_deletion(tx)` schedules the KMS deletion of the tenant's KEK and records
     it (`deletion_requested_at`, `deletion_due_at`). KMS refuses the key from then on; it is **gone after the
     KMS waiting period (7–30 days, configured on `AwsKmsKek`), and only then is every database backup of the
     tenant unreadable** (a backup holds the wrapped data keys; only that tenant key unwraps them). Retry until
     it returns `Some(days)` or `None` (idempotent).
  `LocalKek` cannot destroy anything for real; it is refused in staging/production.
- `audit::pii::PiiCipher` is implemented by `Keyring`: the audit crate's PII before/after values.
- Key lifecycle events are audited: `secrets.data_key.create` / `.rotate`, `security_alert.data_key.destroy`.

Startup guard: the api reads `SECRETS_KEK` (`local` + `SECRETS_LOCAL_KEK_FILE`, or `aws-kms` +
`SECRETS_KMS_ALIAS_PREFIX`) and refuses to start with `local` outside `local`/`test`
(`bins/api/tests/startup_config.rs`). Any other binary that builds a `Keyring` must apply `check_kek_allowed` the
same way.

Using it from a module: keep the ciphertext in a `bytea` column named `<field>_enc` (+ `<field>_bidx bytea` and
`<field>_bidx_version int` when searchable), pass `FieldRef { table, column, row: id.as_bytes() }`, never log
values, check the reveal permission before `open_field`.

Must NOT go here: key material in code, files of the repo, logs, errors or panics; any plaintext in logs; the KMS
key policy template, the runtime principal's KMS permissions and the alias prefix (IaC, claude-devops); business
rules about WHO may reveal values (callers).

Not built yet (follow-ups, issue `ai-workspace/reports/issues/2026-12-11_T-0109-kek-wiring-kms-iac-reencrypt.md`):
the tenant-deletion job that calls the two shred steps (worker, after T-0110); calling `provision_tenant` from
the tenant-create flow; building `AwsKmsKek` in the binaries (with the first module that stores `enc` columns);
the background re-encrypt job after a rotation (T-0110).
