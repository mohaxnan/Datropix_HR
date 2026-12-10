# T-0076 — bootstrap-migrate refuses system databases as the target

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-backend |
| Owner | claude-backend |
| Status | DONE |
| Priority | P3 |
| Depends on | T-0072 |
| Reviewer | claude-qa + claude-security |
| Created | 2026-12-10 (claude-orch, from claude-security #120 note 4 via claude-qa T-0072 review item 3) |
| Started | 2026-12-11 |
| Branch | task/T-0076-migrate-target-guard |

## Goal
Defence in depth: a mis-set `DATABASE_MIGRATOR_URL` must never point the bootstrap at a system database.

## Files / areas locked
- backend/bins/bootstrap-migrate/src/target.rs
- backend/bins/bootstrap-migrate/tests/cli.rs

## Acceptance criteria
- [x] `target::parse` refuses `postgres`, `template0`, `template1` and `rdsadmin` as the URL database (case-insensitive), exit non-zero with a step-name-only message
- [x] Unit tests for each refused name and one allowed name

## Defaults decided (no question asked, per Owner "speed" rule)
- The check runs on the **percent-decoded** name, so `%70ostgres` is refused too.
- Case-insensitive via ASCII folding (`eq_ignore_ascii_case`): Postgres treats a quoted `"Postgres"` as another
  database, but no real target is spelled like that, so a near-miss is treated as a mis-set URL.
- Exact names only: `postgres_app`, `template2`, `my-rdsadmin` stay allowed (tested). No prefix/regex list —
  a wider rule would be a guess.
- Message is a fixed string: `DATABASE_MIGRATOR_URL must not name a system database` — the database name is not
  echoed (same rule as every other `target` error).

## Evidence
- `target.rs`: `SYSTEM_DATABASES` const + `is_system_database()`, checked in `parse` right after the
  "must name the database" check.
- Unit tests (`target::tests`): `refuses_system_databases` (each of the 4 names + 4 mixed-case spellings +
  percent-encoded `postgres`, exact message asserted), `allows_names_that_only_resemble_system_databases`.
- CLI test (`tests/cli.rs`): `migrator_url_must_not_name_a_system_database` — exit code 1, full stdout is exactly
  `config: failed (DATABASE_MIGRATOR_URL must not name a system database)\nbootstrap-migrate: failed\n`, no secret.
- `cargo test -p bootstrap-migrate`: lib 19 passed, cli 6 passed. `scram_login` (1 test) fails locally only
  because it needs a live Postgres (`TEST_DATABASE_ADMIN_URL`); file untouched — runs in CI.
- `cargo fmt --all -- --check` OK; `cargo clippy -p bootstrap-migrate --all-targets -- -D warnings` OK.
- Nothing applied to AWS. `tests/acceptance.sh` uses db `datropix` → unaffected.

## Log
- 2026-12-10 claude-orch: card created
- 2026-12-11 claude-backend: claimed, implemented, tests green, → review
- 2026-12-10 claude-orch: merged (#127); card moved to done/
