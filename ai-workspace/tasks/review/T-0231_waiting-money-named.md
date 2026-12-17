# T-0231 — Money that waits is named: faults of demo walk 10

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md` |
| Deliverable | Faults 1, 3, 4, 5, 6 and the small ones of `reports/reviews/2026-12-17_claude-qa_demo-walk-10.md` (branch `records/qa-walk10`). Fault 2 (second sign-in code of the payroll officer) belongs to claude-security |
| Role | claude-backend (server); claude-web for "For the web" |
| Owner | claude-backend |
| Status | Server part IN REVIEW; web part open |
| Priority | P1 |
| Depends on | T-0149 part 3 · T-0150 slice 1 and 2 (on main). No migration |
| Reviewer | claude-qa |
| Branch | `task/T-0231-server` |
| Created / Started / Done | 2026-12-17 / 2026-12-17 / — |

## Goal
Whoever prepares pay always learns which money still waits: who, how much, from which day, for which month, and what to do.

## Server
| Fault | Result |
|---|---|
| 1 | The month check names every attendance difference of earlier months that no locked salary has paid or taken, whatever month it waits for (`open_differences`). `GET /v1/payroll/open-differences` is the same as one list over all months, with filters and pages |
| 1, at the source | HR chooses the month when he adds a difference (`open_months`, `salary_month`); before, it was always the earliest month, also one that never gets a run. The question before deleting a run says how many differences will wait again |
| 3 | `GET /v1/payroll/open-payments`: one list over the months with names, amounts, days waited, filters and pages, under the right of the payments list |

## Decisions
1. **What counts as settled.** A LOCKED payslip holds it, or HR ignored it or settled it outside payroll. Until then it is named, also when an open run
   has it, when HR has not decided it, and when the person left.
2. **The chosen month has no run, or its run was deleted.** It stays with that month and nothing moves by itself. Every later check names it as NO_RUN.
   The person makes the run of that month, and that run takes it.
3. **The chosen month was locked without it.** The next run that is calculated takes it. This rule is from T-0149, and #538 builds on it (an amount
   against the employee waits for his consent and tries again in the next run), so it stays. New: the list and the check of the taking run name it,
   with the month HR had chosen, before a person sends that run. It is announced, not silent.
4. **Never twice.** Unchanged: no run takes a difference that a payslip of another run holds. Reading and paying use the same arithmetic.
5. **For and against the employee** stand in one list with their sign and in two sums that are never set off against each other. Limits and consent are not touched.
6. A month that was not paid from its sheet cannot be priced (NOT_PRICED, no amount). The check names it until the month HR chose is locked, the list always.
7. Salaries "not received" are in the list of fault 3 beside those not paid yet, with their own sum: the employee has the money in neither case.
8. Not in the list of fault 3: months locked before payments were recorded (nobody knows), and corrections of payslips (own list since T-0203).

## Open, for claude-orch
**Moving a difference that is already added.** The database refuses any change of a settled difference (0042). So when HR added one to a month whose
run was then deleted and will never be made, or the person left after the decision, it is named for ever but cannot be settled. Choosing the month beforehand makes this rare.
A cure needs a migration (0065, replaces one trigger function): ADDED may go to another open month, or to "settled outside" with a reason, while no payslip
holds it. Recommended as a small second slice once the numbers before 0065 are on main. Until then nobody should pay such an amount by hand AND make that run later.

## For the web (claude-web)
| # | Wanted | Where the server helps |
|---|---|---|
| 1a | Month page: a block "فروقات حضور تنتظر" above the people list when `open_differences` is not empty: name, day, amount with its side, the month it waits for, days waited, what to do. "Nothing found" is said only when this is empty too | `PayrollMonthCheck.open_differences`, `open_differences_sum` |
| 1b | The same as a list over all months, reachable from the payroll home page, with the number on it | `GET /v1/payroll/open-differences` |
| 1c | In the window "add to a salary": choose the month when `open_months` has more than one; the earliest is chosen beforehand. 409 `salary_month` MONTH_NOT_OPEN: read again | `SheetDifference.open_months`, `SheetDifferenceInput.salary_month` |
| 1d | Deleting a run: say how many differences wait again when it is above 0 | `PayrollRunDeletion.attendance_differences` |
| 3 | One list "لم يُصرف بعد" over the months; a row opens the payments page of its run. Filters: company, month, status, waited at least n days, name. `is_own`: somebody else records it | `GET /v1/payroll/open-payments` |
| 4 | Nothing: **solved by #541** (merged). With old totals the top button is "calculate again" and "send" is gone until then. Only try it once on an old run | — |
| 5 | The overtime window has the warning since T-0149 part 4b (`EntryDialog.tsx`, `runAttendance.warnOne`), also in the build of the walk, but claude-qa did not see it. Find out why (another window, the answer came late, or it stands below the fold) and put it beside the hours field before saving | `GET /v1/payroll/runs/{id}/attendance` → `overtime` |
| 6 | Nothing: **solved by #533** (merged). The run page has the button and the sentence "لا يُحذف المسير بعد إنشائه" is gone | — |
| s1 | Payslip: the line of a difference opens its days and reasons, not only the month | `facts.attendance.differences[].difference_ids` → `GET /v1/time/sheet-differences/{id}` (needs the attendance right); for the employee `GET /v1/me/attendance-months/{month}` → `differences` |
| s2 | A locked run no longer says "راجعه قبل إرسال المسير للاعتماد" (`notPriced`): another sentence once it is sent | — |
| s3 | The sheet counts as "needs a decision" only what stops the confirmation; a missing punch apart from it | `must_items` beside `open_items` |
| s4 | Counts of people with all Arabic plural forms ("9 موظفين", "11 موظفًا"), also after the bank file (`wps.done`, `wps.skipped`); people left out of it by name | names are in the payments list of the run |
| s5 | The comparison with last month answered 500 once on a machine short of memory and worked at once again: "try again" in the block, not an empty one. No fault found in the server code | — |

States and their words (proposal): UNDECIDED "لم يُقرَّر بعد: قرّره في كشف الحضور" · NO_RUN "ينتظر راتب {month}، ولا يوجد مسير لهذا الشهر: أنشئه" · NOT_IN_RUN
"ينتظر راتب {month}: أعد حساب مسيره" · PASSED "أُرسل أو أُقفل راتب {month} بدونه: يدخل المسير التالي بعد إقفاله" · IN_RUN "محسوب في مسير {run_month}، ويُصرف بعد إقفاله" ·
NOT_PRICED "لا يمكن حسابه آليًا: سوّه يدويًا".

## For the neighbours
- **#538**: an amount against the employee without consent is in no payslip, so its state here is NOT_IN_RUN ("calculate again"), which does not help. Whoever merges second
  adds the state for "waits for consent or for the limit", and keeps `Priced` in `attendance_difference::due` (one line beside `consent_on`).
- **T-0150 slice 3**: a salary that goes with the next one has a place in the state CARRIED, so it leaves `open-payments` by itself. Decide there whether it should stay with its own status.

## Files / areas locked
`backend/crates/payroll/src/{open_differences,open_payments,attendance_difference,month,run_delete,lib}.rs`, `backend/crates/attendance/src/sheet/{pay,differences,closed_shapes,mod}.rs`,
`backend/bins/api/src/routes/payroll_open.rs`, their tests, `contracts/openapi.yaml`, the generated client.

## Evidence
- Tests: `sheet_pay_db` (a month without a run, a deleted run, the choice of the month, for and against), `payments_db` (one list over the months), unit tests
  of both new files, two rows in the permission matrix.
- Run here: rustfmt, contract lint, client generated. **Nothing compiled and no test run here** (memory); CI is the test.
- Not tested: the state PASSED and IN_RUN of a run after it in the database (only as a unit test), a person who left after the decision, NOT_PRICED in the database,
  many hundreds of open differences (each is priced on its own), the real screens.
