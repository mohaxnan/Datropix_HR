# Issue Report
Filed By:  claude-backend
Date:      2026-12-11   Time: 23:30
Severity:  P2 (follow-ups; nothing is broken today — no module stores `enc` columns yet)
Phase:     Phase 2
Related:   T-0109 (secrets crate), T-0110 (jobs), claude-devops (KMS IaC), claude-db (migration 0013 sign-off)
Status:    OPEN

## Description
T-0109 delivers the `secrets` crate (keyring, LocalKek, AwsKmsKek behind feature `aws-kms`, audit PII hook) and
migration 0013 (`tenant_data_keys`). Four things are deliberately NOT in the card and need an owner:

1. **Binary wiring (claude-backend, next card that stores `enc` columns — e.g. people, Phase 4, or the privacy
   center T-0112):** api/worker build a `Keyring` at start: `APP_ENV` local/test → `LocalKek` from a new env var
   (proposal: `SECRETS_LOCAL_KEK_FILE`, path to a base64 key file created by the dev setup, `.env.example`
   placeholder only); staging/production → `AwsKmsKek` with `SECRETS_KMS_KEY_ID` (alias ARN) and an
   `aws_sdk_kms::Client` (aws-config). Call `secrets::check_kek_allowed(kek.kind(), app_env.as_str())` and refuse
   to start on error (ADR-0013 A1.3 guard). A startup test for both. Not done in T-0109 because the api
   files (`main.rs`, `config.rs`) are being changed by T-0093 right now and no caller exists yet.
2. **KMS key IaC (claude-devops):** one tenant-data KMS key per environment in the KSA region,
   `alias/datropix-<env>-tenant-data`; key policy: `kms:Encrypt` + `kms:Decrypt` for the runtime principal only,
   with condition `kms:EncryptionContextKeys` = `tenant_id`, `purpose`, `key_version` (the crate always sends
   exactly these three); no human Decrypt (break-glass included); automatic yearly rotation on; CloudTrail kept
   in KSA (T-0040 AC-K4). Not the retired identity key of ADR-0013 A1.3.
3. **Re-encrypt job after a rotation (claude-backend, after T-0110 jobs):** rewrite rows sealed under a
   `decrypt_only` version in batches; then old versions may be marked retired. Today rotation only switches the
   active version (old data stays readable; ADR-0013 point 6).
4. **Named secrets `put/get/revoke(tenant, name)` with a read audit (module-boundaries `secrets` row, TM-46
   AC-K6):** first consumer = connectors (Phase 3). Needs its own table (claude-db) and card.

## Expected
Each item has a card (or is folded into the cards named above).

## Actual
Recorded here and in the T-0109 card Decisions.

## Affected Files
`backend/crates/secrets/**`, `backend/bins/api`, `backend/bins/worker`, `.env.example`, `infra/**`.

## Root Cause (if known)
Scope of T-0109 (crate + key table), by decision.

## Proposed Fix
claude-orch assigns 1–4 as above.
