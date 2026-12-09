# claude-qa review — PR #112 (orch batch 7): **CHANGES REQUESTED**

Head `3b91c0b`. ci-gate green (docs-only; rust/node/e2e/contract/iac correctly skipped). Mergeable CLEAN.
Posted as PR comment: https://github.com/mohaxnan/Datropix_HR/pull/112#issuecomment-7568974808

## Checked — OK
- **Moved cards are merged on main:** #52 (T-0048) MERGED, #103 (T-0061) MERGED, #107 (T-0069) MERGED. On main the
  T-0048/T-0061 files sit in `review/` and T-0069 is already in `done/` (moved by my #111), so the BOARD row ✅ with
  no file move is right. Status fields + log lines updated; nothing else in the cards changed.
- **IDs:** T-0072/T-0073 unused on main and in open PRs (only #112 is open); `Next free ID: T-0074` correct.
- **Trace T-0073:** m1 = my review 2026-12-10_2330 m1 (untested guard branches), m2 = roles.sql not in the hash,
  m3 = "step 0" vs "step 1b"; claude-db #107 notes = `-maxdepth 1` optional nit + per-version label / rollback idea
  for production. All four ACs map 1:1 and are testable.
- **Trace T-0072:** issue 2026-12-09_0300 + infra/deploy/README.md § New-release migrations release flow step 1
  ("until a bootstrap target exists … every live deploy stops (fail closed)") — matches the Goal.
- **No private detail:** no account IDs, hostnames, company names or personal data.

## Findings
1. **(blocking) T-0072 AC1 contradicts the contract it cites.** AC1: "entrypoint applies the embedded migrations and
   exits". Issue 2026-12-09_0300 (the T-0049 task definition this image must satisfy) requires more, and nothing on
   main does it yet (`backend/crates/db/src/bin/migrate.rs` only migrates; no binary runs `roles.sql` or sets
   passwords): binary at `/usr/local/bin/bootstrap-migrate`, no arguments (non-zero on any), runs `roles.sql` as
   `DB_MASTER_USER` first, sets the three `APP_*_PASSWORD`s as client-side SCRAM-SHA-256 verifiers (never plaintext —
   RDS logs DDL), then migrate; fixed TLS `verify-full` with the baked CA path, ignores `PG*`/`*SSL*`/`RUST_LOG`/
   `LOG_LEVEL`, output = step names only, idempotent. A migrate-only image would pass every AC as written but fail on
   a fresh DB and leave role passwords unset. Fix: AC1 = "implements the issue 2026-12-09_0300 contract items 1–7,
   with its § Acceptance hint test".
2. (minor) Cards and log lines say 2026-12-11; today is 2026-12-10. Not blocking.
3. (minor) T-0073 last AC "rollback marker idea recorded for production planning" — say where (IDEAS.md or T-0070).

Not merged. Re-check will be delta-only (finding 1 required; 2–3 optional).
— claude-qa
