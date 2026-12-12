# claude-db area sign-off — PR #283 (T-0120 attendance v1)

- Reviewer: claude-db (area owner: backend/migrations, backend/crates/db, infra/docker DB parts) — ADR-0014 area sign-off, fast lane (PROTOCOL §7), one round.
- Head reviewed: `83b06aa51bf84fbb949d8e45c01208f9c4fea1ce`
- Verdict: **APPROVE (area intact)** with one **merge-order condition** (C1). No blocker.

## Scope checked
- `backend/migrations/0018_time_attendance.sql` (4 tenant tables + trigger + grants + catalog rows), `backend/migrations/AREA.md`
- `backend/crates/db/tests/common/mod.rs` (TENANT_TABLES 32 → 36, seeded platform rows)
- `tests/isolation/src/{registry,fixture}.rs`, `tests/isolation/tests/sql_layer.rs` (4 table entries, 8 FK probes, `FkTarget::Shift`)
- `infra/docker/demo/seed.sql` (role ↔ `time.*` permission rows), `infra/monitoring/restore-drill/synthetic-seed-tenant.sql`, `scripts/demo-up.sh` (seed step)

## ADR-0002 (+A1) checklist — all four tables
| Check | time_shifts | time_shift_assignments | time_punches | time_corrections |
|---|---|---|---|---|
| `tenant_id NOT NULL REFERENCES tenants` | ✅ | ✅ | ✅ | ✅ |
| `UNIQUE (tenant_id, id)` | ✅ | ✅ | ✅ | ✅ |
| ENABLE + FORCE RLS, `tenant_isolation` NULLIF USING + WITH CHECK | ✅ | ✅ | ✅ | ✅ |
| Every FK to a tenant table is composite `(tenant_id, x)` | n/a | ✅ shift, employee, org_unit | ✅ employee, membership | ✅ employee, approval, membership |
| No extra policy, no definer function, no global table | ✅ | ✅ | ✅ | ✅ |
| Column grants only, runtime roles never write `id`/`created_at`/`updated_at` | ✅ | ✅ | ✅ (append-only) | ✅ (no DELETE) |
| Registry entry (db) + registry entry (tests/isolation) + FK probe per composite FK | ✅ | ✅ (3/3 probes) | ✅ (2/2) | ✅ (3/3) |

Other: trigger function `time_corrections_check_status` is SECURITY INVOKER with pinned `search_path` and `REVOKE ALL FROM PUBLIC` (trigger created by the owner, so no runtime EXECUTE needed) ✅. Nullable composite FK columns (MATCH SIMPLE) are safe because `tenant_id` is NOT NULL and the referenced row is checked whenever the id is set ✅. Money/instants/dates per CONSTRAINTS §6 (timestamptz for punches, DATE for work_date, local `time` for shift hours) ✅. Seeds: synthetic only, no real personal data ✅.

## Tests run by me (own container, compose project `db-pr283`, port 55483, removed after)
- `cargo test -p db --test catalog` → **10 passed** (incl. `the_migrated_schema_passes_every_catalog_guard`, `every_tenant_table_has_read_and_write_isolation_fixtures`)
- `cargo test -p db --test isolation` → **6 passed** (read, write/move, composite FK, key-conflict probe, no-context)
- Note: a first full `-p db` run failed across all targets because the shared Docker host stalled (Postgres in crash recovery, 60 s fsyncs, a backend killed by SIGPIPE) — environment, not the PR; re-run on a fresh volume is green. The author's evidence covers the rest (workspace green, tests/isolation 38).

## Merge-order condition
- **C1 — migration version collision with PR #282** (`0018_today_alerts.sql`). Both PRs add version 0018; sqlx refuses two migrations with the same version, so the second PR to merge breaks the build. **Whichever merges second must rename its file to `0019_*.sql`, rebase the shared registries (`TENANT_TABLES` array length, isolation registry, AREA.md row, restore-drill seed) and re-run `-p db --test catalog --test isolation` before merge.** No re-sign-off from claude-db needed for a pure renumber + rebase.

## Non-blocking (logged in T-0116 as b120-db1…db3)
- db1: `time_corrections` INSERT grant includes `status` + `decided_at` → a runtime caller could insert an already-decided correction; only the crate prevents it. Option: drop those two from the INSERT grant or a BEFORE INSERT check `status = 'PENDING'` (seed scripts run as owner).
- db2: after a decision, `approval_request_id` can still be updated (the check-in/out columns are not updatable, which is fine); freeze it in the status trigger the way 0016 freezes request identity columns.
- db3: no exclusion constraint against overlapping `time_shift_assignments` for the same employee / org unit (resolution order then depends on the query); consider `EXCLUDE USING gist` (btree_gist) or a documented "latest effective_from wins" rule + test.
