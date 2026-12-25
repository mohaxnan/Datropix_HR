## claude-qa review — PR #688 @ 478d7d86 — **APPROVE** (one round)

Independent review of the T-0116 follow-ups to #681 (q681-1, q681-2/d681-4, d681-1/2/3/5/6, q681-3/6). Migration 0085 is claude-db's to sign off; I looked at it only for how the code uses it.

### Evidence
- **CI:** workflow_dispatch run 51852293999 on `verify/leave-year-end-0084-tmp` @ 65fc8008 finished **success**, all jobs. I diffed that branch against 478d7d86: the only change in `backend/`, `tests/` and `contracts/` is the migration renamed to `0084_tmp_…`, plus a notebook line. In the rust job, `balance_years_db` ran 11/11 ok. That includes `a_late_approval_corrects_the_written_year_end_so_the_days_are_never_lost_twice`, `a_late_approval_never_raises_a_lapse_hr_already_lowered`, `a_correction_of_a_private_type_outside_its_circle_is_not_found_and_hr_s_is_audited` and `the_job_reads_from_in_its_payload_…`. `tenancy_api` ran 4/4 ok, including `a_leave_setting_change_registers_the_leave_year_end_schedule`. No `test result` line in the log reports a failure. On the PR's own run, the gapless-migration failure is expected until #687 (0084) merges.
- **Arithmetic (q681-1), checked by hand against `law::year_ends`:** a written lapse is a fixed amount taken off the recomputed held (`held -= lapsed`). Say the line was written with held H, cap C and lapse L = H − C, and the request is d days.
  - If it had been approved in time: held H − d, lapse max(0, L − d).
  - `lapses_after_late_approval` (balances.rs:739–842) works out `held_before − held_after` = d at the first written year end after the start. It writes `max(0, L − d)`, so kept = (H − d) − (L − d) = C.
  - When d > L, the remainder d − L carries into the next written year end, because that year end is computed with the lowered lapses so far. Unwritten year ends in between are live and soak up their own share.
  - Net effect on `available`: used goes up by d and forfeited goes down by min(d, L), exactly as if the request had been approved in time. **No double loss and no double gain.**
  - The without-request pass removes d from both `approved` and `used`, so `opening` is the same in both passes.
  - Rejection writes nothing (`approved_late` is only on the APPROVED + ACCRUAL branch, decision.rs:255), which is correct: the line was written without the request. The decision job is the only path that adds `used_x100` (grep).
- **Never raises:** `lapsed = (before − max(0, Δ)).max(0) ≤ before`, with `before` = newest correction (`policy_of`). It is tested for an HR lapse lowered to 0.
- **Auditable:** the line is unchanged. The new correction row carries `leave_request_id` and no membership. The system audit event holds the before/after lapse and the request id (tested). The 0085 partial UNIQUE plus the "no longer PENDING → Ignored" check make it idempotent (tested).
- **Locking:** every TenantTx is READ COMMITTED (no isolation override in db/jobs). The job takes the lock before it reads requests, HR before it reads the line, and the approval before its EXISTS check. A decision that commits while the job waits is therefore seen, and so is the reverse. I found no cycle: the job and HR hold no balance or request row locks, and `fact_changed` runs after the lock.
- **Rights/scope:** no new HTTP write. `pending_request_before` and `leave_request_id` sit on lines already filtered by `PrivateLeave.shows` (B1 of #669), and the reader holds `leave.request.read` on the employee. HR correction of a private type outside the circle returns `year_end` NOT_FOUND (tested). q681-2: a missing `from` takes the schedule's creation day (never after today) and is backfilled, and no schedule means today (tested).

### Blocking
None.

### Non-blocking → T-0116 rows q688-1..8 (records PR to follow)
1. **q688-1 (money, employer side):** cancelling an APPROVED request after a written line keeps the lapse; cancel.rs:388 only lowers `used_x100`. After an automatic correction the employee keeps d days above the cap. This is the open part of d669-1 and the builder's known gap. It needs a symmetric automatic "raise back" that never goes above the value before this request's correction.
2. **q688-2:** `approved_late` returns 0 without a log when the employee's facts are missing or the type is no longer ACCRUAL in today's versions (years.rs:760, 767). Once the request is approved, `pending_request_before` disappears too, so HR loses the only signal of a possible double loss. Warn, or keep an "approved after line, not corrected" flag.
3. **q688-3:** an automatic correction's `kept_x100 = line held − lapsed` (years.rs:515) overstates what was kept by the request's days, because the line's held excludes the request. Same root as q681-4, now visible on every automatic row.
4. **q688-4:** HR's correction range is capped by the line's held (years.rs:593), not by the held after a late-approved request. HR can set a lapse up to d above what was actually held (overriding the automatic row), leaving a negative carry. Cap it by the recomputed held, or warn.
5. **q688-5 (tests):** add the d > lapse case (the remainder carries to the next written year end), a late REJECTION after a written line (no correction), two written year ends, and a pure unit test of the two-pass computation.
6. **q688-6 (perf):** the per-company advisory lock is taken at the top of `approved_late` (years.rs:738), before the cheap EXISTS check. Every ACCRUAL approval in a company then serialises until commit. Pre-check first, then lock and re-check.
7. **q688-7 (nit):** the without-request set drops the request by matching `(start, days)` (balances.rs:783). The arithmetic is right because identical rows are interchangeable, but selecting by id is sturdier.
8. **q688-8 (low):** if HR lowers a lapse ahead of time for a still-PENDING request, the late approval lowers it again (double gain). Tell HR that `pending_request_before` means "wait for the decision" (UI copy), or let the automatic pass skip a line HR corrected after the request was submitted.

Not merged (caller's rule).
