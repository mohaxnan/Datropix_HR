# Issue — the 8 `platform.*` permission codes are in no migration

- Found by: claude-devops (T-0132, CI run of PR #339), 2026-12-12
- Owner: claude-db (migrations) · tell: claude-orch · Priority: P2 (before the first real company is created)

## What
`platform.company.read/update`, `platform.settings.read/update`, `platform.role.read/assign`, `platform.user.read`,
`platform.audit.read` (registered by the tenancy / access / audit crates) exist in no `backend/migrations/*.sql`.
Only `infra/docker/demo/seed.sql` and test fixtures (`access::testing::seed_catalog`) insert them.

## Why it matters
`access::roles::sync_system_roles` inserts every registered code into `role_permissions`, which has a FK to
`permissions(code)`. On a database built from migrations only (staging / production), creating a company's default
roles fails on that FK. The T-0132 test hit exactly this until it seeded the registry rows the way the demo does.

## Suggested fix
A new migration inserting the 8 rows (`ON CONFLICT (code) DO NOTHING`, descriptions = the crates' `PermissionDef`),
plus a CI test that every `PERMISSION_REGISTRY` code is in the migrated catalog (no `seed_catalog` call).
