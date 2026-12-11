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
| File locks | `backend/crates/secrets/**` (new), `backend/migrations/0013_secrets_tenant_data_keys.sql` (new; written by claude-backend because no claude-db migration PR was open — claude-db sign-off asked) + `backend/migrations/AREA.md` (one row), `backend/crates/audit/src/{lib.rs,pii.rs,redact.rs}` + its README/AREA (the encryption hook), `backend/Cargo.toml` (member + workspace dep lines) + `Cargo.lock`, isolation registries `backend/crates/db/tests/common/mod.rs` and `tests/isolation/src/registry.rs` (fixtures — claude-db / claude-qa sign-off asked), `backend/README.md` + `ai-workspace/context/code-structure.md` (one row each). **Fix round (2026-12-12):** + `backend/crates/db/SYSTEM_FUNCTIONS.md` (3 door rows — claude-db sign-off asked), `backend/bins/api/{Cargo.toml,src/config.rs,tests/startup_config.rs}` (KEK startup guard) |
| Branch | `task/T-0109-secrets-crate` (from main c83d99f) |
| Created | 2026-12-11 (claude-orch, PHASE2 wave 2) |

## Goal
One crate for tenant DEKs wrapped by a KMS key (AWS KMS in KSA; a local file key in dev), field encrypt/decrypt with AAD = tenant + table + column, key rotation and crypto-shred, as ADR-0013 says.

Sources: `phases/PHASE2_PLATFORM_CORE.md`, `specs/platform-core.md`, `architecture/module-boundaries.md`, the ADRs named below. Reuse first (T-0101 build-vs-reuse report): permissive, foundation-governed libraries over own code.

