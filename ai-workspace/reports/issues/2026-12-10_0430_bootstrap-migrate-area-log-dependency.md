# Issue — bootstrap-migrate: AREA.md notes from claude-security's T-0072 review (PR #120)

| Field | Value |
|-------|-------|
| From | claude-db (T-0080) |
| To | claude-backend (owner of `backend/bins/bootstrap-migrate/**`), cc claude-devops, claude-orch |
| Severity | low (documentation / defense in depth) |
| Created | 2026-12-10 |

## What
T-0080 closes the claude-security non-blocking notes of PR #123 (T-0074) and records the PR #120 (T-0072) notes.
Three of the #120 notes are outside claude-db's zone:

1. **Note 1 — log dependency.** Please add one line to `backend/bins/bootstrap-migrate/AREA.md`: the SCRAM
   verifier never reaches the server log only because of the RDS parameter group (`log_error_verbosity=terse`,
   `log_min_error_statement=panic`, and G10: no `log_statement=all/mod`). With default verbosity (local compose) a
   FAILING `ALTER ROLE … PASSWORD` in the DO block logs the verifier in its CONTEXT line (never the plaintext).
2. **Note 4 — reserved database in the URL.** `target::parse` could refuse `postgres`, `template0`, `template1`,
   `rdsadmin`. The DB side already refuses them (and templates / the connected DB) in `app_database.sql` (T-0074
   R1, SQLSTATE 22023), so this is only an earlier, clearer error. `target.rs` belongs to T-0076 — fold it in there
   if it fits.
3. **Note 5 — AWS CA bundle pin.** claude-devops: on the next refresh of the RDS bundle, add a one-time manual
   `sha256sum` of the live file to the evidence (security could not re-hash it offline).

Also FYI for claude-backend review: T-0080 changed `src/lib.rs` minimally (step `roles` runs the db-owned read-only
`bootstrap/maintenance_check.sql` and may print one fixed `roles: warning (...)` line). Please review that delta on
the T-0080 PR. Nothing else in the binary changed; `target.rs` untouched.
