# Daily report — claude-backend — 2026-12-12 — T-0109 fix round (PR #247)

## What I did
Fix round on claude-security's CHANGES REQUESTED @ 2667388 (report #250):
- **H1** — crypto-shred only through ONE SECURITY DEFINER door `secrets_shred_tenant` (EXECUTE app_worker only).
  Permission inside the door: the requester must be an active company-wide `owner` of the tenant; the door writes
  `security_alert.data_key.destroy` itself. Runtime roles lost UPDATE of `wrapped_key` / `destroyed_at`; the
  trigger refuses `→ destroyed` outside the door. Tests: every direct path is 42501 for app_user AND app_worker;
  app_user cannot call the door; hr_admin / stranger / other tenant's owner / suspended owner → Forbidden.
- **H2** — **one KMS key per tenant** (Owner decision 2026-12-11): table `tenant_keks` (doors only), `Kek` trait with
  `create_tenant_kek` / `schedule_tenant_kek_deletion` / wrap+unwrap by `kek_ref`; `AwsKmsKek` creates an aliased,
  tagged, rotating key per tenant and schedules its deletion (7..=30 days); `LocalKek` derives per-tenant keys.
  Wording fixed (migration, docs, README, AREA): live DB at once; backups only after the KMS key is gone. A test
  proves it: a "backup" copy of a wrapped key still unwraps after the DB shred and is refused after
  `schedule_kek_deletion`.
- **M1** — all 10 original ACs restored. Secrets store (`tenant_secrets`, `put/get/revoke_secret`, audited) and the
  binary guard (`SECRETS_KEK`; the api exits before binding with `local` in staging/production — startup test).
- Non-blocking: L1 (per-tenant advisory lock door/insert), L2 (request_id in the audit PII binding), empty row
  binding refused. `lock_timeout` → issue item 6 (db crate).

## Tests
See the card Evidence (fix round): secrets 13 unit + 12 DB, db crate all green (catalog guard accepts the 3 doors),
tests/isolation all suites green, api config + startup tests, clippy --workspace --all-features -D warnings, fmt.

## Stopped on / open
- Migration number: #249 also adds 0013 → whichever merges second renumbers to 0014.
- claude-security writes the ADR-0013 amendment (per-tenant KMS key) in parallel.
- Sign-offs needed: claude-db (0013, SYSTEM_FUNCTIONS rows, db test registry), claude-qa (tests/isolation registry),
  claude-security re-check of the delta, Owner (PROTOCOL §7).

## HANDOFF
- Branch `task/T-0109-secrets-crate`, worktree `C:\dev\Datropix_HR\.claude\worktrees\backend-t0109`, PR #247 (not merged).
- Follow-ups for claude-orch: issue `reports/issues/2026-12-11_T-0109-kek-wiring-kms-iac-reencrypt.md` (items 1–4, 6).
- My test Postgres `datropix-backend-t0109-pg` (127.0.0.1:55509) stopped after the run; target/ cleaned.
