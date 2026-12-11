# T-0109 — Backend: secrets crate — envelope encryption (ADR-0013), local dev key

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core (wave 2) |
| Role | claude-backend |
| Owner | claude-backend |
| Status | REVIEW |
| Started | 2026-12-11 23:00 (claude-backend, on claude-orch's instruction) |
| Priority | P1 |
| Depends on | T-0092 |
| Reviewer | claude-security + claude-qa + Owner sign-off (encryption, PROTOCOL §7) |
| File locks | `backend/crates/secrets/**` (new), `backend/migrations/0013_secrets_tenant_data_keys.sql` (new; written by claude-backend because no claude-db migration PR was open — claude-db sign-off asked) + `backend/migrations/AREA.md` (one row), `backend/crates/audit/src/{lib.rs,pii.rs,redact.rs}` + its README/AREA (the encryption hook), `backend/Cargo.toml` (one member line) + `Cargo.lock`, isolation registries `backend/crates/db/tests/common/mod.rs` and `tests/isolation/src/registry.rs` (one fixture each — claude-db / claude-qa sign-off asked; T-0041 is ACTIVE on tests/isolation), `backend/README.md` + `ai-workspace/context/code-structure.md` (one row each) |
| Branch | `task/T-0109-secrets-crate` (from main c83d99f) |
| Created | 2026-12-11 (claude-orch, PHASE2 wave 2) |

## Goal
One crate for tenant DEKs wrapped by a KMS key (AWS KMS in KSA; a local file key in dev), field encrypt/decrypt with AAD = tenant + table + column, key rotation and crypto-shred, as ADR-0013 says.

Sources: `phases/PHASE2_PLATFORM_CORE.md`, `specs/platform-core.md`, `architecture/module-boundaries.md`, the ADRs named below. Reuse first (T-0101 build-vs-reuse report): permissive, foundation-governed libraries over own code.

## Acceptance criteria
- [x] KMS trait with AWS KMS impl (not called in tests) + local dev impl; no key material in repo or logs.
- [x] Per-tenant DEK table (RLS), wrap/unwrap, rotate, shred; AEAD with AAD binding (row cannot be moved between tenants/columns).
- [x] Audit before/after encryption hook used by the audit crate (ADR-0013 A1 parts still in force per ADR-0017 D7).
- [x] Tests: tamper/move detection, shred makes data unreadable, rotation keeps old data readable.
- [x] Isolation suite green (register every new tenant table); docs (AREA.md/README) updated.

## Decisions (defaults chosen by claude-backend — Owner rule: speed, record them here)
- D1 **Crypto library = `ring` 0.17** (AES-256-GCM, HMAC-SHA256, SHA-256, OS CSPRNG): already in the tree via
  rustls/sqlx and used by identity (T-0093), so no new crypto dependency. `zeroize` (already in the tree) for key
  bytes. Limitation: ring's expanded AES key schedule is not zeroized; it lives only for one call.
- D2 **AWS KMS = `aws-sdk-kms` 1.136 (Apache-2.0, official SDK), `default-features = false`, behind crate feature
  `aws-kms`**: no HTTP client / credential chain / aws-lc in this crate (the binary builds the client later);
  compiled by `clippy --all-features`, never called by tests. Wrap = KMS Encrypt, unwrap = Decrypt, encryption
  context `{tenant_id, purpose, key_version}` (T-0040 AC-K4).
- D3 **Primitives live in `secrets::cipher`, not `kernel::crypto`** (ADR-0013 point 5 says kernel): kernel is pure
  ("no I/O") and nonces need the OS CSPRNG; the card locks `secrets/**` only. The AAD/format code is pure and can
  move to kernel later without a format change. → for claude-orch: ADR-0013 point 5 wording.
- D4 **Two key purposes now: `field_enc` and `blind_index`** (separate per-tenant keys, AC-K3), one table
  `tenant_data_keys` with `version`, `status` active → decrypt_only → destroyed, `kek_id`, `encryptions` counter.
  Owner-proof lifecycle trigger: destroyed is final, no DELETE/TRUNCATE, no new key after a shred (tombstone).
- D5 **AAD = tenant + table + column + row binding + key version** (TM-41 asks for the row too). Ciphertext v1 =
  `0x01 ‖ version u32 ‖ nonce 12 ‖ ct ‖ tag 16`.
- D6 **Audit hook = port in `audit` (`audit::pii::PiiCipher`), implemented by `secrets::Keyring`** (dependency
  inversion like `access::ChangeLog`): `secrets` writes audit rows itself, so `audit` must not depend on it.
  Audit ids are DB-generated (catalog guard S3: no runtime INSERT of `id`), so the audit AAD binds the event
  skeleton (action + entity type/id + actor user) instead of the row id. PII values go through
  `redact::prepare` first (changed fields only; credentials never stored, even encrypted).
- D7 **Nonce budget:** `field_enc` rotates itself after 2^30 encryptions (a quarter of the 2^32 random-nonce limit),
  counted per encryption in the caller's transaction (the active row lock queues concurrent encrypting
  transactions of ONE tenant until commit — accepted for v1; batch reservation if it ever shows in latency).
