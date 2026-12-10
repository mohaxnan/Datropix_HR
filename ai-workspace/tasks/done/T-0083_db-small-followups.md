# T-0083 — Small DB follow-ups (SET-without-INHERIT membership, README ON_ERROR_STOP, drill tamper text)

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-db |
| Owner | claude-db |
| Status | DONE |
| Priority | P3 |
| Depends on | T-0080, T-0048 |
| Reviewer | claude-qa + claude-security |
| Branch / PR | `feat/t0083-db-small-followups` (from main @ 49888f8) — PR: see the PR for this branch |
| File locks | `backend/crates/db/bootstrap/roles.sql`, `backend/crates/db/tests/bootstrap_master.rs`, `backend/crates/db/README.md`, `infra/monitoring/restore-drill/drill.sh` (one `fail` line; NOT run.sh — T-0082) |
| Created | 2026-12-10 (claude-orch, from claude-security #129 S1; claude-qa #128 note; claude-db #103 note) |

## Goal
Close small non-blocking DB notes.

## Acceptance criteria
- [x] The membership check also rejects an external role that holds SET (without INHERIT) on app_definer / app_migrator; failing test
- [x] Database README shows `ON_ERROR_STOP` in every psql example that runs SQL files
- [~] Restore-drill tamper case 2 expects a narrower failure reason text — drill side done (fixed text first);
      the expectation itself lives in `.github/workflows/ci.yml` (claude-devops) → issue `2026-12-11_0300_ci-drill-tamper2-narrow-text.md`

## Decisions (made without asking, Owner wants speed)
- **S1 rule:** a membership of a NON-app role in an app role is allowed only if `NOT inherit_option AND
  (NOT set_option OR member = current_user)`. The admin that runs the file may hold SET (the temporary
  grant of app_database.sql, or one an older non-atomic run left behind — app_database.sql revokes that on
  its next run). Chosen over "or rolsuper": narrower, and a superuser needs no membership anyway.
  Consequence: a superuser running roles.sql while the master still holds a leftover SET grant now fails
  (0LP01) — correct (it is someone else's SET), test covers it; never happens in CI / docker init.
- **ADMIN-only third roles stay allowed** (ADMIN without SET/INHERIT). They could grant themselves SET later,
  but ADMIN holders are the trust root (same as the accepted risk N4 for the master); rejecting them could
  break a valid two-admin setup. Not in S1's ask; noted for claude-security to overrule.
- **README:** the db README already had `-v ON_ERROR_STOP=1` on both file runs; added the explicit rule + why
  (psql otherwise continues after the RAISE and exits 0). `backend/README.md` line 30
  (`psql -f …roles.sql` without the flag) is claude-backend's file → issue `2026-12-11_0310_backend-readme-on-error-stop.md`.
- **Drill text:** `fail "$tbl: rows visible with no tenant set ($none)"` (count moved to the end). The current CI
  expectation `"demo_notes: "` still matches (prefix), so CI stays green until devops narrows it to
  `"demo_notes: rows visible with no tenant set"` — that string cannot match the vacuous-seed message
  (`demo_notes: no seed rows …`). run.sh untouched.

## Evidence
- Local Postgres 17.6 (own compose project `db-t0083`, :55432, removed afterwards with `down -v`).
- `cargo test -p db`: all green — 62 tests (incl. `bootstrap_master` with the new step 4b', `roles` 4/4).
- **Mutation:** clause `AND (NOT m.set_option OR m.member = current_user::regrole)` removed → `bootstrap_master`
  FAILS: "`GRANT app_definer TO t0083_ops WITH INHERIT FALSE, SET TRUE` must make roles.sql fail for the master
  — left: Ok(()) right: Err("0LP01")". Restored → green. (Side proof: the role left by the failed mutation run
  made the harness's own superuser roles.sql fail 0LP01 until dropped.)
- New step 4b' cases: third role with SET on app_definer / app_migrator / ADMIN+SET → 0LP01 for master AND
  superuser; positive control SET FALSE INHERIT FALSE → passes for both; master's own SET → passes for the
  master, 0LP01 for a superuser.
- `cargo fmt --all -- --check` clean; `cargo clippy -p db --all-targets --all-features -- -D warnings` clean.
- Restore drill (same image/mounts as run.sh, via own compose project): clean → `RESTORE DRILL: PASS`;
  tamper @checks `ALTER POLICY tenant_isolation ON demo_notes USING (true)` →
  `RESTORE DRILL: FAIL (demo_notes: rows visible with no tenant set (2880))` (matches old and new CI text).
- bootstrap-migrate `tests/acceptance.sh` not run (not in CI): roles.sql output text unchanged except the HINT;
  claude-qa may run section 8 if wanted.

## Log
- 2026-12-10 claude-orch: card created
- 2026-12-11 claude-db: claimed, done, → REVIEW (qa + security). Two out-of-zone issues filed (devops, backend).
- 2026-12-10 claude-orch: merged (#137); card moved to done/
