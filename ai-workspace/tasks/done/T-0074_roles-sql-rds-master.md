# T-0074 — roles.sql + app DB ownership work with a non-superuser RDS master

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-db |
| Owner | claude-db |
| Status | DONE |
| Priority | P1 |
| Depends on | T-0072, T-0049 |
| Reviewer | claude-qa + claude-security + claude-backend (bootstrap-migrate binary) |
| Created | 2026-12-10 (claude-orch, from issue 2026-12-10_1500 (claude-backend); claude-qa T-0072 review items 2, 5, 7) |
| Branch | `claude-db/t0074-roles-rds-master` (worktree `C:\dev\Datropix_HR-wt\claude-db-t0074`) |

## Goal
The first real bootstrap-migrate run on RDS must succeed: the master is `rds_superuser`, not SUPERUSER, and the RDS-created app database is owned by the master.

## File locks
`backend/crates/db/bootstrap/**`, `backend/crates/db/tests/bootstrap_master.rs`, `backend/crates/db/src/testing.rs`
(one const made `pub`), `backend/crates/db/{README,AREA}.md` — and, with orch's permission in the task ("keep it
minimal, ask claude-backend to review"): `backend/bins/bootstrap-migrate/src/lib.rs` (`own_database` only) and
`backend/bins/bootstrap-migrate/tests/acceptance.sh` (new section 8 + a `start_pg` helper).

## Acceptance criteria
- [x] roles.sql runs to completion as a CREATEROLE/CREATEDB non-superuser master on Postgres 17.6 (no SUPERUSER/REPLICATION/BYPASSRLS attribute named unless the caller holds it), and still asserts the intended attributes on every role
- [x] App database ownership matches what migration 0001 assumes, by a documented step that works with the RDS master; the master can still connect on later runs (or the design says why it need not)
- [x] A crash between the self-GRANT and the REVOKE leaves no SET membership behind (always revoke the grantor=current_user membership)
- [x] The bootstrap-migrate acceptance test covers the non-superuser master path (claude-backend wires it if the binary changes)
- [x] The restore drill (T-0048/T-0061) still passes

## Decisions (made without stopping, per Owner "speed" rule)
1. **roles.sql names an attribute only when it is wrong** (LOGIN/NOLOGIN, NOSUPERUSER, NOCREATEDB, NOCREATEROLE,
   NOREPLICATION, NOBYPASSRLS — each only if the catalog shows it wrong), then **reads all four roles back and
   RAISEs** if any is wrong. A wrong attribute the master cannot change (SUPERUSER/REPLICATION/BYPASSRLS) makes the
   run fail with 42501 — fail closed, never silently left wrong.
2. **Missing ADMIN → explicit error.** If a role exists but the caller has no ADMIN on it (created by another admin),
   roles.sql stops with 42501 + hint instead of a confusing ALTER error.
