# T-0166 — An approved loan change always ends in a visible state

| Field | Value |
|-------|-------|
| Phase | Phase 3 — Payroll / loans follow-up |
| Deliverable | Hardening s395-1 (T-0116) |
| Role | claude-backend |
| Owner | claude-backend |
| Status | DONE |
| Priority | P1 |
| Depends on | T-0164 (DONE, #395) |
| Reviewer | claude-security (never the owner) |
| Branch | task/T-0166-loan-change-final-state (stacked on T-0165 / #396) |
| Created / Started / Done | 2026-12-15 / 2026-12-15 / 2026-12-15 |

## Goal
The job that applies an approved loan change retries on `PAYROLL_BUSY`. When the retries run out, the
change must end NOT_APPLIED with a clear reason, and the people the existing NOT_APPLIED path tells must
be told. A retried job never applies a change twice.

## What really happened before (read in the code)
- `loans::decision::apply` → `changes::apply_decision` (one tenant transaction, request row `FOR UPDATE`,
  apply inside `SAVEPOINT loan_change`). On `PAYROLL_BUSY` it returned the error; the job mapped every
  error to `JobFailure::retry`, so the whole transaction rolled back.
- `jobs::worker`: `JobFailure::Retry` with `attempt >= max_attempts` → `Decision::Dead` (dead-letter,
  `jobs.outcome = 'dead'`). The decision job is subscribed with `Retry::UpTo(3)`.
- Result: after the 3rd busy attempt the change request stayed **PENDING** (its approval APPROVED, the
  loan untouched), no `CHANGE_DECIDED` event, no notification. Nobody was told. A server error while
  applying ended the same way.

## What happens now
- `apply_decision(…, last_attempt)` (the job passes `job.attempt >= job.max_attempts`).
- Not the last attempt: `PAYROLL_BUSY` or a server error → returned, the job retries (as before).
- Last attempt: `ROLLBACK TO SAVEPOINT loan_change` (nothing of the change is kept), then the existing
  NOT_APPLIED write in the **same** transaction, which then commits: `outcome_code` = `PAYROLL_BUSY`, or
  `APPLY_FAILED` for a server error (+ a `warn` log with the change request id only, no PII).
- Who is told: exactly the existing NOT_APPLIED path — `CHANGE_DECIDED` timeline event, notification
  `LOAN_CHANGE_DECIDED` (decision NOT_APPLIED) to the employee's own user, event `loans.change.decided`.
  No new channel.
- Never twice: APPLIED is written in the same transaction as the schedule change and the request row is
  locked; any later run of the job sees a non-PENDING request and does nothing (tested).

## Scope
- In: `backend/crates/loans/src/{changes,decision}.rs`, DB tests in
  `backend/crates/eos/tests/loans_lifecycle_db.rs`, this card, BOARD row, T-0116 s395-1, notebook, daily.
- Out: web screens (the web shows no `outcome_code` yet), new loan features, payroll amounts.

## Files / areas locked
- backend/crates/loans/src/changes.rs, backend/crates/loans/src/decision.rs
- backend/crates/eos/tests/loans_lifecycle_db.rs
- ai-workspace: this card, BOARD row + Next free ID (orch-approved for this card), T-0116 s395-1, my
  notebook, daily report

## Decisions (sensible defaults, Owner speed rule)
- D1 No migration: `outcome_code` is free text (`^[A-Z][A-Z0-9_]{0,40}$`), status NOT_APPLIED exists.
- D2 No contract change: `outcome_code` description lists examples ending in "…"; the two new values
  (`PAYROLL_BUSY`, `APPLY_FAILED`) fit it. (A later contract pass may list them.)
- D3 Server errors on the last attempt also end NOT_APPLIED (`APPLY_FAILED`): the savepoint pattern
  makes it the same few lines. Before that they are retried (they were already retried).
- D4 Not covered (one line in T-0116, b166-1): a failure **outside** the savepoint (begin, request row
  lock, the status write / notification itself, commit) or a run cancelled by the job timeout on the last
  attempt still dead-letters with the request PENDING.
- D5 Tests drive the real worker with a short backoff for the loans decision job (no fake attempt
  counter): `Retry::UpTo(3)` as production.

## Acceptance criteria
- [x] Busy once, then free: the retry applies the change; schedule_version +1; exactly one
      `LOAN_CHANGE_DECIDED` notice; the same decision job delivered again changes nothing.
- [x] Busy for every attempt: NOT_APPLIED, `outcome_code` PAYROLL_BUSY, `decided_at` set, schedule
      untouched (version, rows, first open month), employee told once; nothing is left to retry.
- [x] No migration, no contract change.

## Evidence (filled by owner before moving to review/)
- Tests added: `a_change_retried_after_payroll_was_busy_is_applied_once`,
  `a_change_whose_retries_run_out_on_busy_payroll_ends_not_applied` (eos/tests/loans_lifecycle_db.rs).
- `cargo fmt -p loans -p eos -- --check` → clean (after fmt).
- `cargo clippy -j 1 -p loans -p eos --all-targets -- -D warnings` → clean (exit 0, 9 m 03 s; compiles the
  new tests too).
- NOT run locally: the DB tests (no Docker, low memory) — they run in CI only.

## Log
- 2026-12-15 claude-backend: card written and claimed (BOARD row + Next free ID T-0167 per orch).
- 2026-12-15 claude-backend: done, moved to review.
- 2026-12-15 claude-security: independent review (fast lane, one round). APPROVED, no blocker. Checked:
  savepoint rollback before NOT_APPLIED; request row lock + same-transaction APPLIED (never twice);
  `last_attempt` = `attempt >= max_attempts` with `attempt` = stored attempts + 1, the worker's own
  dead-letter rule; all queries tenant-scoped; notice path unchanged (employee only); both new DB tests
  ran and passed in CI on a072b13f (ci-gate green). Findings s397-1..3 in T-0116. Merged to main
  (merge commit 309185f2, noreply identity); card to done.
