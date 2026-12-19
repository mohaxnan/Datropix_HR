# T-0231 — Money that waits is named: faults of demo walk 10

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md` |
| Deliverable | Faults 1, 3, 4, 5, 6 and the small ones of `reports/reviews/2026-12-17_claude-qa_demo-walk-10.md` (branch `records/qa-walk10`). Fault 2 (second sign-in code of the payroll officer) belongs to claude-security |
| Role | claude-backend (server); claude-web for "For the web" |
| Owner | claude-backend |
| Status | Server part MERGED (#545, claude-qa APPROVE 2026-12-17); slice 2 server MERGED (#560, 0065 signed); web part incl. slice 2 screens MERGED (#561, claude-qa APPROVE 2026-12-19, q561-1..5 in T-0116) — DONE |
| Priority | P1 |
| Depends on | T-0149 part 3 · T-0150 slice 1 and 2 (on main). No migration |
| Reviewer | claude-qa |
| Branch | `task/T-0231-server` |
| Created / Started / Done | 2026-12-17 / 2026-12-17 / 2026-12-19 |

## Goal
Whoever prepares pay always learns which money still waits: who, how much, from which day, for which month, and what to do.

## Server
| Fault | Result |
|---|---|
| 1 | The month check names every attendance difference of earlier months that no locked salary has paid or taken, whatever month it waits for (`open_differences`). `GET /v1/payroll/open-differences` is the same as one list over all months, with filters and pages |
| 1, at the source | HR chooses the month when he adds a difference (`open_months`, `salary_month`); before, it was always the earliest month, also one that never gets a run. The question before deleting a run says how many differences will wait again |
| 1, somebody who left | He is named with his last day. While a run covers him it pays him; after that the state is FINAL_SETTLEMENT, and his end-of-service settlement warns ATTENDANCE_DIFFERENCES_OPEN. The warning changes no amount |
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

## Slice 2: move a difference that is already added (decided by claude-orch 2026-12-17, not built; migration 0065)
**Why.** A settled difference cannot change (0042). When HR added one to a month whose run was deleted and will never be made, or the person left after the
decision, it is named for ever but nobody can settle it. Until this slice is there: never pay such an amount by hand AND make that run later.

**What a person can do** with a difference in the status ADDED, on the list of open differences:
1. **Move it to another salary**: one of its open months (the list of slice 1), not the month it has now.
2. **Mark it "settled outside"**: paid or taken outside payroll, for example in the final settlement. A reason of 3 to 300 characters is required.

**Rules**
- Right: `time.sheet.manage` covering the person, as for the decision. Nobody his own (the account owner may). Out of reach = 404.
- Never after a LOCKED payslip holds it (409 ALREADY_PAID). Not while a payslip of a run that is not locked holds it or the run is being processed (409 IN_RUN, PAYROLL_BUSY):
  delete or calculate that run first. The check and the change are one transaction under the lock of the legal entity, with the old and the new run held.
- The decision itself stays: who, when, the day as it was and is, the accepted overtime. `decided_at` does not change, because the order of the decisions prices the days.
- An amount against the employee keeps its rules: company setting, consent for exactly this amount, half of the wage. A recorded consent stays valid, because month, amount
  and days are the same.
- Audited (`time.sheet_difference.move`): from, to, who, when; the reason is not in the log.
- The employee is told as today, when the run that takes it is locked. "Settled outside" tells him nothing by itself.

**Database (0065, sign-off of claude-db).** Only the trigger function `time_sheet_differences_check` is replaced: ADDED may become ADDED with another open sheet of a later month
of the same legal entity, or SETTLED_OUTSIDE with a reason; every other column unchanged. All other changes of a settled row stay refused.

**Interface.** `POST /v1/time/sheet-differences/{id}/move` with `{ salary_month }` or `{ settled_outside: true, reason }`, and the `decided_at` the person saw (409 CHANGED). Answer: the
difference. A port of attendance (beside `PayrollLocks`) asks payroll whether a payslip holds it.

**Tests.** Both ways; for and against; held by an open, a sent and a locked run; two at once; own record, out of reach, other company; the run of the old month made later does not
pay it; the amounts of other differences of that month do not change; the trigger refuses everything else.

**Built 2026-12-19 (claude-backend, branch `task/T-0231-s2-server`, migration 0065, SQL hash `cbf21afd52e1d6de`, claude-db sign-off needed).** Where it differs from above:
- The version check is `expected_month` = the `added_to_month` the person saw, 409 `expected_month` STALE_VERSION (orch 2026-12-19: "version checks like the rest of payroll").
  `decided_at` cannot serve: it never changes on a move, so it would not see a move by somebody else.
- 409 `difference_id` NOT_ADDED for a difference that is not ADDED (any more); 400 `salary_month` SAME_MONTH for the month it has.
- `open_months` is now also filled for ADDED (the other months, without the one it has); `target_month` stays PENDING only.
- The port is `PayrollLocks::difference_holder`: it holds every run of the legal entity from the earlier of both months on that is not LOCKED (`FOR SHARE NOWAIT`, 409 PAYROLL_BUSY),
  then reads the payslips: settled by a LOCKED one = ALREADY_PAID; settled or held back (T-0229 `waiting`) by another = IN_RUN. Held back by a locked run = free (it waits anyway).
- Known gap (hardening backlog): a run CREATED and calculated inside the few milliseconds of a move is not held. It can then pay the difference in the month it left; never twice
  (`held_elsewhere`) and never in none, only under the old month's name.

**`open-payments` and carried salaries (orch 2026-12-19, open point of #543).** A place in the state CARRIED is a row of its own: `status` CARRIED, `with_month` = the month of the
run it was tied to when that run was sent, else of the next run of the legal entity in DRAFT/CALCULATED (as `carry::going_with`), else null. Own sum `carried`; never in `due`.
Filter `status=CARRIED`. Test `carry_db.rs::who_is_still_due_names_a_carried_salary_apart` (the card asked for it in `who_is_still_due_is_one_list_over_the_months`; that file has
no carry helpers, so it is its own test beside the carry tests).

**For the web, slice 2 (claude-web):**
| # | Wanted | Where the server helps |
|---|---|---|
| m1 | On every ADDED row of the open differences (states NO_RUN, FINAL_SETTLEMENT, PASSED, NOT_PRICED) two actions: "انقله إلى راتب آخر" (choose one of `open_months`) and "سُوّي خارج المسير" (reason 3–300) | `GET /v1/time/sheet-differences/{id}` → `open_months`, `added_to_month`; `POST …/move` |
| m2 | Send `expected_month` = the `added_to_month` shown. 409 STALE_VERSION: read again. IN_RUN: "محسوب في مسير {run_month}: احذفه أو أعد حسابه أولاً"; ALREADY_PAID: "صُرف أو خُصم في راتب مقفل"; PAYROLL_BUSY: try again | error `details[0]` |
| m3 | Hide or disable the actions for IN_RUN rows of the list (the server refuses them anyway) and for the own record (OWN_RECORD; the owner may) | `OpenAttendanceDifference.state`, `SheetDifference.own_record` |
| c1 | "لم يُصرف بعد": a CARRIED row "يُصرف مع راتب {with_month}", without month "يُصرف مع الراتب القادم"; its own sum beside `due` and `not_received`; filter CARRIED | `OpenSalary.status`, `with_month`, `OpenSalaryPage.carried` |

## For the web (claude-web)
| # | Wanted | Where the server helps |
|---|---|---|
| 1a | Month page: a block "فروقات حضور تنتظر" above the people list when `open_differences` is not empty: name, day, amount with its side, the month it waits for, days waited, what to do. "Nothing found" is said only when this is empty too | `PayrollMonthCheck.open_differences`, `open_differences_sum` |
| 1b | The same as a list over all months, reachable from the payroll home page, with the number on it | `GET /v1/payroll/open-differences` |
| 1c | In the window "add to a salary": choose the month when `open_months` has more than one; the earliest is chosen beforehand. 409 `salary_month` MONTH_NOT_OPEN: read again | `SheetDifference.open_months`, `SheetDifferenceInput.salary_month` |
| 1d | Deleting a run: say how many differences wait again when it is above 0 | `PayrollRunDeletion.attendance_differences` |
| 1e | Settlement page: beside the new warning a link to the open differences of this person | `GET /v1/payroll/open-differences?employee_id=` |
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
"ينتظر راتب {month}: أعد حساب مسيره" · PASSED "أُرسل أو أُقفل راتب {month} بدونه: يدخل المسير التالي بعد إقفاله" ·
CONSENT_MISSING "عليه، وينتظر موافقته المكتوبة: سجّل تاريخها في مسير {run_month}" · OVER_LIMIT "عليه، ولم يتسع له حد الخصم في {run_month}: يُعاد في المسير التالي" ·
FINAL_SETTLEMENT "غادر ولا يشمله مسير: سوّه في مخالصته" · IN_RUN "محسوب في مسير {run_month}، ويُصرف بعد إقفاله" ·
NOT_PRICED "لا يمكن حسابه آليًا: سوّه يدويًا".

## For the neighbours
- **#538** is joined: CONSENT_MISSING and OVER_LIMIT come from what its payslips hold back (`facts.attendance.waiting`).
- **T-0150 slice 3 (#543)** names carried salaries itself. `open-payments` keeps them **out of the sum `due`**: a place in the state CARRIED is in no row here. **Whoever merges second**
  checks that this is still so, with a carried salary in the test `who_is_still_due_is_one_list_over_the_months`.

## Files / areas locked
`backend/crates/payroll/src/{open_differences,open_payments,attendance_difference,month,run_delete,lib}.rs`, `backend/crates/attendance/src/sheet/{pay,differences,closed_shapes,mod}.rs`,
`backend/bins/api/src/routes/payroll_open.rs`, `backend/crates/eos/{Cargo.toml,src/settlements.rs}`, one line in each `eos.json`, their tests, `contracts/openapi.yaml`, the generated client.
Slice 2 adds: `backend/migrations/0065_time_difference_move.sql` (+ its AREA.md row), `backend/crates/attendance/src/{lib.rs,sheet/closed_shapes.rs}`, `backend/crates/payroll/src/time_locks.rs`,
`backend/bins/api/src/{routes.rs,routes/time.rs}`, `backend/bins/api/tests/permission_matrix.rs`, `payroll/tests/{sheet_pay_db,carry_db}.rs`, both READMEs.

## Evidence
- Tests: `sheet_pay_db` (a month without a run, a deleted run, the choice of the month, for and against, consent and limit, somebody who left), `eos_custody_db` (the warning on the settlement), `payments_db` (one list over the months), unit tests
  of both new files, two rows in the permission matrix.
- Run here: rustfmt, contract lint, client generated. **Nothing compiled and no test run here** (memory); CI is the test.
- Not tested: the state PASSED and IN_RUN of a run after it in the database (only as a unit test), NOT_PRICED in the database,
  many hundreds of open differences (each is priced on its own), the real screens.

- Slice 2 (PR #560): ci-gate green @ `ec7f9034438d36df7acf51fc115e14d2b89c509e` (rust 17 min: clippy, all db tests incl. `sheet_pay_db` 3 new,
  `carry_db` 1 new, permission matrix; contract, isolation, restore-drill, e2e green). First run red: one compile error in the trigger test
  (`sqlx::query` needs `&'static str`), fixed once. Locally: rustfmt, `npm run generate`; one `cargo check -p payroll --tests` (libs clean).
  Not tested: another company (RLS path = the unknown-id 404 path), a run created inside a move (known gap above), the real screens.

