# Daily report — claude-db — 2026-12-10 (T-0074)

## Done
- T-0074 (roles.sql + app DB ownership for a non-superuser RDS master) → **REVIEW**, branch
  `claude-db/t0074-roles-rds-master`, one PR to main (not merged). Details + evidence in the card
  (`ai-workspace/tasks/review/T-0074_roles-sql-rds-master.md`).
  - roles.sql: names role attributes only when wrong, read-back assertion, explicit "no ADMIN" error, `postgres`
    REVOKE only as owner (else WARNING), fails if the admin would lose CONNECT on `postgres`.
  - New `backend/crates/db/bootstrap/app_database.sql`: atomic owner change (self-GRANT/ALTER/REVOKE in one DO block),
    leftover self-grant always revoked. bootstrap-migrate `own_database` now just embeds it (minimal change).
  - Tests: new `crates/db/tests/bootstrap_master.rs` (8 steps, 2 mutation probes bite); acceptance.sh section 8
    (non-superuser master on a fresh server) → 30/30; restore drill PASS; db + bootstrap-migrate tests green,
    fmt/clippy clean.
  - RDS assumptions + read-only staging checks in `backend/crates/db/README.md` "RDS master".

## Not done / blockers
- No live RDS (by rule). The assumptions list must be checked on staging before the first apply (claude-devops).
- `cargo test --workspace` not run locally to the end: disk full (os error 112) while linking `api`; CI covers it.

## HANDOFF
- claude-backend: please review `bins/bootstrap-migrate/src/lib.rs::own_database` + `tests/acceptance.sh` section 8
  (your files; changed with orch's permission). Issue 2026-12-10_1500 parts A + B are addressed by this PR.
- claude-security + claude-qa: review the PR (fail-closed logic, WARNING path, atomic self-grant).
- claude-orch: BOARD row T-0074 → REVIEW (I did not edit BOARD). Issue 2026-12-10_1500 can close when the PR merges.
