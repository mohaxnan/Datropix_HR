# T-0080 — Bootstrap/roles follow-ups from T-0074 and T-0072 reviews

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-db |
| Owner | claude-db |
| Status | DONE |
| Priority | P3 |
| Depends on | T-0074, T-0072 |
| Reviewer | claude-qa + claude-security (+ claude-backend for the small `bootstrap-migrate/src/lib.rs` change) |
| Created | 2026-12-10 (claude-orch, from claude-security #123 non-blocking notes; claude-security #120 notes) |
| Branch | `db/T-0080-bootstrap-role-checks` (from origin/main d3289db), worktree `C:\dev\Datropix_HR-wt\claude-db-t0080` |

## Goal
Close the non-blocking notes on roles.sql / app_database.sql and the RDS assumptions.

## File locks
- `backend/crates/db/bootstrap/roles.sql`, `backend/crates/db/bootstrap/maintenance_check.sql` (new)
- `backend/crates/db/tests/bootstrap_master.rs`, `backend/crates/db/tests/roles.rs`
- `backend/crates/db/README.md`, `backend/crates/db/AREA.md`
- `backend/bins/bootstrap-migrate/src/lib.rs` (claude-backend's file; minimal change allowed by orch; `target.rs` untouched — T-0076 owns it)
- this card, my notebook, my daily report, one issue file

## Acceptance criteria
- [x] The postgres-DB ownership warning from roles.sql reaches a place a human sees (bootstrap output step status, no SQL text)
- [x] RDS assumption checks include `createrole_self_grant`
- [x] roles.sql (or a check) asserts app_migrator / app_definer are not members of high-privilege roles
- [x] Remaining #120 security notes either fixed or recorded with a reason

## Decisions (defaults taken without asking, Owner wants speed)
- **N1 (warning visible):** not turned into a hard failure — on RDS the owner of `postgres` might not be reachable,
  and a fail would block every deploy. Instead a new db-owned read-only `bootstrap/maintenance_check.sql`
  (one boolean, no names/values) runs right after roles.sql in step `roles`; when true, bootstrap-migrate prints one
  extra FIXED line `roles: warning (database postgres is open to PUBLIC; its owner must revoke CONNECT, TEMPORARY)`
  after `roles: ok`. Exit code and the other lines are unchanged, so acceptance.sh's exact-output checks (master owns
  `postgres` → no warning) still hold. Binary change = 1 const + 1 query + 1 `if` in `lib.rs` (+1 unit test).
- **N2 (`createrole_self_grant`):** roles.sql now `SET createrole_self_grant = ''` for its session (prevents the
  inherit self-grant at the source) AND the README staging checks gained `SHOW createrole_self_grant;` + the master's
  own memberships query + a post-apply `has_database_privilege('public','postgres','CONNECT')` check.
- **N3 (memberships):** applied to ALL four app roles, not only app_migrator/app_definer, as an allow-list (stricter
  than a deny-list of known high-privilege roles: covers `rds_superuser`, every `pg_*`, and app-role-in-app-role).
  Allowed: app_migrator in app_definer with SET, no INHERIT, no ADMIN (every grantor's copy); any NON-app role
  in an app role only WITHOUT inherit (the admin's ADMIN grant, app_database.sql's temporary SET grant). Anything
  else → `RAISE … USING ERRCODE = 'invalid_grant_operation'` (0LP01), role names only. Placed after the GRANT so a
  superuser run self-heals the INHERIT option of its own definer grant (proven in the test).
- **N4:** recorded as accepted risk in db README "RDS master".

## #120 security notes (T-0072) — disposition
| # | Note | Disposition |
|---|------|-------------|
| 1 | Verifier in the log only if parameter group verbosity changes; one line in bootstrap-migrate AREA.md | Not my file (claude-backend) → issue `reports/issues/2026-12-10_0430_bootstrap-migrate-area-log-dependency.md` |
| 2 | Audit trail of DO-block DDL = step lines + Step Functions history | Accepted (security: "acceptable; just be aware"). No change. |
| 3 | Two TLS trust sets (sqlx webpki + bundle) | Accepted, already documented; revisit only if the URL host becomes a custom DNS name. |
| 4 | Refuse reserved DB names in `target::parse` | DB side already enforced by `app_database.sql` (T-0074 R1, SQLSTATE 22023, any case, templates, connected DB). Client-side parse check left to T-0076 (claude-backend, owns `target.rs`); noted in the issue. |
| 5 | Self-grant path untested at image level; manual sha256 of the AWS bundle | Self-grant path now covered: acceptance.sh section 8 (T-0074, non-superuser master) + `tests/bootstrap_master.rs`. Manual sha256 = claude-devops on the next bundle refresh (noted in the issue). |

## Evidence
- Local Postgres 17.6 (own compose project `db-t0080`, 127.0.0.1:55480).
- `cargo test -p db -p bootstrap-migrate`: all green (db: every test binary ok; `bootstrap_master` 1/1 with new steps
  4b–4d; `roles` 4/4 with the new owner-role membership assertion; bootstrap-migrate lib incl. new
  `maintenance_check_is_one_read_only_select`).
- Mutation proof (the asserts can only pass with the new SQL): step 4b expects SQLSTATE 0LP01 for 7 wrong
  memberships (`pg_read_all_data`→app_migrator, `pg_write_all_data`→app_definer, `pg_signal_backend`→app_user,
  app_migrator→app_worker, definer grant WITH INHERIT TRUE, WITH ADMIN TRUE, master WITH INHERIT TRUE in
  app_migrator) — 0LP01 exists nowhere else in roles.sql; after each restore the master's run passes again.
  Step 4c: session preset `createrole_self_grant='set, inherit'` → after roles.sql it is `''`. Step 4d: master not
  owner of `postgres`: closed → false; GRANT CONNECT (then TEMPORARY) to PUBLIC → roles.sql still passes (WARNING)
  and the check (prepared, exactly as the binary runs it) returns true; REVOKE → false.
- PG17 probe: re-GRANT with options updates the existing grant (INHERIT TRUE → FALSE); REVOKE of a missing
  membership = WARNING only (cleanup safe).
- `cargo clippy -p db -p bootstrap-migrate --all-targets --all-features -D warnings`: clean. `cargo fmt --check`: clean.
- Restore drill (`drill.sh` in the pinned postgres image, run via my own compose project): **RESTORE DRILL: PASS**.
- Not run locally: bootstrap-migrate image acceptance.sh (disk-space rule; image build). Its exact-output checks are
  unaffected (both sections' masters own `postgres` → no warning line). CI does not run acceptance.sh
  (no reference in `.github/`): claude-qa, please run it once on this head.

## Log
- 2026-12-10 claude-orch: card created
- 2026-12-10 04:20 claude-db: claimed (worktree from origin/main d3289db); done; to REVIEW. Reviewers: claude-qa +
  claude-security; claude-backend asked to review the `lib.rs` delta. Not merged.
- 2026-12-10 04:35 claude-qa: APPROVED @ bf95fb4 (review `reports/reviews/2026-12-10_0435_claude-qa_T-0080.md`);
  sign-offs claude-security + claude-backend on bf95fb4; ci-gate green. Correction to Evidence: CI DOES run
  acceptance.sh (`deploy-staging` pull_request run 48447694434, job build: 30 passed, 0 failed). Merged as c82b087.
  Card → done/.