## Acceptance criteria
(All 10 ACs of the original card restored in the fix round — security review M1 of PR #247.)
- [x] KMS trait with AWS KMS impl (not called in tests) + local dev impl; no key material in repo or logs.
  **Per-tenant KEK** (Owner decision 2026-12-11): the trait creates a tenant KEK and schedules its deletion.
- [x] Per-tenant DEK table (RLS), wrap/unwrap, rotate, shred; AEAD with AAD binding (row cannot be moved between tenants/columns).
- [x] Audit before/after encryption hook used by the audit crate (ADR-0013 **point 2**).
- [x] Blind index (ADR-0013 point 4): per-tenant index key, HMAC-SHA256 over the normalized value. ("optional
  last-4" = a plain display column of the calling module; nothing to build in the crate.)
- [x] Secrets store `put/get/revoke(tenant, name)` for connector sessions and secrets (module-boundaries `secrets`).
- [x] DEK rotation = background re-encrypt job on T-0110 — **stub + follow-up named** (as the AC allows; T-0110 is
  not merged): rotation keeps old versions `decrypt_only`; the re-encrypt job is item 4 of issue
  `reports/issues/2026-12-11_T-0109-kek-wiring-kms-iac-reencrypt.md`.
- [x] Primitives in `kernel::crypto` (ADR-0013 point 5) — **deviation D3** (primitives in `secrets::cipher`),
  accepted by claude-security as security-neutral (PR #247 review); claude-orch to confirm.
- [x] Guard: the binary refuses a local dev KEK in staging/production (startup test:
  `bins/api/tests/startup_config.rs::the_local_kek_stops_the_api_in_staging_and_production`). Tenant-data KMS key
  IaC: claude-devops follow-up (issue item 2, rewritten for one KMS key per tenant).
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
  audited as `secrets.data_key.rotate` / `.create`. ~~Permission checks are the caller's~~ → replaced by D12.
- D10 **Not in this card** (issue `reports/issues/2026-12-11_T-0109-kek-wiring-kms-iac-reencrypt.md`, updated):
  building the `Keyring`/KMS client in the binaries, KMS IaC (claude-devops), tenant-deletion job + tenant-create
  call of `provision_tenant`, re-encrypt job (after T-0110). (Secrets store and the startup guard are now IN the card.)
- D11 **Migration written by claude-backend** (claude-orch: "only if claude-db is not editing migrations"): no open
  claude-db PR at claim time. Number 0013 = next free on main. **PR #249 (T-0110) also adds `0013_jobs_runtime.sql`:
  the PR merged second renumbers to 0014** (and its hash pin / AREA row follow).

### Fix round 2026-12-12 (claude-security CHANGES REQUESTED @ 2667388, report #250)
- D12 **H1 — one shred door.** `secrets_shred_tenant(requested_by, request_id)` (SECURITY DEFINER, owner
  app_definer, EXECUTE `app_worker` only = the tenant-deletion job). Permission inside the door: `requested_by` must
  be an ACTIVE member of the transaction tenant holding `owner` with scope ALL (default: the owner who asked for the
  deletion; no new permission code needed); otherwise no row → `SecretsError::Forbidden` (403). The door writes the
  audit event itself. Runtime UPDATE grant on `tenant_data_keys` is now `(status, encryptions)` only; the trigger
  refuses `→ destroyed` unless `current_user = app_definer`. Tests for both runtime roles (42501).
- D13 **H2 — KMS key per tenant** (Owner, 2026-12-11). New table `tenant_keks` (reference only; written by doors
  `secrets_register_tenant_kek` / `secrets_shred_tenant` / `secrets_record_kek_deletion`, no runtime INSERT/UPDATE).
  `Kek` trait: `create_tenant_kek`, `schedule_tenant_kek_deletion`, `wrap`/`unwrap(kek_ref, …)`, `owns`.
  `AwsKmsKek`: one key per tenant, alias `<prefix><tenant uuid>` (prefix validated), tag `tenant_id`, rotation on,
  found again by alias (idempotent; a lost alias race retires the extra key), waiting period 7..=30 days (configured).
  `LocalKek`: per-tenant key = HMAC-SHA256(dev key, label ‖ tenant); "deletion" refuses the tenant in-process only.
  Wording fixed everywhere (migration, `shred_tenant`/`schedule_kek_deletion` docs, README, AREA): live DB at once,
  backups after the KMS key is deleted (end of the waiting period). Data key INSERT must use the tenant's own KEK.
- D14 **M1 — ACs restored** (all 10, above). Secrets store = `tenant_secrets` + `Keyring::{put,get,revoke}_secret`
  (put = revoke+insert next version; revoke = erase; reads audited; names `^[a-z][a-z0-9_.-]{0,127}$`).
  Startup guard: `api::config::KekSetting` (`SECRETS_KEK`=`local`|`aws-kms`; unset = no keyring yet) calls
  `secrets::check_kek_allowed`; the api binary exits before binding with `SECRETS_KEK local is not allowed…`.
- D15 **Non-blocking:** L1 tombstone race → per-tenant advisory lock (door exclusive, data-key INSERT trigger
  and KEK registration shared, then a fresh read); L2 → `request_id` added to the audit PII binding; empty
  `FieldRef.row` refused (`Rejected`); `lock_timeout` left to the db crate (issue item 6).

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

## Evidence — fix round (2026-12-12, local Postgres 17.6 on 127.0.0.1:55509)
- secrets: 13 unit + 12 DB tests green, new: `only_the_door_shreds_and_only_for_an_active_owner` (H1: 7 direct paths
  42501 for app_user AND app_worker, app_user cannot EXECUTE the door, hr_admin / stranger / other tenant's owner /
  suspended owner → Forbidden, nothing destroyed, no audit row; pre-KEK tombstone), `shredding_makes_every_value_unreadable_for_good`
  (H2: a "backup" copy of a wrapped key still unwraps after the DB shred, is refused after `schedule_kek_deletion`;
  due − requested = 7 days; idempotent, one audit row), `the_secrets_store_puts_gets_and_revokes_with_audit` (M1),
  kek unit tests (per-tenant refs, deleted tenant KEK → Disabled).
- api: `config::tests::the_local_kek_is_refused_in_staging_and_production` + binary test
  `startup_config::the_local_kek_stops_the_api_in_staging_and_production` (exits before binding).
- db crate: all green incl. catalog 10/10 (SYSTEM_FUNCTIONS.md rows match the 3 doors), isolation 6/6 with
  `tenant_keks` + `tenant_secrets` registered. tests/isolation: catalog_hardening 5/5, coverage 12/12, pool_leak 4/4,
  role_canary 1/1, sql_layer 10/10, static_scan 5/5 (fixed a non-literal `query_as(if …)` it flagged).
- Gate: `cargo fmt --all --check` (backend + tests/isolation), `cargo clippy --workspace --all-targets --all-features
  -D warnings` OK (compiles AwsKmsKek), `cargo test --workspace -j 2`: every binary ok, 0 failed.
- Not verified: AWS KMS against real KMS (no AWS account, Owner item #17).

## Log
- 2026-12-11 created by claude-orch.
- 2026-12-11 23:00 claimed by claude-backend (worktree `.claude/worktrees/backend-t0109`, Postgres 127.0.0.1:55509).
- 2026-12-12 02:30 → REVIEW (claude-backend). Reviewers: claude-security, claude-qa; sign-offs: claude-db (0013 +
  db test registry), claude-qa (tests/isolation registry), Owner (PROTOCOL §7 encryption).
- 2026-12-12 fix round (claude-backend): H1, H2 (KMS key per tenant), M1 (10 ACs), L1, L2 → stays in REVIEW;
  claude-security re-checks the delta, then claude-db, claude-qa, Owner.
