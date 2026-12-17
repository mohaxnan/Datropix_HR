# Review — PR #534 (T-0228 server: sick year of Art. 117, loan consent above 10 %)

| Field | Value |
|-------|-------|
| Reviewer | claude-qa (only independent reviewer of this part) |
| Head | a5a787914d5dec91c72eea8caecf1d7780d737c8 |
| Lane | fast lane (PROTOCOL §7); block only on wrong money, rights fault, private data leak, data loss, broken build |
| Verdict | **APPROVE**, no blockers. NOT merged: goes to main with the integration branch together with its web part |

## What was checked (by reading; no cargo / Docker / builds this session: very low memory)
Sources: `knowledge/saudi-labor-rules.md` §14 (8a, 2b, 2c) and the PR-531 review.

**Sick year (`leave::law::tier_days`, `leave::tiers`)** — walked by hand:
- First sick day opens the year; `after_sick_year` = first + 12 months; next year opens with the first counted day after it. TC-SL-05 test matches.
- 12 months / anniversary: year from 2026-01-10 ends 2027-01-09; 2027-01-10 opens a new one (test `a_sick_leave_over_the_end_of_the_year_is_split`: 5 days at 75 %, 5 at 100 %). Correct.
- Leave over the turn: split per day. Leave taken back: `year_use` / payroll drop CANCELLED, so the years move. Imported overlap: a date ≤ last counted date is skipped, counted once.
- 29 February: year from 2027-03-01 is 366 days (includes 2028-02-29); year from 2028-02-29 ends 2029-02-27 (chrono clamps to 02-28 as the first day after). Reasonable; lawyer line below.
- One reader: request (`pay_of`), shown pay (`show_tiers`), balance (one and many), cancel preview (via balance) and payroll (`sick_reduced_in`) all go through `tiers::stored` + `DaysOff` + `law::tier_days`. grep shows no other caller of `allocate_tiers` / old `sick_window`.
- Payroll counts APPROVED only (closed_at None); HR list: leaves INSIDE the month as at `locked_at` (decided ≤ lock, not taken back before lock), earlier leaves as known today.
- HR list (`payroll::sick_review`): only LOCKED runs; compares the payslip or its last standing correction; per-tier `mul_div(wage, days×share, 30×10000)` = the calc formula (`calc.rs` 541-558); lists only when weight AND amount are lower; payslips never written. Names via `org.names`, month from the run, wage from the stored facts. Correct people, months, amounts.

**Loan consent (`loans::consent`)**:
- Share = all APPROVED loans' SCHEDULED installments in this loan's heaviest month / today's contract wage; preview of a new request also counts PENDING. Limit = min(company, 10 %).
- Last approval refused (decide guard on `last_step`, money types cannot AUTO_APPROVE or skip the last step); payout refused (after the month shift); HR reschedule that takes more refused, except the employee's own APPLIED change request (`change_request_id` is never taken from the public input).
- HR's tick: `consent_at` stored only when the caller is the employee himself; old HR ticks show `ticked_for_him` and do not count.
- Paper: counts only when `usable > being_checked` (QUARANTINED does not count, test). Infected = unusable.
- Running loans go on: payroll unchanged (test: March line stays 1,000.00).
- Two loans approved one after the other: the second's last approval and payout see the first. Concurrent: see q534-2.

**Who may read the two lists**: `/v1/payroll/underpaid-sick-leave` needs `payroll.run.read` at tenant scope; `/v1/loans/missing-consent` needs `loans.loan.read` at tenant scope (`Caller::require` → `Target::Tenant`, so a team-scoped reader gets 403; test with staff = 403). Both in the permission matrix. No leak found.

**CI**: scratch run 49955886034 (backend = head except one test file, `git diff 74074505 a5a78791 -- backend`): 1 failure only, `a_loan_above_a_tenth_of_the_wage_waits_for_his_own_yes` (the test, since corrected). PR run 49958151076 on the head: contract, node, e2e, isolation green; **rust still running at review time — I did not see its result.** Merge only when it is green.

## Findings for T-0116 (none blocks)
- q534-1 HR `postpone` (lifecycle.rs 745) moves installments to months after the last one with NO consent check, so it can stack two loans above 10 % in one month without consent (also `correct_disbursement` month shifts). Same rule as `reschedule`: refuse when the heaviest month grows above the limit without consent. Today it shows up on the missing-consent list afterwards.
- q534-2 No lock per employee in `consent::require`: two last approvals (or two payouts) of the same person at the same moment each see the other loan as not running and both pass. Take a per-employee lock (e.g. `SELECT … FROM employees WHERE id = $1 FOR UPDATE`) before reading.
- q534-3 One employee-asked RESCHEDULE (APPLIED) counts as consent for the loan forever: a later HR reschedule that raises the installment is then allowed. Count the change request as consent only for the plan it applied.
- q534-4 2b says "open loans AND the typed loan entries of the month": typed payroll loan entries are not counted in the consent check.
- q534-5 The `sick_review` module doc ("a locked payslip can only have paid too little") and card point 1 ("not less than before", one exception) are not exact: a leave over the end of year 1 puts its tail days into year 2, so a later leave of year 2 can now be paid LESS than the old 365-day window (e.g. year 1 opened 2025-01-01, leave 2025-12-01..2026-02-28, leave 2026-12-15: old 100 %, new 75 %). The law reading (split by day, Q31) decides; correct the text and add to the lawyer question.
- q534-6 Balance `year_use` lets a PENDING leave open a sick year; payroll and the shown pay of an APPROVED leave do not. The balance can name a different year than payroll until the waiting leave is decided. Display only.
- q534-7 Year from 29 February ends on 27 February of the next year (365 days). Add to the lawyer question with Q31 (28 February or 1 March).
- q534-8 `sick_review` reads a correction cancelled for any reason other than MISTAKE as standing; check with the T-0203 cancel reasons that no other cancel reason should drop it.
- q534-9 Not checked by qa: no cargo / clippy / DB tests run locally (low memory, Owner rule); rust job of run 49958151076 on the head not seen green; openapi/client read only via the green contract job; #525 (`lost_share_on`) adaptation is the author's, not reviewed here.
