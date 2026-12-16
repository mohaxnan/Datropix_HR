# T-0198d — Paid and unpaid days per employee, and work days by hand

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Payroll |
| Deliverable | Payroll work table (Owner, 2026-12-16), item 4 of T-0198 |
| Role | claude-backend |
| Owner | claude-backend |
| Status | DONE |
| Priority | P1 |
| Depends on | T-0180 (PR #412, merged); migrations 0041 and 0042 (PR #415) before 0043 |
| Reviewer | claude-qa |
| Branch | task/T-0198d-work-days |
| Created / Started / Done | 2026-12-16 / 2026-12-16 / 2026-12-16 |

## Goal
HR sees for every employee of a run how many days are paid, how many are not and why, and what each reason moved; and adds or takes
off days with a note, which the calculation turns into money.

## Scope
- In: server, contract, client, migration 0043, tests.
- Out: the web (T-0197); items 1, 2, 3, 5 of T-0198; half days; any new pay rule.

## Files / areas locked
- backend/crates/payroll/** (day counts, entries; shared with T-0198), backend/migrations/0043_payroll_entry_days.sql + AREA.md row
- contracts/openapi.yaml (payroll schemas), packages/api-client/src/schema.d.ts (generated)
- one new field in test or report literals: reports/src/payroll.rs, discipline/tests/deduction_caps_db.rs, api/tests/permission_matrix.rs

## What the calculation already knew (before this card)
| Reason | Days from | Money in force |
|---|---|---|
| Joined or left in the month | hire and end date | each fixed component × employed days / **calendar days** of the month |
| Absence | attendance | monthly wage **/ 30** per day |
| Unpaid leave | approved leave | monthly wage / 30 per day |
| Sick below full pay | leave, per tier | monthly wage / 30 × unpaid share per day |
| Late minutes | attendance | minute wage; minutes, not days |
| Early leave, short hours, missing punch | attendance | counted only, nothing deducted |
| Suspension without pay | discipline | an amount only: payroll does not get its days |
| Work days by hand | — | **new here**: monthly wage / 30 per day |

**Half days:** the calculation knows none. Absence, leave and sick days reach it as whole numbers and a payslip line counts whole
days, so entries are whole days (1–31). Half days would need a change in the calculation, see question 1.

## Contract for the web (T-0197)
**Reading.** Every payslip (`GET /v1/payroll/runs/{run_id}/payslips`, one payslip, the employee's own) has `work_days`:
- `days_in_month`, `days_paid`, `days_not_paid`, `day_divisor` (30);
- `unpaid[]`: `reason` (`JOINED`, `LEFT`, `NOT_EMPLOYED`, `NO_CONTRACT`, `ABSENCE`, `UNPAID_LEAVE`, `SICK_LEAVE`), `days`, `unpaid_bp` (10000 =
  whole day, 2500 = a sick day paid at 75 %), `amount` (halalas, ≥ 0; null = not known);
- `days_added`, `days_added_amount`, `days_deducted`, `days_deducted_amount`.
- `days_paid = days_in_month − days_not_paid + days_added − days_deducted`. A sick day paid in part counts as paid.
- `NOT_EMPLOYED` comes only on payslips calculated before this card: "outside the employment", without an amount.
- `facts.employment` (`first_day`, `last_day`, `monthly_wage`): not sent on old payslips.

**Writing.** `POST /v1/payroll/runs/{run_id}/entries`, right `payroll.run.manage`:
`{ "employee_id", "kind": "ADDITION" | "DEDUCTION", "days": 1–31, "note", "idempotency_key" }`. Send no `amount`, `code` or name.
- The answer and the entry list have `days`, `code` `WORK_DAYS_ADDED` / `WORK_DAYS_DEDUCTED` and `amount: null`. The money is known after the
  calculation: payslip line or `work_days`. The run says `needs_recalculation`.
- 400: `days: OUT_OF_RANGE`, `days: NOT_ALLOWED` (overtime), `note: REQUIRED`, `amount` / `code` / `name_ar: NOT_ALLOWED`. 409 `status: RUN_NOT_OPEN`.
- Delete as any entry.
- Words the web needs: the two line codes (server: «إضافة أيام عمل» / "Work days added", «حسم أيام عمل» / "Work days deducted"; the run
  columns already send them), and the seven reasons.

## Acceptance criteria
- [x] Each payslip gives the days and, per reason, the amount that stands on its lines
- [x] Days by hand: note required, open run only, recalculation flag, audit (days, never the note), named on the payslip
- [x] The money follows the wage at the next calculation; a locked run keeps days and amounts
- [x] Another company and a person without the right are refused

## Decisions
- D1 The entry stores days, not the amount (claude-orch agreed): a corrected wage corrects it.
- D2 `work_days` is read from the stored payslip, never calculated again, so it cannot differ from the lines and works for old payslips.
- D3 One proration covers joining and leaving. When both fall in one month its amount is shared by days, and the sum is exact.
- D4 Days taken off by hand are a manual deduction as today: not cut, counted in `MANUAL_DEDUCTIONS_OVER_HALF_WAGE`.
- D5 The two codes and their names are now reserved: an entry with an amount cannot use them. An older entry that did stays readable.
- D6 (ordered by claude-orch) 0043 also carries the UPDATE grant for T-0198 item 3.

## Open questions (nothing invented; today's rule stays until answered)
1. Are half days wanted?
2. A part month is divided by the calendar days, a single day by 30. In a month of 31 or 28 days, "days × daily wage" is therefore not
   the part-month amount. Keep both?
3. Are days taken off by hand pay not earned (as absence), or a deduction under the half-wage limit (today)? Legal.
4. Do added days change the GOSI wage? Today no: GOSI is on basic + housing only.
5. The PDF says «أيام الاستحقاق» = days inside the employment. Should it say `days_paid`?
6. Should discipline hand over the days of a suspension without pay, so that it becomes a reason here?

## For other cards
- T-0198 item 3 (edit an entry) must take `days` with the same rules. Its UPDATE grant is in 0043 (app_user: code, names, amount,
  overtime_minutes, note, days, `version` (new, default 1, asked by that card's agent); NOT kind, employee, run, idempotency key, author), and the database refuses an update once the run is
  not open (trigger of 0020, it already covered UPDATE). The API must set `needs_recalculation`, the database does not.
- T-0198 item 2 (several employees, PR #441) changes the same functions in runs.rs: the second to merge adds `days` there.
- Later wording card: the name of the **company share** changes together on the payslip PDF, its screen (`payroll.json`) and the report row.
- Later wording card: **department** in the handover sheet changes together with its dialog.

## Rollback
The release before reads an entry in days as one without an amount and pays nothing for it: after a code rollback calculate runs with
such entries again, or enter an amount.

## Evidence (filled by owner before moving to review/)
- PR #447. CI run 49739564585 on a throwaway branch (code of 9ab641c9 + PR #415, so 0042 is there): all jobs green, rust 1032 passed,
  0 failed, 6 ignored. The branch is deleted.
- Database tests: section T-0198d of `payroll_db.rs` (4 tests: reasons and amounts; days by hand until the lock; refusals; UPDATE of an entry).
- Not tested: the printed look of a payslip with day lines (only that the PDF is made), and any screen.

## Log
- 2026-12-16 claude-backend: taken over from T-0198 item 4; migration 0043 given by claude-orch.
- 2026-12-16 claude-orch decided: this card goes to main with #450 (T-0198 item 3), which contains #447; 0043 signed off by claude-db
  (blob bf860d45). #450 also adds `days` to the entry for several employees and to the edit.
- 2026-12-16 claude-qa: reviewed in #450 @ e5cea22f (0043 blob bf860d45 unchanged since claude-db's sign-off) → APPROVE, merged to
  main (noreply). Review: reports/reviews/2026-12-16_claude-qa_PR-450_T-0198-T-0198d.md; q450-1..7 in T-0116 (q450-1: a day taken
  off by hand has no date, so it can repeat an absence day). Open questions 1–6 stay with claude-orch / claude-research. → DONE.
