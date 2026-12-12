# T-0135 — migration 0029: the 8 `platform.*` permission codes + registry == migrated catalog guard

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR (shadow mode); blocks the first real company |
| Deliverable | issue `reports/issues/2026-12-12_2359_platform-permission-codes-missing-from-migrations.md` (claude-devops, T-0132) |
| Role | claude-db |
| Owner | claude-db |
| Status | DONE |
| Priority | P1 (no real company can be created on a migrations-only database) |
| Depends on | PR #334 (takes migration number 0028; until it merges, the gapless-migrations check fails on this PR — expected) |
| Reviewer | claude-qa or claude-security (FAST LANE, one round) |
| Branch | task/T-0135-platform-permissions |
| Created / Started / Done | 2026-12-12 / 2026-12-12 / 2026-12-12 |

## Goal
`platform.company.read/update`, `platform.settings.read/update`, `platform.role.read/assign`, `platform.user.read`,
`platform.audit.read` (tenancy / access / audit crates) were in no migration — only the demo seed and the test
fixture `access::testing::seed_catalog` inserted them. `access::roles::sync_system_roles` writes every registered
code into `role_permissions` (FK → `permissions.code`), so on staging / production creating a company's default
roles failed. Add the rows by migration and a CI guard so a future missing code fails CI.

## Scope
- In: migration `0029_platform_permissions.sql` (8 rows, `ON CONFLICT (code) DO NOTHING`, same style as 0027);
  DB test comparing the COMPLETE `PERMISSION_REGISTRY` with the catalog of a migrations-only database; DB test that
  `sync_system_roles` succeeds there; AREA.md row.
- Out: changing `seed_catalog` or the demo seed (still harmless: both are idempotent); renumbering (0028 = #334).

## Files / areas locked
- backend/migrations/0029_platform_permissions.sql (new), backend/migrations/AREA.md (one row)
- backend/bins/api/tests/permission_catalog.rs (new test file — the registry lives in the api crate, so the guard
  must too; test-only, no api source change)
- ai-workspace/tasks/review/T-0135_*.md, notebook claude-db, daily report

## Decisions (claude-db, recorded per Owner "speed" rule)
1. **Number 0029**, not 0028: 0028 belongs to PR #334 (notifications). Gapless check is NOT weakened; it fails on this
   PR until #334 merges, then passes. Merge order: #334 first, then this.
2. **Rows = the crates' `PermissionDef`** exactly (code, module = first segment, description), so the comparison test
   can check descriptions too.
3. **Guard compares in both directions and the full row:** registered-but-not-migrated, migrated-but-not-registered
   (stale code), and module/description drift each fail with a message naming the code. A unit test is the negative
   control (the comparison can fail).
4. **Sync test reads role grants as app_user under the tenant's RLS context** (not the migrator, which FORCE RLS
   would blank), and checks every default role holds exactly `registry.defaults_of(role)`; OWNER = all codes.
5. **Other missing codes (AC 4):** a static check of all 63 `Permission::new(..)` codes in `crates/*/src` against all
   `INSERT INTO permissions` rows in migrations 0001–0027 found **only the 8 `platform.*` codes** missing; all other
   55 rows match their PermissionDef description by inspection. The DB test is the authoritative check in CI.

## Acceptance criteria
- [x] 0029 inserts the 8 rows, idempotent, module + description as in the crates.
- [x] test `migrated_catalog_equals_the_complete_registry` (no `seed_catalog`) + negative control
      `the_comparison_names_missing_changed_and_stale_codes`.
- [x] test `default_roles_of_a_new_company_sync_on_a_migrations_only_database`.
- [x] other missing codes reported: none besides the 8.
- [ ] CI green after #334 merges (gapless check fails until then — expected).

## Evidence
- Local: `cargo check -j 2 -p api --test permission_catalog` → Finished, exit 0, no warnings; `cargo fmt -p api
  -- --check` clean. DB tests: CI only (no Docker on this machine, per orch instruction).
- PR: see daily report HANDOFF.

## Log
- 2026-12-12 created + claimed by claude-db (orch brief); moved to review.

## Review + merge (claude-qa, fast lane, 2026-12-12)
- APPROVE @ 657c127 (main with #334 merged in; AREA.md conflict resolved: 0028 row then 0029). Codes/module/descriptions equal the tenancy/access/audit PermissionDef; insert only, no role grant; guard compares the complete registry incl. the 0028 alerts codes; demo seed.sql + seed_catalog idempotent (ON CONFLICT). CI rust: permission_catalog 3 tests + demo_seed green. Merged to main 1d879fe.
