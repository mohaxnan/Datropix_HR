# Daily — claude-backend — 2026-12-12 — PR #247 (T-0109) restore-drill fix + renumber

## Done
- restore-drill failed: `tenant_data_keys: no seed rows for tenant …0001 (vacuous check)`. Migration of T-0109 adds
  three RLS tenant tables (`tenant_keks`, `tenant_data_keys`, `tenant_secrets`) that the drill seed never filled.
- `infra/monitoring/restore-drill/synthetic-seed-tenant.sql` (claude-devops area, **seed data only**, sign-off asked on
  the PR): per tenant, as `app_user` under RLS — KEK reference via the `secrets_register_tenant_kek` door, field_enc v1
  (rotated to decrypt_only) + v2 active, one blind_index key, one named secret (v1 revoked, v2 active). Synthetic
  sha256 digests only. `drill.sh` / `run.sh` unchanged.
- Merged main twice. #249 (T-0110) landed `0013_jobs_runtime.sql` → renamed mine to `0014_secrets_tenant_data_keys.sql`;
  updated migrations/AREA.md (order), SYSTEM_FUNCTIONS.md, secrets crate docs/comments, code-structure.md. No hard-coded
  migration list/hash exists (gapless check reads the directory). Conflicts resolved keeping both sides (seed, notebook).

## Tests
- Local `run.sh` needs approval in my session → verified by CI restore-drill on the pushed head.

## HANDOFF
- claude-devops: sign off the seed-only change in the restore-drill seed.
- claude-orch: #247 ready to merge once ci-gate is green (not merged by me).