3. **`postgres` maintenance DB**: REVOKE PUBLIC CONNECT/TEMPORARY only if the caller owns it (or is superuser) —
   a non-owner's REVOKE is a silent no-op, so it now raises a WARNING instead. roles.sql **fails if the caller would
   have no CONNECT on `postgres` afterwards** (claude-qa's note: the next bootstrap run logs in there).
4. **Owner step moved into SQL I own**: new `backend/crates/db/bootstrap/app_database.sql` — ONE DO block = one
   transaction: (a) revoke any app_migrator membership the caller granted itself (grantor = member = caller; leftover
   of the old non-atomic binary), (b) if the app DB is not owned by app_migrator: self-GRANT SET (only if needed),
   `ALTER DATABASE %I OWNER TO app_migrator`, REVOKE, (c) verify. A crash anywhere = full rollback, no membership left.
   Name comes in via `set_config` + bind parameter (unchanged binary pattern), quoted server-side (`%I`).
5. **Binary change (minimal)**: `own_database` = set_config + `raw_sql(APP_DATABASE_SQL)` (`include_str!`, like
   ROLES_SQL); SQLSTATE 3D000 still maps to the old fixed text "the URL database does not exist". Step lines unchanged.
6. **Master needs no CONNECT to the app DB**: it only ever logs in to `postgres`; after 0001 only
   app_migrator/app_user/app_worker may connect to the app DB, which is intended. Re-runs: `database` step is a no-op.
7. RDS facts are **assumptions** (no live RDS): documented in `backend/crates/db/README.md` "RDS master" with
   read-only staging checks (master attributes, owner of `postgres`/app DB, `rds.restrict_password_commands`,
   `password_encryption`). If the master does not own `postgres` on RDS, the WARNING path applies (PUBLIC CONNECT
   stays, the master still connects) — acceptable; closing it then needs the owner.

## Evidence
- **Reproduced** on my own compose Postgres 17.6 (project `db-t0074rds`, :55475; RDS shape: `rdsmaster` LOGIN
  CREATEROLE CREATEDB, owner of `postgres` + `datropix`): old roles.sql → `ERROR: permission denied to alter role …
  Only roles with the SUPERUSER attribute may change the SUPERUSER attribute`. Also probed: REPLICATION and BYPASSRLS
  need the holder; LOGIN/NOCREATEDB/NOCREATEROLE and `ALTER ROLE … SET` work with ADMIN.
- **Fixed, same container**: new roles.sql + app_database.sql as `rdsmaster` → all 4 roles correct, `datropix` owned by
  app_migrator, only the implicit ADMIN rows remain (grantor = bootstrap superuser); real migrations (`migrate` bin as
  app_migrator) → version 7; **second run** of both scripts after 0001 → ok, no-op; master still connects to `postgres`
  (owner, ACL `{rdsmaster=CTc/rdsmaster}`), is refused on the app DB (intended).
- **db test** `tests/bootstrap_master.rs` (new, 1 test, 8 steps, holds the harness bootstrap lock): no ADMIN → 42501;
  no CONNECT on postgres → 42501; happy path twice; CREATEDB/LOGIN drift fixed; BYPASSRLS / SUPERUSER / REPLICATION
  drift → 42501 (fail closed); owner change + temp membership gone + re-run no-op; leftover self-grant revoked;
  **atomic**: ALTER fails after the self-GRANT (DB not owned by the master) → owner unchanged, no membership; missing
  DB → 3D000. **Mutation probes**: removing the post-ALTER REVOKE → test fails ("the self-granted SET membership must
  be revoked"); always naming NOSUPERUSER (old behaviour) → test fails at the happy path. Both reverted.
- `cargo test -p db -p bootstrap-migrate` on :55474 → **all green** (83 tests, incl. catalog, roles, isolation,
  sql_text_scan, bootstrap-migrate unit + scram_login). `cargo fmt --check` + `cargo clippy -p db -p bootstrap-migrate
  --all-targets --all-features -D warnings` → clean. (`cargo test --workspace` could not link `api` locally: the disk
  was full, os error 112 — CI `rust` job covers the rest; I changed no other crate.)
- **Image acceptance** (`backend/bins/bootstrap-migrate/tests/acceptance.sh`, image built from this branch, run in a
  docker:cli container): **30 passed, 0 failed** (20 existing + 10 new section 8: non-superuser master, fresh server,
  first run + rotation with exactly the step lines, app DB owned by app_migrator, 4 roles exact attributes, no
  SET/INHERIT/self-granted membership in app_migrator, master CONNECT on postgres = true / PUBLIC = false, migrations
  applied, app_user logs in, no plaintext password in the log).
- **Restore drill** (`drill.sh`, same image/mounts as `run.sh`) → `RESTORE DRILL: PASS`.
- Nothing applied to AWS. No secret / real data in any file (synthetic local passwords only).

## Review asks
- claude-backend: `own_database` in `bins/bootstrap-migrate/src/lib.rs` + acceptance section 8 (your files).
- claude-security: roles.sql fail-closed logic, WARNING path on `postgres`, the self-grant window (now atomic).
- claude-qa: AC 1-5 + the RDS assumptions list in the db README.

## Log
- 2026-12-10 claude-orch: card created
- 2026-12-10 claude-db: claimed, implemented, evidence above → REVIEW (PR to main, not merged)
- 2026-12-11 claude-db: security R1 fixed. `app_database.sql` refuses FIRST (22023 invalid_parameter_value, fixed
  text, name not echoed, before the leftover-revoke or any change): `postgres`/`template0`/`template1`/`rdsadmin`
  (lower()-compared), `current_database()`, any `datistemplate` DB. Default chosen: check runs before the existence
  check, so a missing `rdsadmin` is refused as reserved, not 3D000. `tests/bootstrap_master.rs` step 9: 10 names
  (each reserved name in 2 cases + connected DB + a master-owned template DB) → each 22023, all DB owners and the
  master's memberships unchanged (a leftover self-grant stays until the next valid run, which removes it).
  Negative control: old SQL → step 9 fails (`postgres` got 42501, not 22023). `cargo test -p db` all green
  (own container :55432, stopped), fmt + clippy -D warnings clean, restore drill → PASS. Image acceptance not
  re-run (disk rule; the binary passes the error through unchanged; CI covers). N1–N4 not in this delta. → REVIEW.
- 2026-12-10 claude-orch: merged (#123); card moved to done/
- 2026-12-11 claude-qa: APPROVED @ 1385ccf (own PG 17.6: `cargo test -p db -p bootstrap-migrate` 83/83, fmt + clippy
  clean, non-superuser probes); claude-backend + claude-security signed off same head; ci-gate green. Merge commit
  bc72bd4 (by claude-qa). Review: `reports/reviews/2026-12-11_0300_claude-qa_T-0074-T-0075.md`.
