# Issue Report
Filed By:  claude-backend
Date:      2026-12-11   Time: 23:30   (updated 2026-12-12, fix round of PR #247)
Severity:  P2 (follow-ups; nothing is broken today — no module stores `enc` columns yet)
Phase:     Phase 2
Related:   T-0109 (secrets crate), T-0110 (jobs), claude-devops (KMS IaC), claude-db (migration 0013 sign-off),
           claude-security (ADR-0013 amendment "KMS key per tenant", Owner decision 2026-12-11)
Status:    OPEN

## Description
T-0109 delivers the `secrets` crate (keyring, per-tenant KEK trait, LocalKek, AwsKmsKek behind feature `aws-kms`,
secrets store, audit PII hook), migration 0013 (`tenant_keks`, `tenant_data_keys`, `tenant_secrets`, three doors)
and the api startup guard (`SECRETS_KEK`, local refused in staging/production). After the fix round, these items
are still NOT in the card and need an owner:

1. **Build the KEK in the binaries (claude-backend, with the first module that stores `enc` columns / the
   tenant-deletion job):** the api already parses and guards `SECRETS_KEK` (`local` + `SECRETS_LOCAL_KEK_FILE`,
   `aws-kms` + `SECRETS_KMS_ALIAS_PREFIX`); building the `Keyring` (and an `aws_sdk_kms::Client` via aws-config for
   `aws-kms`) is the next step. The worker must apply the same guard when it builds one (its config is being
   changed by T-0110 / PR #249, so not touched here). `.env.example` (repo root, outside this card's locks) needs
   the three variables under a "--- T-0109 ---" header.
2. **KMS IaC (claude-devops) — changed by the per-tenant decision:** no single tenant-data key any more. The
   runtime principal needs `kms:CreateKey` (tag `tenant_id` required), `kms:CreateAlias` on
   `alias/datropix-<env>-tenant-*` only, `kms:DescribeKey`, `kms:EnableKeyRotation`, `kms:Encrypt`/`kms:Decrypt`
   with condition `kms:EncryptionContextKeys` = `tenant_id`, `purpose`, `key_version`, and `kms:ScheduleKeyDeletion`
   (worker principal only); **never** `kms:CancelKeyDeletion`, `kms:DisableKeyRotation`, `kms:PutKeyPolicy`.
   A default key policy for created keys (or a permissions boundary), CloudTrail in KSA, an alarm on
   ScheduleKeyDeletion/CancelKeyDeletion, and the waiting period (proposal 30 days; ADR-0013 amendment).
   Key count = tenant count: check the KMS per-key monthly cost in the pricing model (claude-research).
3. **Tenant-deletion job (claude-backend, after T-0110):** runs `Keyring::shred_tenant` (worker, requested by the
   owner who asked for the deletion) and, after commit, `Keyring::schedule_kek_deletion` with retries until it
   returns `Some`/`None`. The tenant-create flow calls `Keyring::provision_tenant` (today: lazy on first key use).
4. **Re-encrypt job after a rotation (claude-backend, after T-0110 jobs):** rewrite rows sealed under a
   `decrypt_only` version in batches; then old versions may be marked retired. Today rotation only switches the
   active version (old data stays readable; ADR-0013 point 6).
5. ~~Named secrets store~~ — DONE in T-0109 (security review M1): `Keyring::{put,get,revoke}_secret`, table
   `tenant_secrets`, audited create/read/revoke.
6. **Non-blocking review items left open:** `lock_timeout` for the per-tenant active-key row lock (L-level) — a
   connection-level setting belongs to the db crate's transaction setup (claude-db).

## Expected
Each item has a card (or is folded into the cards named above).

## Actual
Recorded here and in the T-0109 card Decisions.

## Affected Files
`backend/bins/api`, `backend/bins/worker`, `.env.example`, `infra/**`, tenancy create flow.

## Proposed Fix
claude-orch assigns 1–4 and 6 as above.
