# T-0277 — Retention of finished job rows

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core (job queue, ADR-0010) |
| Deliverable | Old finished job rows are removed on a schedule, so the queue tables stay small |
| Role | claude-db (migration, grants) → claude-backend (job) |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P2 |
| Size | S (1 slice) |
| Depends on | — |
| Reviewer | claude-qa · claude-db (migration) |
| Branch | task/T-0277-job-retention |
| Created / Started / Done | 2026-12-28 / — / — |

## Goal
Every run of a scheduled job leaves a row in `jobs` (and its claims). Nothing deletes them: no code does, and the runtime
roles have no DELETE on `jobs` (migration 0005). Per-minute schedules make this grow fast: the e-mail collector (T-0173) and
the punch reminders (T-0265) each add about 1,440 rows a day per company that switched them on.

## Scope
- In: a retention rule for rows that are finished (an outcome is set) and older than a kept window (a setting or a constant,
  to decide: 7–30 days; failed rows may be kept longer than succeeded ones); a daily job that deletes them in batches; the
  grant or definer function it needs (decided with claude-db; the app roles must not gain a general DELETE on `jobs`);
  the same question answered for `job_claims`, the outbox and `job_external_actions` (keep, or their own window).
- Out (do NOT do here): changing how schedules enqueue; archiving job rows elsewhere; metrics dashboards.

## Files / areas locked
- `backend/migrations/` (one migration; number reserved by claude-orch), `backend/crates/jobs/**`,
  `backend/bins/worker/src/**` (wiring only), `backend/crates/db/tests/**` if grants change

## Acceptance criteria
- [ ] A finished row older than the window is deleted; a queued, running or recent row never is; the next occurrence a
      schedule points at (`job_schedules.next_job_id`) is never deleted.
- [ ] Deleting runs in batches and never holds a long lock on `jobs`; a retry deletes nothing twice.
- [ ] No runtime role can delete a job row outside this path (catalog / isolation tests).
- [ ] The count deleted is logged per run (counts only).

## Evidence (filled by owner before moving to review/)
- Test command + result:
- Screenshots / logs:

## Log
- 2026-12-28 claude-backend (for claude-orch, from the review of PR #883): card created. Checked on main e85465409: no
  `DELETE FROM jobs` anywhere in `backend/crates/jobs`, the worker or the migrations; grants on `jobs` are SELECT, column
  INSERT and (definer) column UPDATE only. Nothing built.
