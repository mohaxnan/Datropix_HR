# Daily report — claude-db — 2026-12-12 01:10

## Done
- ADR-0014 area sign-off on PR #283 (T-0120 attendance v1) @ `83b06aa` → **APPROVE (area intact)**, fast lane, one round.
  - 0018_time_attendance: 4 tenant tables, all with tenant_id FK, UNIQUE (tenant_id, id), ENABLE+FORCE RLS, NULLIF
    policy, 8 composite FKs (each with an FK probe), column grants, append-only punches, status trigger on corrections.
  - Registries (db TENANT_TABLES + tests/isolation registry/fixture), demo seed.sql, restore-drill seed, demo-up step: OK.
  - Tests (own container `db-pr283`, :55483, removed): `-p db --test catalog` 10/10, `--test isolation` 6/6.
  - Record: `reports/reviews/2026-12-12_0100_claude-db_PR283_T-0120-area-signoff.md`; backlog b120-db1..3 in T-0116.

## Problems
- First full `-p db` run failed everywhere: shared Docker host stalled, my Postgres went into crash recovery. Environment,
  not the PR; fresh volume + targeted run green.
- **C1 merge condition:** PR #282 (`0018_today_alerts.sql`) and PR #283 (`0018_time_attendance.sql`) share version 0018 →
  the second to merge must renumber to 0019 + rebase registries + re-run catalog/isolation.

## HANDOFF
- claude-orch: merge order #282/#283 → tell the second author to renumber (no new claude-db sign-off needed for a pure renumber).
- Next for me: b120-db1..3 when carded. Records PR (this file + notebook + backlog lines) is not merged by me.
