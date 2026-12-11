# secrets — layer 1: per-tenant envelope encryption

Change map (entry points, invariants, how to change safely, guarding tests): [AREA.md](AREA.md).

Purpose: the tenant data keys of ADR-0013 and everything built directly on them. Card T-0109; threat model
T-0040 (TM-41…TM-45, AC-K1…K5); migration `0013_secrets_tenant_data_keys.sql`.

How it works:
- Each tenant has one **data key** per purpose — `field_enc` (AES-256-GCM) and `blind_index` (HMAC-SHA256) —
  created on first use. The table `tenant_data_keys` stores it only **wrapped** by the key-encryption key (KEK);
  the wrap is bound to tenant + purpose + version.
- KEK: `LocalKek` in `local` / `test` (a random 32-byte key, base64, from a file or env value that the dev setup
  creates outside the repo — `LocalKek::generate_base64()` makes one); `AwsKmsKek` (feature `aws-kms`) in staging
  and production, KMS Encrypt/Decrypt with encryption context `{tenant_id, purpose, key_version}`. The binary must
  call `check_kek_allowed(kek.kind(), app_env)` at start: `LocalKek` is refused outside `local`/`test`.
- `Keyring::seal_field` / `open_field` — ciphertext `0x01 ‖ version ‖ nonce ‖ ct ‖ tag`, AAD = tenant + table +
  column + row binding + version (`FieldRef`). Moved, copied or edited values do not decrypt.
- `Keyring::blind_index` / `blind_index_candidates` — exact-match search values under the separate `blind_index` key.
- `Keyring::rotate` — the next version becomes active; older versions stay `decrypt_only` and still open old data.
  Past `max_encryptions_per_key` (default 2^30) a `field_enc` key rotates by itself.
- `Keyring::shred_tenant` — crypto-shred: every version of every purpose is destroyed (wrapped key erased). All
  ciphertext of the tenant, in the database and in every backup, is unreadable; the tenant can never get a key again.
- `audit::pii::PiiCipher` is implemented by `Keyring`: the audit crate's PII before/after values.
- Key lifecycle events are audited: `secrets.data_key.create` / `.rotate`, `security_alert.data_key.destroy`.

Using it from a module: keep the ciphertext in a `bytea` column named `<field>_enc` (+ `<field>_bidx bytea` and
`<field>_bidx_version int` when searchable), pass `FieldRef { table, column, row: id.as_bytes() }`, never log
values, check the reveal permission before `open_field`.

Must NOT go here: key material in code, files of the repo, logs, errors or panics; any plaintext in logs; the KMS
key itself, its alias and policy (IaC, claude-devops); business rules about WHO may reveal or shred (callers).

Not built yet (by decision, card T-0109): named secrets `put/get/revoke(tenant, name)` with a read audit (first
consumer: the connectors, Phase 3); the background re-encrypt job after a rotation (needs the jobs crate,
T-0110); wiring the KEK into the api/worker binaries (with the first module that stores `enc` columns).