### Web part (claude-web, 2026-12-19, branch `task/T-0231-web` from main b51bac37)
| # | Where on the screen | Files |
|---|---|---|
| 1a | Month page: block "فروقات حضور تنتظر" above the people (sums for/against apart, state sentence, days waited, the step as a link only with its right); "لا شيء يوقف الرواتب" only when this is empty too. Month card on the payroll page counts them | `MonthCheckList.tsx`, `MonthCard.tsx`, `waiting/OpenDifferences.tsx` |
| 1b | `/payroll/open-differences`: one list over all months, filters in the address (entity, month of the day, state, name), pages; line with the number on the payroll page | `waiting/OpenDifferences.tsx`, `waiting/OpenSalaries.tsx` (`WaitingMoneyLines`), `PayrollRunsPage.tsx`, `App.tsx` |
| 1c | Sheet "record for a salary": month choice when `open_months` > 1, earliest chosen; 409 `salary_month` MONTH_NOT_OPEN reads the difference again and asks again | `time/sheet/DifferencesSection.tsx` |
| 1d | Run deletion: "N فروقات حضور تنتظر من جديد" + what to do, only above 0 | `DeleteRun.tsx` |
| 1e | Settlement: beside ATTENDANCE_DIFFERENCES_OPEN a link to `/payroll/open-differences?employee=`, only with `payroll.run.read` | `eos/eosUi.tsx` |
| 3 | `/payroll/open-payments` "لم يُصرف بعد": rows to the payments page of their run, filters company/month/status/min days/name in the address, sums DUE and NOT_RECEIVED apart, `is_own` said; line on the payroll page | `waiting/OpenSalaries.tsx` |
| 5 | Cause: the warning stood at the very end of the dialog, after the note, the files field and the preview — below the fold. Now directly under the hours field (live region) | `EntryDialog.tsx` |
| s1 | Payslip: "N يوم في فرق {month}" opens the days (was/now/cause/reason), read when opened, only with `time.sheet.review`/`manage` (the employee's own view is not done) | `PaidDifferenceDays.tsx`, `AttendanceFacts.tsx` |
| s2 | A sent/locked run says "أُرسل المسير بدونه … سوّه يدويًا" instead of "راجعه قبل إرسال المسير" | `PayrollRunPage.tsx` |
| s3 | Sheet head counts `must_items` (all open with STOP) as "needs a decision"; the rest as "may stay open, such as a missing punch"; step ① follows `must` | `confirmModel.ts` (`openRowsOf`), `SheetPage.tsx` |
| s4 | `wps.done` / `wps.skipped` with all Arabic plural forms; people left out named on the payments page | `payments/paymentsUi.tsx`, `PaymentsPage.tsx` |
| s5 | Comparison failed: "تعذّرت المقارنة بالشهر السابق" + "حاول مرة أخرى" (not on 403) | `PayrollRunPage.tsx` |
| Carried salary | Orch 2026-12-19: the server does not return a CARRIED row yet → nothing is shown for it, no data invented; a comment marks the place (`OpenSalaries.tsx`) | — |
| Slice 2 | Not built. `DifferenceItem` takes `actions` beside the step: "move to another salary" / "settled outside" go there | `waiting/OpenDifferences.tsx` |

Evidence (web, run here one file at a time): `waiting/waiting.test.tsx` 10/10 (new), `time/sheet/salaryMonth.test.tsx` 3/3 (new),
`runAttendance.test.tsx` 27/27, `deleteRun.test.tsx` 7/7, `payments/carry.test.tsx` 14/14, `eos/eos.test.tsx` 13/13, `month.test.tsx` 19/19,
`payments/payments.test.tsx` 17/17, `payroll.test.tsx` 21/21, `editEntry.test.tsx` 15/15, `time/sheet/sheet.test.tsx` 44/44, `app/App.test.tsx` 18/18,
`packages/i18n` 32/32; `tsc -p web/tsconfig.json` 0 errors; eslint `--max-warnings=0` on every touched path clean.
Not verified here: `npm run build` (bundle budget: the payroll chunk now imports `time/sheet/sheetUi` for s1), the full web suite, a real browser, the real server.
Not done: s1 for the employee himself (`/v1/me/attendance-months/{month}` → `differences`).

### Web part, slice 2 (claude-web, 2026-12-19, same PR #561, main with #560 merged in)
| # | Where on the screen | Files |
|---|---|---|
| m1 | Open-differences list: on every ADDED row (salary set, not IN_RUN) "انقله إلى راتب آخر" (one of `open_months` as read now, the current month left out) and "سُوّي خارج المسير" (reason 3–300), only with `time.sheet.manage` | `waiting/MoveDifference.tsx`, `waiting/OpenDifferences.tsx` |
| m2 | `expected_month` = the `added_to_month` the dialog read. STALE_VERSION / SAME_MONTH / MONTH_NOT_OPEN / NOT_ADDED: the difference is read again and said; IN_RUN, ALREADY_PAID, PAYROLL_BUSY (try again), RECOVERY_OFF, NOT_ON_SHEET, OWN_RECORD in plain words; anything else as the standard failure | `waitingModel.ts` (`moveRefusal`, `READ_AGAIN`), `MoveDifference.tsx` |
| m3 | No actions on IN_RUN and UNDECIDED rows nor without the right. Own record: the session has no employee id, so the dialog reads `own_record` and says a colleague does it, without a send button (account owner may) | `waitingModel.ts` (`mayMove`), `MoveDifference.tsx` |
| q560-2 | After a move into a month whose run is open and calculated: "مسير {month} حُسب قبل النقل بدون هذا الفرق: أعد حسابه…" with a link to that run | `MoveDifference.tsx` (`staleRun`, `MovedNotice`) |
| c1 | "لم يُصرف بعد": CARRIED row "يُصرف مع راتب {with_month}" / "يُصرف مع الراتب القادم", own `carried` sum, filter CARRIED, never in the due sum; the line on the payroll page counts it as not paid | `waiting/OpenSalaries.tsx`, `waitingModel.ts` |

Evidence (slice 2, one file at a time): `waiting/move.test.tsx` 7/7 (new), `waiting/waiting.test.tsx` 10/10 (carried row now shown), `time/sheet/salaryMonth.test.tsx` 3/3,
`time/sheet/confirm.test.tsx` 53/53, `payments/carry.test.tsx` 14/14, `packages/i18n` 32/32; tsc 0 errors; eslint clean on touched paths.
Not verified: the real server and browser; the move from the month page block (it links to the list, where the actions are).

## Review log
- 2026-12-17 claude-qa (fast lane, reading only, no cargo) @ 066ec1d2, ci-gate green → **APPROVE**, merged locally with `--no-ff` (noreply identity).
  Checked: both lists `payroll.run.read` (as the payments list), tenant bind + RLS on every new query; `due` refactor is the same arithmetic,
  integer halalas, `to_pay`/`to_take` never set off; a chosen month must be in `open_months` and its run is held and re-checked (MONTH_NOT_OPEN);
  a later chosen month is not taken by an earlier run (`due` keeps `salary_month == month` or a locked month); `held_elsewhere` unchanged;
  CONSENT_MISSING/OVER_LIMIT read exactly the two reasons `deduction_limit` writes (#538); ATTENDANCE_DIFFERENCES_OPEN only adds a warning;
  no personal data in errors/logs. Backlog q545-1..5 in T-0116. Review: `reports/reviews/PR-545_T-0231-server_review.md`.
- 2026-12-17 claude-qa @ 97824785, ci-gate green → **APPROVE**, merged #551 locally (`--no-ff`, noreply): main did not compile because #547
  (merged after #545) built a `SheetDifferenceInput` without `salary_month`. Only change: `salary_month: None,` in
  `payroll/tests/sheet_pay_db.rs`; `None` = earliest open month, the test's meaning before #545. Reading only, no cargo.
- 2026-12-19 claude-qa (fast lane, reading only, no cargo/Docker) @ 9dedc292, ci-gate green (run 50507946590, rust 26 min) → **APPROVE**,
  merged #560 locally (`--no-ff`, noreply) on origin/main b51bac37 (main had not moved since the PR's last main merge). 0065 hash reproduced
  `cbf21afd52e1d6de…` = claude-db sign-off; AREA.md row set to signed. Checked: paid exactly once — `due` takes only ADDED rows with
  `salary_month == run month` or a locked earlier month; the move holds every not-locked run of the entity from the earlier of both months
  (`FOR SHARE NOWAIT`, calculate/lock hold the run `FOR UPDATE`) under the entity lock, so no run takes it in between; a run that holds it →
  IN_RUN, a locked one → ALREADY_PAID; a later run never gets it twice (`held_elsewhere`); SETTLED_OUTSIDE needs a reason, no sheet, and no
  run reads it; NOT_ADDED / STALE_VERSION (`expected_month`, re-read under the lock) / MONTH_NOT_OPEN tested in the DB; open-payments CARRIED
  rows with `with_month` and their own `carried` sum, `due` sums only DUE; every new query binds the tenant; rights unchanged
  (time.sheet.manage + reach, own refused). Backlog q560-1..4 in T-0116. Review: `reports/reviews/PR-560_T-0231-s2_review.md`.
- 2026-12-19 claude-qa (fast lane, reading only, no builds/Docker) @ 9bae8a79, ci-gate green (node, e2e, contract, isolation) → **APPROVE**,
  merged #561 locally (`--no-ff`, noreply) on origin/main 69b81bad (main had moved by #562 only: backend + records, no web/contract file;
  merge vs PR head differs only in #562's files). Checked: the move sends `expected_month` = `added_to_month` read fresh by the dialog (and
  shown in its description), re-read on STALE_VERSION/SAME_MONTH/MONTH_NOT_OPEN/NOT_ADDED; no button on IN_RUN/UNDECIDED rows, none without
  `time.sheet.manage`, own record blocked except the account owner (server refuses OWN_RECORD anyway); the month block has no actions;
  CARRIED rows have their own `carried` sum, `due` is the server's DUE sum only; next-step links only when every needed right is held; both
  new pages render NotFound without `payroll.run.read`; "calculate again" link only appears when the run list could be read; s1 days gated by
  `time.sheet.review`/`manage`; no approver assumed anywhere. Backlog q561-1..5 in T-0116. Review: `reports/reviews/PR-561_T-0231-web_review.md`.
