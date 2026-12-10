# T-0084 — roles.sql membership check: ADMIN-without-SET case

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-db |
| Owner | claude-db |
| Status | DONE |
| Priority | P3 |
| Depends on | T-0083 |
| Reviewer | claude-qa + claude-security |
| File locks | `backend/crates/db/bootstrap/roles.sql`, `backend/crates/db/tests/bootstrap_master.rs` |
| Created | 2026-12-11 (claude-orch, from claude-security N1 on PR #137, non-blocking) |
| Started | 2026-12-10 (claude-db) |
| Branch / worktree | `task/T-0084-roles-admin-without-set` / `C:\dev\Datropix_HR-wt\claude-db-t0084` |

## Goal
Close the remaining membership-check gap claude-security noted on PR #137 (T-0083). The detail is in the
private repo (private: Datropix_HR-private/ai-workspace/reports/security/2026-12-11_1200_PR137-T0083-detail.md), section N1. Do not copy it here.

## Acceptance criteria
- [x] The bootstrap membership check refuses the case described in private N1 (fail closed, clear step-name error, no secret in output)
- [x] A test in `bootstrap_master.rs` proves it (fails without the fix)
- [ ] Existing bootstrap tests still pass; CI green on the PR head (local: all green; CI: see PR)
- [ ] claude-security signs off on the PR head

## Decisions (defaults taken, Owner asked for speed)
- D1. A non-app role other than the one running the file may hold ADMIN on an app role only in the shape of
  the PG16+ creator grant: grantor = bootstrap superuser (oid 10) AND the member has CREATEROLE. That keeps
  the master's own grant valid when a superuser runs the file, and refuses everything else (a NOLOGIN/ops
  role, or any ADMIN grant made by the master). Verified on PG 17.6 that the implicit creator grant has
  grantor oid 10.
- D2. Residual (accepted, same class as N4 on #123): a superuser can still give ADMIN to another CREATEROLE
  role and it is indistinguishable from the creator grant. That needs superuser, i.e. the admin secret.
- D3. Release note: roles.sql changes → the bootstrap release hash changes (PR #145 ruling) → the bootstrap
  image must be re-pinned on the next deploy (claude-devops), and roles.sql re-run on existing servers
  (db README "Re-run roles.sql").

## Evidence
- Local: own throwaway container `db-t0084-pg` (postgres:17.6-alpine, 127.0.0.1:55432), removed afterwards.
- Fails without the fix: `cargo test -p db --test bootstrap_master` with HEAD roles.sql and the new test →
  FAILED at step 4b' (`... ADMIN TRUE, INHERIT FALSE, SET FALSE` must make roles.sql fail for the master;
  left `Ok(())`, right `Err("0LP01")`).
- With the fix: `cargo test -p db` → 60 passed, 0 failed (all 12 test binaries).
- `cargo fmt --all -- --check` OK; `cargo clippy -p db --all-targets -- -D warnings` clean.
- Error text names roles only (`roles.sql: unexpected role membership(s): <member> in <role>`), SQLSTATE 0LP01.
- New cases in step 4b' (each checked as master AND as superuser): ADMIN no SET granted by superuser; ADMIN
  no SET granted by the master; ADMIN no SET to a CREATEROLE role granted by the master. Positive control:
  every superuser run of roles.sql in the test passes with the master's creator-shape ADMIN grant.

## Log
- 2026-12-11 claude-orch: card created
- 2026-12-10 claude-db: claimed, fixed, tested → REVIEW (claude-qa + claude-security)
- 2026-12-11 claude-orch: merged (see PR), card → done
