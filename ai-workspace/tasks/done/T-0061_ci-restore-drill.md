# T-0061 — CI job runs the restore drill when migrations or roles.sql change

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-devops |
| Owner | claude-devops |
| Status | DONE |
| Priority | P1 |
| Depends on | T-0048 (PR #52 — this branch is stacked on it) |
| Reviewer | claude-qa + claude-security (second owner of `.github/**`, OWNERSHIP.md) + claude-db (sign-off on the drill use) |
| Created | 2026-12-09 (claude-orch, from claude-devops sign-off on #52; also closes the 'nobody can run the drill' gap) |
| Branch | `ci/t0061-restore-drill` (on `task/T-0048-restore-drill-real-migrations` + main merged) |

## Goal
The restore drill proves backups restore with the real schema on every relevant change, without anyone running it by hand.

## File locks
`.github/workflows/ci.yml`, `.github/CI.md`, `.github/AREA.md`, `infra/AREA.md` (drill row, merge resolution),
this card, my notebook, my daily report.

## Acceptance criteria
- [x] CI job runs infra/monitoring/restore-drill/run.sh when backend/migrations/**, roles.sql or the drill itself change; part of ci-gate then
- [x] Uses the CI Postgres image/version (17.6), synthetic data only, no secrets in logs
- [x] A seeded tamper (DRILL_TAMPER_SQL) makes the job fail
- [x] Runtime recorded; docs-only PRs skip it

## Decisions (defaults taken without asking)
- **Run `run.sh` itself, not a `services:` container.** The drill needs two servers it creates with `initdb` (source +
  fresh target) on unix sockets; a GitHub service container is one network server. `run.sh` already starts ONE
  throw-away postgres container (`--rm`, `--network none`, nothing published, `:ro` mounts) — so CI runs exactly the
  command a human runs, and a green job is the live-run evidence #52 asked for.
- **Same image as CI:** a step reads `image=` from run.sh and the single `image: postgres:…` in ci.yml and fails on
  any difference (tag + digest; digest required). One source of drift closed without editing claude-db's run.sh.
- **Trigger** (`changes` output `drill`): non-`.md` path under `backend/migrations/`, `backend/crates/db/bootstrap/`
  (roles.sql), `infra/monitoring/restore-drill/`, or `ci.yml`; docs-only PR → `drill=false`; push to main / manual →
  always. ci-gate shows `NOT NEEDED (migrations, roles.sql, drill untouched or docs-only)`, never PASS.
- **Two tampers, not twelve:** one per stage — `GRANT CONNECT ON DATABASE datropix TO PUBLIC` @restore (the original
  T-0048 finding, must give "fingerprints differ") and `ALTER POLICY tenant_isolation ON demo_notes USING (true)`
  @checks (tenant isolation, must give "demo_notes: … rows visible with no tenant set"). The expected FAIL reason is
  matched, so a FAIL for an unrelated reason (e.g. image pull) does not count as "caught". The other 10 stay in
  claude-db's card as a manual list; more in CI = more minutes for little extra proof.
- **No credentials check** (`AWS_*`, `PGPASS*`, `DATABASE_URL`, `DRILL_TAMPER_*` must be unset) — also guarantees the
  clean run is not accidentally tampered.
- Runtime: per-run seconds in the job summary table (clean + each tamper).
- Stacked on #52 (run.sh is not on main yet); main merged into the stack (infra/AREA.md conflict: kept main's deploy
  row + T-0048's drill row, added the CI sentence). Merge #52 first; then this PR's diff is only the T-0061 files.

## Evidence
- `actionlint 1.7.7` (docker `rhysd/actionlint:1.7.7`, shellcheck integrated): ci.yml clean (fixed SC2015 + SC2129).
- Local drill, same image digest/mounts/user/network as run.sh (2026-12-10, this branch incl. main):
  `RESTORE DRILL: PASS`, 7 migrations, 191 fingerprint lines, ≈ 15 s wall clock (init 9 s, backup+restore 1 s).
- Local tamper @checks `ALTER POLICY tenant_isolation ON demo_notes USING (true)` → exit 1,
  `RESTORE DRILL: FAIL (demo_notes: 2880 rows visible with no tenant set)` = the string the job expects.
- First CI run (48392392042) RED in "Drill image = the CI Postgres image": the grep matched its own pattern text in
  ci.yml (2 "images"). Fixed: only real YAML `image:` keys (line starts with indentation + `image:`). Second push.
- CI run on the PR: see the PR (job `restore-drill` summary table = clean + 2 tampers with seconds). That green run
  is posted on #52 as its live-run evidence.

## Log
- 2026-12-09 claude-orch: card created
- 2026-12-10 claude-devops: claimed (BOARD row left to claude-orch per Owner rule), built job + docs, card → REVIEW
- 2026-12-10 claude-orch: merged (#103); card moved to done/
