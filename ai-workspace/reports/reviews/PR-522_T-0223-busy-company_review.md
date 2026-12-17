# Review — PR #522 (T-0223 follow-up: a busy company is not refused; short-absence print words)

- Reviewer: claude-qa (did not write it) · 2026-12-17 · head b539b65a · fast lane (PROTOCOL §7)
- Verdict: **APPROVE**, merged locally with --no-ff (noreply identity).

## How it was checked
Read as "how could a pay run be locked with old pay". Nothing compiled or run here (low memory: no cargo, Docker, builds); PR CI ci-gate
green at b539b65a (rust 13 min, isolation, contract, node) is the test proof.

1. **The 33 actions in `NO_INPUT_ACTIONS`** — each traced to its writer and compared with what the calculation reads
   (`runs.rs::calculate_up_to`, `attendance::report::compute_days`, `leave::payroll`, `loans::payroll`, `discipline::payroll`,
   `people::payroll`):
   - `leave.request.submit`, `loans.loan.request`, `loans.loan.change_request`, `time.correction.submit`, `discipline.violation.record`:
     create PENDING rows plus an approval request; `approvals::requests::submit_in` always opens a step, never decides. The calculation reads
     APPROVED leave and corrections, ACTIVE loans / SCHEDULED installments, APPROVED violations. Pending loan changes are read only by the
     month checklist (`month.rs`), not the pay.
   - `discipline.violation.statement/acknowledge`: rows in `discipline_violation_responses`; the pay reads objections (`discipline_objections`),
     whose actions are not listed.
   - `people.personal.*`: home, emergency, dependants sections; nothing of payroll reads dependants. Nationality and hire date live on
     `employees`, written by actions not in the list.
   - `people.identity_document.*`, `people.position.*`, `people.work_location.*`, `people.org_unit.set_head` (head only, not membership),
     `people.employee_contact.update` (work e-mail/phone), `people.employee.link_user` (`membership_id`), `tenancy.company_profile.update`
     (display names only): no table or column the calculation reads.
   - downloads/exports/templates/`people.personal.view`: write no data.
   - Whole modules in `NO_INPUT` (approvals, custody, files, identity, letters, reports, tasks): unchanged by this PR; custody reaches pay only
     through a discipline violation, which counts.
   - Anything unknown → `Reach::Pay`; unreadable punch rows → `Reach::Pay`.
2. **Punches** — `punch_spans` uses the same `book.resolve(.., false)`, `book.plan(.., ramadan)`, `day_window` and `week_start(from)` as
   `compute_days`, and asks every day so a night shift that ends in the next month is inside the span. Corrections are not punches (their
   decide action counts). Imports: first/last over all valid lines (also duplicates, so wider), `imported = 0` skips. Late punches for a counted
   day fall in that day's window. "Nobody punched" (`attendance_computed_to` is None exactly when `unrecorded` or the month has not begun)
   widens to `local_range(from, end)`, the same range `any_punch` asks.
3. **Window** — one hour of `occurred_at`, fixed by the checker's `now()`; enough for request handlers (idle 30 s / statement 15 s) and
   worker statements; a whole transaction is not bounded → q522-1.
4. **Own rows** — only `payroll.run.*` about this run, which needs the run row lock held by review/lock; the lock path writes no other audit
   row (loans/discipline `confirm_run` and `notify_payslips` do not audit); the review path's approval rows are in an excluded module.
5. **Refusal after three tries** — each try rolls back before returning None; the test shows status CALCULATED and no approval request.
6. **Print words** — `label` replaces the `work_date` words for `short_absence` only; unit test.

## Findings
No blocker. Non-blocking, one line each in T-0116: q522-1 (window vs long transactions), q522-2 (demo punches unaudited), q522-3 (mark
size), q522-4 (lock path / import / night-shift not tested end to end), q522-5 (what was not checked).