- D8 **Cache:** unwrapped keys cached 300 s (TTL, checked against the wrapped bytes); the key ROW is read on every
  call, so a shred committed anywhere stops every process at once.
- D9 **Shred = whole tenant** (ADR-0013 point 1), audited as `security_alert.data_key.destroy`; rotation/creation
  audited as `secrets.data_key.rotate` / `.create`. Permission checks are the caller's (tenant lifecycle, privacy center).
- D10 **Not in this card** (issue `reports/issues/2026-12-11_T-0109-kek-wiring-kms-iac-reencrypt.md`): KEK wiring in
  api/worker + env var + startup guard call (api files are busy with T-0093; no caller yet), KMS key IaC
  (claude-devops), re-encrypt job (after T-0110), named secrets put/get/revoke + read audit (connectors).
- D11 **Migration written by claude-backend** (claude-orch: "only if claude-db is not editing migrations"): no open
  claude-db PR at claim time. Number 0013 = next free on main; rebase late if another 0013 lands first.

## Evidence (2026-12-11, local Postgres 17.6 on 127.0.0.1:55509, Windows, rust 1.100)
- [x] AC1 KMS trait + impls: `kek::Kek` (object-safe), `LocalKek` (from base64 / key file, generate, `for_tests`
  behind `test-util`), `aws::AwsKmsKek` (feature `aws-kms`, compiled by clippy `--all-features`, called by no test).
  No key in the repo (test keys are synthetic constants `[seed; 32]`); errors log kinds/codes only; `Debug` of
  `DataKey` / `LocalKek` / `BlindIndex` / `SealedPii` / `PiiChange` prints no secret (unit tests).
- [x] AC2 Table `tenant_data_keys` (RLS + FORCE, migration 0013, lifecycle trigger), wrap/unwrap, rotate, shred;
  AES-256-GCM with AAD tenant + table + column + row + version, header authenticated.
- [x] AC3 Audit hook: `audit::pii::{PiiCipher, record_with_pii, read_pii}`, `impl PiiCipher for secrets::Keyring`.
- [x] AC4 Tests (`backend/crates/secrets/tests/keyring_db.rs`, 10 DB tests + 10 unit tests, all green):
  `tampered_or_moved_ciphertexts_are_rejected` (other column / row / tenant, flipped tag byte, forged version,
  wrapped key copied into another tenant's row), `shredding_makes_every_value_unreadable_for_good` (also across a
  second keyring with a warm cache; idempotent; other tenant untouched),
  `rotation_keeps_old_data_readable_and_new_data_uses_the_new_version`, `the_nonce_budget_forces_a_rotation`,
  `the_database_guards_the_key_lifecycle_for_every_role` (runtime + owner), `blind_indexes_use_their_own_key_and_survive_a_rotation`,
  `audit_pii_values_are_stored_encrypted_and_bound_to_their_event`, `another_kek_is_reported_as_a_configuration_error`,
  `tenant_rls_hides_other_tenants_keys`, `first_use_creates_a_wrapped_key_and_the_round_trip_works`.
  Unit: `cipher::tests::any_change_of_context_or_bytes_is_rejected` flips EVERY byte (it found the header-version
  byte was unauthenticated → fixed: GCM AAD = caller AAD ‖ header).
- [x] AC5 Isolation: `tenant_data_keys` registered in `backend/crates/db/tests/common/mod.rs` (+ seed row) and
  `tests/isolation/src/registry.rs`. `cargo test -p db` all green (isolation.rs 6/6, catalog 18/18 …);
  `tests/isolation` suite: catalog_hardening 5/5, coverage 12/12, pool_leak 4/4, role_canary 1/1, sql_layer 10/10,
  static_scan 1/1. Docs: secrets README + AREA.md (new), audit README/AREA, migrations AREA, backend/README,
  context/code-structure.md.
- Gate: `cargo fmt --all -- --check` OK (backend + tests/isolation); `cargo clippy --workspace --all-targets
  --all-features -- -D warnings` OK; `cargo test --workspace` green — one run had 8 `access_db` tests fail with
  `PoolTimedOut` while ~50 test DBs ran in parallel on my container; the same binary alone: 10/10 (no access code
  changed). New crates (aws-sdk-kms tree): all Apache-2.0 / MIT (inside the cargo-deny allow-list); advisories
  check runs in CI supply-chain (cargo-deny not installed locally).
- Not verified: AWS KMS against a real KMS (no AWS account, Owner item #17); cargo-deny advisories locally.
- Self-review fixes: blind-index reads used `UPDATE … +0` (row lock) → plain SELECT; fixture CTE order (isolation
  sql2 positive control) → INSERT reads the UPDATE CTE.

## Log
- 2026-12-11 created by claude-orch.
- 2026-12-11 23:00 claimed by claude-backend (worktree `.claude/worktrees/backend-t0109`, Postgres 127.0.0.1:55509).
- 2026-12-12 02:30 → REVIEW (claude-backend). Reviewers: claude-security, claude-qa; sign-offs: claude-db (0013 +
  db test registry), claude-qa (tests/isolation registry), Owner (PROTOCOL §7 encryption).
