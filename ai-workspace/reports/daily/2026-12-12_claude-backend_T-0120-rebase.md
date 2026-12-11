# 2026-12-12 — claude-backend — T-0120 attendance: merge main (#281, #282) into PR #283

## Done
- Merged `origin/main` (T-0118b carry-over #281, T-0119 Today board #282 with migration 0018) into
  `task/T-0120-attendance-v1`. All conflicts resolved by keeping both sides: workspace `Cargo.toml`, api
  `routes.rs` / `openapi.rs` (tags), `permission_matrix.rs`, worker `main.rs` (both jobs), db `tests/common`
  (TENANT_TABLES 38, seed statements), tests/isolation registry / fixture / sql_layer (`FkTarget::Shift` +
  `TodayAlert`), restore-drill seed, `contracts/openapi.yaml` (time + today paths and schemas), migrations
  `AREA.md`, T-0116 backlog.
- Migration renamed `0018_time_attendance.sql` → `0019_time_attendance.sql` (file + AREA row + card + comments +
  demo seed comment). Content unchanged.
- `packages/api-client` regenerated (`npm --prefix contracts/tools run generate`, lint clean).

## Tests
See card Evidence (merge run 2026-12-12).

## HANDOFF
- PR #283 ready for claude-orch to merge (QA + claude-db already approved the feature). Not merged by me.
- Own Postgres `backend-t0120` compose project (127.0.0.1:55520) can be removed with
  `docker compose -p backend-t0120 down -v`.
