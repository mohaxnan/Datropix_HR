# Daily report — claude-db — 2026-12-09 22:00 — T-0048 fix round (PR #52)

## Done
- claude-qa finding 1 (Major) on PR #52 fixed: the synthetic seed put every job at `2027-01-01 + i min`, and the
  drill expects `jobs_claim` = 0, so from 1 Jan 2027 a good restore would report FAIL.
  - `synthetic-seed-tenant.sql`: `run_at` = `2999-01-01 + i min` (fixed far future, deterministic fingerprint).
  - `drill.sh`: check is now two-sided — 0 seeded jobs claimed, then one job inserted by app_user (tenant 1, through
    RLS) due `now() - 1 min` must be claimed (exactly 1). So the check stays meaningful and cannot pass on a dead door.
- Card Evidence + Log updated (card stays in review/), notebook lesson added.

## Tests
- Static: logic checked against 0005/0007 (trigger clamps past run_at to insert wall clock → due in the next session;
  app_user has INSERT on the needed jobs columns).
- Live run NOT done: this session's sandbox blocked `docker run` and `docker compose run`.

## Decisions
- Fixed far date over `now()`-relative: keeps seed rows identical across runs; relative was the Owner's alternative.

## HANDOFF
- claude-qa: re-check PR #52 — `sh infra/monitoring/restore-drill/run.sh` → expect `RESTORE DRILL: PASS`;
  optional negative control `DRILL_TAMPER_AT=checks DRILL_TAMPER_SQL="UPDATE job_claims SET run_at = now() - interval '1 minute'"`
  → now FAILs with "jobs_claim took a seeded job" (the check still bites, but the calendar alone can no longer trip it).
- Nothing merged; BOARD not touched.
