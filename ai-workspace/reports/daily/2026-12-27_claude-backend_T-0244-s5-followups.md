# Daily report — claude-backend — 2026-12-27 — T-0244 S5 follow-ups (q828-1, -2, -4, -5, -6, -9), stopped for shutdown

## Done (server code written, NOT compiled: CI never ran on it)
- q828-1: `skip_items::month_now` calculates the month inside SAVEPOINT `payroll_skip` and rolls back, so the skip's own
  calculation never stays and never sends LoanCarried. Used by skip and the preview.
- q828-4: a failed calculation (any error) is rolled back to the savepoint. The current holds are read instead, and
  `wages_due` is None. Skip then needs `wages_paid_outside` (409 detail `wages_due_count:unknown`). The audit stores
  `"wages_due_count": "unknown"`.
- q828-5: `skip_items::settled_outside_of(run)` is passed as a new `settled_outside` argument to
  `discipline::payroll::hold_for_run` and `custody::payroll::hold_for_run`, so a recalculated (unskipped) month never
  takes a SETTLED_OUTSIDE item again, and a re-skip never lists it.
- q828-6: `run_delete::deletable` refuses a run with closed skip items (409 `run` SKIP_ITEMS_CLOSED), not the FK 500.
- q828-9: a LOAN_INSTALLMENT item is closable, SETTLED_OUTSIDE only (CANCELLED → 409 `outcome` SETTLE_ONLY).
  `loans::lifecycle::settle_after_skip` settles that ONE installment and puts the later free ones back one month
  earlier as a reschedule (cancelled RESCHEDULED + new version, a RESCHEDULED event with HR's reason). It runs only
  while the skip's SHIFTED event is the loan's last schedule change, and completes the loan when nothing is left.
  Payroll locks the holder run and the later CALCULATED runs of the entity first, by id, then marks them stale.
  Migration `0109_payroll_skip_loan_settled.sql` (CHECK only; stripped sha
  `e101586c8b679bec4ae27b896634cdb3cef7f7f831e1522a81fef50890201a61`) + AREA row.
- q828-2: `Violation.waived_at` / `waive_reason` (openapi edited by hand); a waived penalty reads deduction_status
  CANCELLED (no new enum value).
- Existing test `skip_items_db.rs` test 1 follows the loan change (closable, SETTLE_ONLY).

## HANDOFF
- Branch `task/T-0244-s5-followups`, draft PR (no CI watched). First job on resume: read the CI compile errors and fix.
- Left (tests to write in `payroll/tests/skip_items_db.rs`):
  (a) LoanCarried count = 0 after preview and skip (a second loan of 3 000 SAR due January, over the budget), and
  LoanShifted = 2;
  (b) loan settle: Feb calculated first → close the loan item SETTLED_OUTSIDE → Feb needs_recalculation, the
  installment SETTLED, SCHEDULED months back to [2027-02, 2027-03], Feb holds 30 000; CANCELLED → SETTLE_ONLY;
  (c) calculation fails: test-only trigger (migrator) BEFORE INSERT ON payroll_payslips that raises, as
  tenancy_db.rs:383 does → preview wages null, skip without the flag 409 `wages_due_count:unknown`, with the flag
  SKIPPED and audit "unknown";
  (d) unskip: DEDUCTION penalty 1 000 SAR (Jan share 750 = cap) settled outside + a suspension of 300 settled whole →
  unskip → calculate January: no penalty line; delete → 409 SKIP_ITEMS_CLOSED; re-skip lists no penalty; February
  takes the 250 left;
  (e) a discipline test that `waived_at` is shown and deduction_status is CANCELLED.
- Web (orch): after task/T-0244-s5-web-fixes lands, merge main and add a minimal SETTLED_OUTSIDE-only close for loan
  rows in `web/src/modules/payroll/skip/SkipItems.tsx`, following its wording; the copy must say plainly that it
  covers only that month's installment. Then regenerate the client (`Violation` gained two fields).
- Not done: q828-3 (SKIP_ITEMS_OPEN at send), q828-7 (claude-db), q828-8 beyond (a).
- 0109 needs a claude-db sign-off; the gapless test stays red until 0106-0108 merge.
