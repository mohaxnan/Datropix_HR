# T-0149 — Monthly attendance sheet, confirmed before payroll

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Attendance slice 1 |
| Deliverable | The end result under Goal, usable from start to finish |
| Role | claude-ux (spec) → claude-db → claude-backend → claude-web |
| Owner | claude-backend (parts 1, 2a, 2b, 3 on main) · claude-web (part 4a built on the contract of 2a; its confirmation part built on 2b) |
| Status | ACTIVE |
| Priority | P0 |
| Depends on | T-0144 (DONE). Part 3 (the payroll gate) waits until T-0150 is merged: same crate |
| Reviewer | claude-qa |
| Branch | task/T-0149-attendance-month (part 1, #407) · task/T-0149-sheet-backend (part 2a, #410) · task/T-0149-sheet-web (part 4a, joins #410) · task/T-0149-confirm-web (confirming in the web, stacked on #415 and #412) · task/T-0149-s3-payroll (part 3, after #521) · task/T-0149-4b-web (part 4b, joins #525) |
| Created / Started / Done | 2026-12-15 / 2026-12-15 / — |

## Goal
At month end HR opens one sheet, clears the exceptions, accepts or refuses the extra hours, and confirms. Payroll then uses exactly that sheet. A later correction never changes it: it shows as a difference for the next run.

**Spec: `specs/ux/15-attendance-month-sheet.md`.** Where this card and the spec differ, the spec wins.

## Scope
In:
- One sheet per legal entity and month: days, absence, lateness, early leave, overtime, corrections still waiting.
- Exceptions first: absence without leave, missing punch, overtime, correction or leave waiting, no work pattern, difference from an earlier month. Each has one main action. Late, early leave and short hours follow the company policy and can be waived.
- Incomplete records (one punch only) count as present today. They now appear as exceptions; nothing is deducted automatically.
- HR accepts or refuses computed overtime per person. Accepted minutes reach payroll; today they are retyped by hand.
- Leave one employee out of confirmation with a reason.
- Confirm: the numbers are stored and the days closed. Reopen with a reason, until the pay run has been sent for approval.
- After confirmation: new facts (punch, correction, leave) become differences for the next run; schedule changes are refused.
- Manager's opinion (never blocks HR) and the employee's own view.
- Payroll: a run cannot be sent for approval while the sheet is open, unless the company turns this rule off.
- Settings of spec §8. Early leave, short hours and missing punch deduct nothing until the company chooses; no deducting value is offered for a missing punch.
- Attendance key of T-0157: lateness rounding. "Only the excess past the grace" already exists per work pattern.

Out (do NOT do here):
- Overtime and short-absence requests (slice 2); devices and mobile punch (slice 3).
- Any deduction for a missed punch.

## Build steps (each part is one agent session, in this order)
| Part | Role | Steps |
|------|------|-------|
| 0 | claude-ux | Spec 15. Written 2026-12-15, waits for review and the Owner's answers O1, O2. |
| 1 | claude-db | Tables of spec §18: sheet, version, confirmed day, decision, opinion, exclusion, difference, event. RLS, grants, isolation tests. A confirmed version cannot be changed. Three permissions (spec §2). |
| 2a | claude-backend | Contract first. Sheet, totals with overtime and short minutes, exception list, decisions with undo, exclusions, opinions, settings of §8, optional punch note. Fix F4 and F5 (own tests). Nothing closes yet. |
| 2b | claude-backend | Confirm, reopen, history. Facts on closed days become differences; schedule changes on them are refused (F1). Pay-run state through the port. Own-month endpoint, notices, PDF and Excel. |
| 3 | claude-backend | Payroll, after T-0150: read the confirmed sheet or live by setting; accepted overtime from the sheet; early-leave and short-hours lines by policy; difference line; refuse send and lock when the sheet is open or changed (F2, F3, F7). Builds on T-0168 `needs_recalculation` and the T-0169 warning. |
| 4a | claude-web | Sheet page: exceptions, policy group, all employees, side panel, bulk, confirm, reopen, differences, print and Excel, phone. `/time/summary` redirects. |
| 4b | claude-web | Block on the run page, overtime warning in the entry form, manager's view, employee's month on `/time/attendance`, settings. Run page part after part 3. |

Order: 1 → 2a → 2b → 3. 4a may start on the contract of 2a with mocks. The slice is shown to the Owner after 4b.

## Files / areas locked
- Hot spots, one card at a time: backend/migrations/<next, reserved by orch>, contracts/openapi.yaml, packages/api-client/src/**
- Parts 2a, 2b: backend/crates/attendance/**, backend/crates/{tenancy,settingshub}/** (keys of spec §8), backend/crates/leave/src (pending leave in the calendar port, late leave on closed days), backend/crates/alerts/** (three notices), backend/bins/**
- Part 3: backend/crates/payroll/**
- web/src/modules/time/**, web/src/modules/payroll/** (4b, after part 3), web/src/app/{App.tsx,routePermissions.ts,layout/NavLinks.tsx}, their mocks and i18n files
- Part 4a also: web/src/modules/settings/**, web/src/modules/leave/RequestLeaveDialog.tsx (start date), web/src/lib/permissions.tsx, web/src/test/adminFixtures.ts
- Confirming in the web also: web/src/modules/notifications/** (three kinds of notice; T-0148, in review, names the same folder), web/src/app/router.tsx (a new page starts at its top)

## How an HR person tries it
Twelve steps with invented data and expected amounts: spec §19.

## States and error cases
Spec §3 (statuses), §6.4 and §6.5 (refusals), §7 (after confirmation), §13 (empty, loading, error, no access, phone).
- Absence, waiting overtime and differences must be decided before confirming; other exceptions warn or stop by setting.
- Pay run sent, approved or locked: no reopening; a change becomes a difference in the next sheet.

## To check at the official source
- Deducting absence and lateness: R-DD-05, R-DD-06. A full day for one missed punch stays out unless an official source allows it.
- Overtime needs an assignment, and has yearly limits: R-OT-01 to R-OT-06, R-WH-09.
- Early leave and short minutes; taking back money in a later month (R-DD-01, R-DD-02): spec §16.

## Acceptance criteria
- [ ] The steps of spec §19 pass on the demo, and the Owner says the slice is done.
- [ ] Payroll built from a confirmed sheet equals the sheet, person by person (test).
- [ ] With the source LIVE, payroll gives today's result to the halala (test).
- [ ] With no policy chosen, early leave, short hours and missing punch change no amount (test).
- [ ] A correction after confirmation changes no stored number and no locked payslip; it appears once as a difference and is paid once (test).
- [ ] The checks of spec §20 pass.
- [ ] Confirm, reopen, exclude and each overtime decision are audited with who and when.
- [ ] Every new company-owned table has RLS and a row in the isolation suite; another company's ids give 404.
- [ ] Contract first, client regenerated, ar / en text in step, mocks answer like the server, phone width works; the module README is updated.

## Part 3: what payroll does with the sheet (claude-backend, 2026-12-17)
### What changes for a company that upgrades
Nothing is paid differently without somebody doing something and seeing it. Invented employee: 5,000 + 1,000 housing, 8 hours a day, 5 days a week.
The company deducts late minutes. In November he was absent on one day, which HR excused on the sheet; came an hour late with an approved short
absence; worked two hours more, which HR accepted on the sheet AND typed into the run, as the page told HR until now. Social insurance left out.

| Situation on the day of the upgrade | Absence | Late hour | Overtime | Gets |
|---|---|---|---|---|
| Release before: live attendance | −200.00 | −25.00 | +70.83 typed | **5,845.83** |
| Run already sent, approved or locked | −200.00 | −25.00 | +70.83 | **5,845.83**, and it can still be locked: it is checked the way it was calculated |
| Run calculated, not sent | | | | still 5,845.83 on the screen, marked "calculate again"; it cannot be sent as it is |
| … sheet not confirmed | | | | sending is refused until the sheet is confirmed |
| … sheet confirmed, calculated again | 0 | 0 | +70.83 sheet, +70.83 typed | 6,141.67; **sending is refused** and names him, until the typed entry goes |
| … typed entry deleted | 0 | 0 | +70.83 sheet | **6,070.83** = the sheet |
| The company chooses LIVE instead | −200.00 | 0 | +70.83 typed | **5,870.83**: as before, only the approved hour is no longer deducted, and sending names everybody it changes |

- The first run that takes attendance from another place than the last locked one says so on every payslip.
- Early leave and short hours: a company that chose "deduct" in the settings while payroll did not follow them yet will see these lines in its first
  run from a confirmed sheet. The sheet showed the minutes as deducted when it was confirmed. With LIVE they are never deducted.
- **The web must ship with it (4b).** The sheet, its dialogs, the settings and the employee's month still say that payroll does not read the
  sheet, and tell HR to type the overtime. Those words are wrong from the first day of this part.

### Decisions
- P1 Default stays CONFIRMED_SHEET (spec §8). It is safe because it stops loudly. LIVE is how a company turns the rule "no run before the sheet" off;
  a second setting for the same thing would contradict it. No migration: which sheet a run used is kept in the facts of each payslip.
- P2 An open sheet is calculated as it stands (undecided absence counts, undecided overtime does not), not as raw live attendance: the trial then
  shows what confirming now would pay.
- P3 A run that was sent is checked with the source it was calculated with, also one from the release before.
- P4 Typed overtime beside overtime of the sheet: spec D9 pays both and warns; the order says it must not count twice. Both hold: paid on
  top only after HR says so when sending (`accept_repeats`, audited). Same for days added beside a difference that pays a day back. Days taken off by
  hand beside absence keep the older warning that stops nothing (T-0216).
- P5 A leave approved or taken back after the confirmation counts in this run as the sheet has it; the change is the difference. Otherwise the
  day would be taken twice.
- P6 A difference is priced only against a payslip that used that very sheet version, with the wages kept on it. Differences added to a salary
  while payroll did not read the sheet belong to months paid live, which may have counted them already: nothing is paid, HR is warned.
- P7 One line per earlier month with the month in its code, so the run's columns, Excel and reports name it without a change there.
- P8 B20: the notice to the employee goes out when the run that takes the difference is locked, not when HR decides: until then it can still change.
- P9 Against the employee: a deduction like one HR enters, not cut at half the wage, with the known warning.
- P10 Somebody who moved inside the month needs both sheets confirmed.
- P11 (b415-2) An hours-per-week pattern is not judged in a week with leave, a holiday or a day outside his service.

### Contract for claude-web (4b)
| Call | For |
|---|---|
| `GET /v1/payroll/runs/{run_id}/attendance` | the block of spec §9: `state` LIVE, NONE, OPEN, READY, USED, CHANGED; `sheets` with who confirmed and when; `overtime` (accepted beside entered: the read-only line and the warning before another overtime entry); `left_out`; `differences` |
| `POST …/review?accept_repeats=` | new 409 `run`: ATTENDANCE_NOT_CONFIRMED (link to the sheet), ATTENDANCE_CHANGED (calculate again), MAY_PAY_TWICE with `employee:<code>` OVERTIME_TWICE / ADDED_DAYS_MAY_REPEAT (ask, then send with `accept_repeats` = the value of the detail `repeats_check:<value>`, also `repeats_check` of the GET above); 409 `accept_repeats` CHANGED = another list by then, with the new people and mark: show it and ask again |
| `POST …/lock` | new 409 `run` ATTENDANCE_CHANGED: the run is back to CALCULATED |
| payslip | lines EARLY_LEAVE, SHORT_HOURS, ATTENDANCE_DIFFERENCE_yyyy_mm (name on the line); `facts.attendance`; six new warnings |
| `GET /v1/payroll/months/state` | ATTENDANCE is `required` with the default source |
Done here already, because tests compare them with the server: names of the two lines, texts of the new warnings and month notes, the text of the
notice. Still to do: the block, the question before `accept_repeats`, the warning text ATTENDANCE_NOT_PRICED (it can now mean overtime:
`facts.attendance.not_priced`), and removing `payTruth`, `payMeanwhile`, `payNote`, `me.pay`, `steps.later`, the hints in the settings, `diff.addedTo`.

### For the open payroll PRs
- Every test company that sends or locks a run needs `payroll.attendance_source` = LIVE (or a confirmed sheet): #509, #516, #519, T-0150 slice 2.
- #516 (correction of a locked payslip): `months_of` must read attendance with `Basis::of(run, stored, …)`. Read live, a correction would contain
  the change that a sheet difference settles too, and the employee would get it twice.

## Part 4b: the web of part 3 (claude-web, 2026-12-17)
**Goes out together with part 3 (#525), never alone and never after it.**
- Run page: block «الحضور في هذا المسير»: source and state, who confirmed which version, way to the sheet, overtime from the sheet beside the entered one,
  people left out, differences of earlier months, the explanation of the choices. The overtime list stands above the entries too.
- Sending and locking: ATTENDANCE_NOT_CONFIRMED = three steps in their order with the link; ATTENDANCE_CHANGED = the recalculation with who and by how much
  (the panel of T-0217); MAY_PAY_TWICE = names and amounts, first button to the entries, then «الاثنان صحيحان» opens a second step that sends `accept_repeats` = the mark of the list on the screen.
- Setting: the three choices on one example, the upgrade with the figures of the table above, the effect on existing runs before saving.
- Entry form: warns with the hours the sheet already pays, for one employee and for a group; otherwise one line of advice.
- Payslip, employee panel, salary table: new lines, their source, facts, warnings. Month check: the new reasons, and the upgrade text under its note.
- Sheet page, its dialogs, differences, settings, employee's month: every text that said payroll does not read the sheet is gone.

Decisions:
- W19 The words of the sheet page follow `policy.attendance_source`. A company that chose LIVE or NONE reads that the sheet changes no pay.
  For this the server sends the choice of now, also on a confirmed sheet (repair in `sheet/read.rs`, test in `sheet_confirm_db.rs`); the other policy values stay as confirmed.
- W20 A run that was sent: the sheet page does not say which numbers it used, because runs from before the upgrade used live attendance. It points to the run page.
- W21 An excused absence is called «غياب بعذر» everywhere. What it costs depends on the source and is said once per page, not in the button.
- W22 The employee's month says nothing about where pay comes from: he is not told the company's choice. A difference reads «سُجّل لراتب … إن نتج عنه مبلغ ظهر في قسيمة ذلك الراتب».
- W23 "Both are right" is not offered when the names or amounts could not be read.
- W24 An open sheet is asked for again before the page refuses by itself: it may have been confirmed in another tab.
- W26 The short absence (#524) no longer says that payroll ignores it: covered hours are not deducted; with a confirmed sheet the salary does not move and HR decides the difference.
- W25 Overtime warning in a run that was never calculated: only the advice, without hours. The server knows the hours after the first calculation.
- **Left open:** the notice on the home page (spec §2); the row of the sheet still says «يُحسم: n دقيقة» for early leave and short hours with LIVE, where only lateness is deducted; the box at the top of the page says that the run does not take the sheet.

## Evidence (filled by owner before moving to review/)
- Test command + result:
- Screenshots / logs:
- Part 0: spec written from code reading on `dad22892` and `979488fd` (T-0169); nothing was built or run.
- Part 1 (claude-db): migration `0039_attendance_month_sheet.sql`, db tests `crates/db/tests/attendance_sheet.rs` (9), fixtures in
  `crates/db/tests/common/mod.rs`, 8 rows + 24 FK probes in `tests/isolation`, restore-drill seed. Run: `cargo fmt --all --check` (backend,
  isolation) and the node guards, green. **Not run:** no compile, no clippy, no test, the SQL never met a PostgreSQL (low memory; CI does it).
  `versions_are_a_gapless_sequence_from_one` stays red until 0037 (T-0168) and 0038 (T-0171) are merged.
- Part 2a (claude-backend): contract commit `ee7d7e1d`; DB tests `attendance/tests/{sheet_db,week_across_months_db}.rs`, unit tests in
  `attendance/src/{compute,report}.rs` and `attendance/src/sheet/**`, nine rows in the permission matrix. CI result: run 49654331167 on `13bf0a15`: format, clippy, every test and the RLS catalog test green; contract, isolation, node, e2e green.
  The rust job itself shows "cancelled": it reached its 15-minute limit in the last step (API smoke test).
  Not run locally: no build and no test (told not to).
- Part 2b (claude-backend): contract commits `ccba1be9`, `3bb6c601`; migration `0042_attendance_sheet_confirm.sql`; DB tests
  `attendance/tests/sheet_confirm_db.rs`, `reports/tests/month_sheet_db.rs`, `db/tests/attendance_sheet.rs`; permission matrix rows. CI result: run 49676504375 on `7f6c465c`: isolation, contract,
  restore-drill, e2e green; `rust` stops at the gap in the migration numbers (0041 = T-0180), `node` at the web mock (issue `2026-12-16_0235`).
  **The next three runs are not on the head of the PR.** Each is on a throwaway merge commit: the code of this branch plus the branch of T-0180
  (#412), so that migration 0041 exists. On the PR itself `rust` stays red until #412 is merged.
  - Run 49677911373, code of the first build: `rust` green, 988 tests passed, 0 failed, 5 ignored; `node` red (web mock).
  - Run 49682640714 on `bfd51e53`, code of `e3ca5027`: `rust` green, 996 passed, 0 failed, 5 ignored; `node` red (web mock).
  - Second round (q415, d415b): run 49691898326 on `e778a3a5`, code of this branch with the web mock: every job green, `node` too; `rust` 1001 passed, 0 failed, 5 ignored.
  Not tried: no person looked at the PDF or the Excel file; the test of the longest file is ignored in CI.
  - Gaps of the confirm screen and d415c-4, 6: run 49699553061 on `b5296749`, code of this branch: every job green; `rust` 1005 passed, 0 failed, 5 ignored.
- Part 3 (claude-backend): `payroll/tests/sheet_pay_db.rs` (6), unit tests in `attendance_month.rs`, `attendance_difference.rs`, `run_attendance.rs`, `calc.rs`,
  `month.rs`, one row in the permission matrix. Run here: rustfmt, contract lint, client generated. **Nothing compiled and no test run here** (memory);
  CI is the test. Not tested: somebody who moved between legal entities in the month, an early closing day, a month confirmed without effect,
  a sick leave that comes after the confirmation, a difference against the employee in the database (the arithmetic has unit tests).
- Part 4a (claude-web), run on this machine with one worker, each file alone, before the last merge of the backend branch (that merge
  changed nothing in web or packages): `sheet.test.tsx` 27, `sheetModel.test.ts` 14, `timeModel.test.ts` 11, `time.test.tsx` 9,
  `schedule.test.tsx` 18, `settings.test.tsx` 43, `leave.test.tsx` 16, `routing.test.tsx` 5, `App.test.tsx` 18, `lazyNamespace.test.tsx` 3, `myPermissions.test.tsx` 4,
  i18n 31: all passed. Typecheck, eslint on the touched files, build and bundle budget passed (sheet chunk 81.6 kB, start-up 512 of 545 kB).
  Seen in headless Edge with mock data (port 5199, since stopped), Arabic only: the sheet, bulk selection, side panel and employee table
  at 1280 px, the sheet at 375 px: no sideways scroll, no console error. **Not done:** no run against the real server, no e2e, no full web
  suite, no screen reader, no dark theme, English only in unit tests; largest list tried is 90 people in jsdom, no speed measured.

- Part 4b (claude-web, branch `task/T-0149-4b-web`): run on this machine, one worker, each file alone. Payroll: runAttendance 20 (new), payroll 20, payrollModel 59, month 14,
  lateChanges 10, returnedRun 19, amountPanel 10, editEntry 15, employeePanel 5, employeePay 19, entryFile 18, entryFiles 18, entryNamesPage 11, freeNames 15, cellEntries 6, handover 11,
  overtimeExplanation 3, runSelection 17, runTable 13, tableView 10. Others: sheet 40, confirm 51, settings 49, shortAbsence 14, time 9, notifications 30, App 18, i18n 32. All passed (some before
  the merges of #525 and #524 into the branch; CI runs all on the head). Typecheck, eslint of the four touched folders, build and bundle budget (start-up 524.5 of 545 kB) clean.
  Looked at in headless Edge, mock data, Arabic, 1280 and 375 px: the run page as draft, trial and confirmed, both steps of «paid twice», the entry form, the setting: no sideways scroll.
  **Not tried:** the real server, the Rust change (not compiled, no test run), e2e, English on screen, dark theme, a screen reader, the list of differences with the new words on screen.
- Confirming in the web (claude-web, branch `task/T-0149-confirm-web`, draft PR #422): CI at 33f3aa4f: node, e2e, contract, isolation green; `rust` red, as on #415, at the gapless-number test of the migrations until #412 is merged. be23984f: vitest, one worker: sheet and notifications 118 passed, other time pages and app shell 70 passed, i18n 32 passed; typecheck, lint and build with the bundle budget clean. Each action and each 403 or 409 of confirm, reopen and decide has a test, against the mock (the 400s for length and format are stopped by the form and not tested as server answers). Looked at once in headless Edge, mock mode, Arabic, 1280 and 375 px, before 1a2c2a44 was merged: no sideways scroll. Not tried: the real server, real PDF and Excel.
  After the review of 84996114 (q422-1 to 6), with #415 at 37f980df and main at 8c4727da merged: vitest time, notifications and reports 224 passed, i18n 32 passed; typecheck, build with the bundle budget, and lint of the changed folders clean.
  With main at 3c374910 (#415 in it): the sheet's calls are the same as at 37f980df. vitest, one file at a time: sheet, schedule, time, notifications and app shell 185 passed, i18n 32 passed; typecheck clean. First-time look in headless Edge, mock mode, Arabic, 1280 and 375 px, on main a6f9d81c: found W17 and W18, both fixed.

## Log
- 2026-12-15 claude-research: card created with the core HR roadmap. Code read at cf7bbbde; nothing built or run.
- 2026-12-15 claude-ux: part 0, spec 15; steps, scope, locks and acceptance matched to it. Changes to the first card, spec D2, D6, D9. Faults in the code: `reports/issues/2026-12-15_2350_attendance-payroll-gaps.md`.
- 2026-12-15 claude-db: part 1 claimed and built on `task/T-0149-attendance-month`. Decisions:
  - D1 The sheet has no status column: `current_version_id` NULL = open, set = confirmed. Reopening sets it to NULL.
  - D2 Confirmed = frozen by grants (no UPDATE, no DELETE) and by a trigger (no more days once the sheet pointed at the version).
  - D3 Differences: one PENDING per employee and day; statuses ADDED, IGNORED, SETTLED_OUTSIDE, plus VOID for the system.
  - D4 `time.sheet.confirm` is company-wide in the role editor (a confirmation covers a whole legal entity); review and manage take a reach.
    The starter role "attendance officer" gets review and manage, not confirm.
  - D5 Settings need no table. Only O1 and O2 are registered now: `time.sheet_close_day` (MONTH_END) and
    `payroll.attendance_difference_recovery` (ONE_BY_ONE / OFF). The second key is not in spec §8 yet. Nothing reads them before 2b and 3.
  - D6 Both keys change pay, so a shift manager also needs the payroll-component right (as T-0158).
- 2026-12-15 claude-db: for parts 2a, 2b, 3 see HANDOFF in `reports/daily/2026-12-15_2359_claude-db_T-0149-part1.md`.
- 2026-12-16 claude-backend: part 2a built on `task/T-0149-sheet-backend`. Decisions:
  - B1 Only served calls are in the contract. Confirm, reopen, history, differences, PDF, Excel and the employee's month come with 2b.
  - B2 Every row has its own `facts_key`. A changed day: the row is open again with `day_changed`; the old key gives 409 `DAY_CHANGED`.
  - B3 One decision in a call answers with its error; several always answer 200 with a result per row, and the good ones are saved.
  - B4 The account owner may decide his own record (spec §2); everyone else gets `OWN_RECORD`. HR does not see the manager's answer about himself.
  - B5 F4: a week is judged in the month in which it ends, if all seven days were his and on the weekly pattern. A week with a missing
    punch is not judged (the same reason as F5).
  - B6 Late rounding (default 0) changes the late minutes of the day itself, so with the live source payroll sees it too. A decision keeps the
    exact minutes, so another step does not end it.
  - B7 F4 and F5 change the payslip fact `short_minutes` only. It prices nothing, so no net pay changes. F4 can add the warning
    `ATTENDANCE_NOT_PRICED` to a payslip, F5 can remove it.
- 2026-12-16 claude-web: part 4a built on `task/T-0149-sheet-web`. Decisions:
  - W1 Confirm, reopen, history, differences, print and Excel are not on the page. It says that confirming is not available yet and that
    nothing here changes pay. They come after 2b.
  - W2 (replaced by W15) Nobody decides his own record on the page, the account owner included. The server allows the owner (B4).
  - W3 Bulk needs one exception type chosen first; at most 200 rows a call; refused rows stay ticked with their reason.
  - W4 Left out, no call for it: «اعتبارهم حاضرين» on a day when the device may have been down, and the reminder to managers.
  - W5 The side panel lists the days at every width instead of the calendar grid.
  - W6 A manager cannot find his legal entity: `reports/issues/2026-12-16_0200_manager-cannot-find-his-legal-entity.md`. Wanted in 2b.
  - W7 The settings say that payroll does not apply them yet, except the late rounding, which already counts (B6).
- 2026-12-16 claude-qa: part 2a reviewed on `ab6dce6b` (PR #410), fast lane: **APPROVE**, merged to main. CI run 49661511968 green,
  new DB tests seen in the log. Hardening q410-1…6 in T-0116. Review `reports/reviews/2026-12-16_claude-qa_PR410_T-0149-part2a.md`.
  Card stays active for parts 2b, 3, 4a, 4b.
- 2026-12-16 claude-backend: part 2b built on `task/T-0149-sheet-confirm` (PR #415). Decisions:
  - B8 One advisory lock per legal entity: facts and schedule changes share it, confirming, reopening and settling hold it alone. So a late
    fact is either in the version or a difference, never neither.
  - B9 A difference is measured against what was settled last for that day, else the confirmed day. One waiting row per person and day; it
    closes itself (VOID) when the day pays the same again.
  - B10 People left out: their days become differences at the confirmation, with nothing before.
  - B11 Days after an early closing day, and the week that ends in them, are judged once per version (`later_days_version_id`), by the daily
    job or when a later month is confirmed.
  - B12 `payroll.attendance_difference_recovery` is read when the difference is settled, not as it was at the confirmation.
  - B13 q410-2: deciding or leaving out answers 403 `OUT_OF_REACH` for an unknown person too. q410-3: overtime of a day that changed later no
    longer counts in the year. q407-1 to q407-5 are settled by 0042 and the lock order.
  - B14 The manager's opinions are not in the PDF or the Excel file.
- 2026-12-16 claude-db: 0042 reviewed on `21460b1f` (PR #415): APPROVE, findings d415-1 to d415-9.
- 2026-12-16 claude-backend: fixed before the merge, each with a test:
  - d415-1 A fact, a schedule change and a confirmation hold their employee rows before they read the legal entity. Reading again after the
    lock was not enough: a move and a confirmation could still pass before the fact was committed.
  - d415-2, d415-3 Two checks in 0042: a difference changes or is settled only while its version is in force (closing it stays possible);
    `later_days_version_id` is set only to the version in force.
  - d415-7 The month-end job has one transaction per legal entity.
  - d415-8 409 `differences` ITEMS_OPEN while a difference about a moved person waits on the other sheet of that month; two writers at the
    same moment: 409 `facts_key` SHEET_CHANGED.
- **Open from that review:** d415-4 (next change of `time_sheet_days`: NOT VALID, then VALIDATE), d415-5 (page the differences in SQL),
  d415-6 (a holiday change reads only the sheets of its month), d415-9 (a confirmation holds the pay run; belongs to part 3).
  They are in T-0116 now, with d415b-2, q415-4 and q415-8.
- 2026-12-16 claude-db (0042) and claude-qa approved `e3ca5027`. claude-backend then fixed what would give wrong pay in part 3:
  - B15 One rule (q415-1, 2, 7): a day of a person belongs to the sheet of the legal entity that employed him on that day. Source: the TRANSFER
    events of `employment_events`; a move is effective on the day it is entered. Only finished days are confirmed, so the owner of a confirmed
    day never changes and no day is on two sheets or on none. Behind it a trigger in 0042. This replaces the employee lock of a confirmation
    (d415-1; a fact still holds the employee rows, now against a change of his service dates) and the check of d415-8. For the reach of the caller a person counts as one of the sheet's legal entity, also after he left it.
  - B16 The own month puts both parts together; it is confirmed when both are.
  - B17 (q415-3) A changed hire date or end of service makes a difference (cause `EMPLOYMENT`) through a port of `people`, in the same
    transaction, and only where the effect changes: an absence outside his service is given back, one inside it counts.
  - B18 (d415b-1) Settling on a version that is no longer in force: 409 `difference_id` SHEET_REOPENED. (q415-5) 404 for an unknown id and for
    one out of reach. q410-2 is other code: one answer there too, 403 `OUT_OF_REACH` (B13), unchanged.
- 2026-12-16 claude-web: the confirmation side of the sheet built on the contract of 2b. Also from 4b: the manager's way to his sheet and
  the employee's month. Decisions:
  - W8 «تأكيد الكشف» is always in reach at the bottom and never greyed out. It opens the summary, or the list of everything that stops the
    confirmation, each with a way to it. Nothing is sent before the summary was read.
  - W9 After 409 SHEET_CHANGED the dialog reads again, shows was and now per line, and waits for a second confirmation. It never repeats by itself.
  - W10 The totals of the summary are added up in the browser from the employee list, up to 2,000 people. Above that the page points to Excel.
  - W11 Differences are settled one at a time, no bulk. Nobody settles his own, except the account owner (W15).
  - W12 `GET /v1/time/sheets` finds the sheets. Who is refused it (view only) falls back to the legal entities. A link to an entity without a
    sheet in that month offers the list and never opens another entity in its place.
  - W13 On a confirmed sheet the side panel shows the days as they are now and the stored totals, and says so: the stored days have no call.
  - W14 "Payroll does not read the sheet yet" stays on the page, in both dialogs, in the settings and on the employee's page. Part 3 removes it.
  - W15 (q422-1; spec §2 wins over W2) The account owner may decide his own rows and differences, one by one and never in bulk. The row and
    the dialog say that it is his own record, and the decision shows as the owner's on his own record. Everybody else is still refused.
  - W16 (q422-4) A confirmation refused for an open row or an earlier difference always shows that reason, even if the sheet read afterwards
    shows none.
  - W17 (first-time look) The payroll box also tells HR what to do until part 3: add accepted overtime in the pay run; an excused absence is
    still deducted there unless a leave is recorded or the time completed. With a link to the pay runs.
  - W18 A new page starts at its top. Before, a click low in the menu opened the sheet 860 px below its title, so the screen looked empty.
  - **Open for 4b:** block on the run page, warning in the entry form, notice on the home page. All after part 3.
- 2026-12-16 claude-db signed off 0042 on `1a2c2a44`; it does not change any more. claude-backend closed gaps 3, 4, 5 and 7 of the issue
  `2026-12-16_0430_sheet-confirm-contract-gaps.md` (claude-web, PR #422):
  - B19 `GET /v1/time/sheet-differences/{difference_id}`: the rules of the list, any status, one 404. The list has the filter `added_to_month`.
  - B20 The notice ATTENDANCE_DIFFERENCE_ADDED is held back. **Part 3 must send it again** (in `decide_difference`, once per difference) and
    decide whether people are told about differences that were added before.
  - B21 (d415c-4) Settling already refused a caller without the right before the lock. Now the reach is checked before it too, and again under it.
  - d415c-6 Two confirmations at the same moment: tested on the trigger and through the module.
  - Gaps 1, 2, 6 and d415c-1, 2, 3, 5, 7 are in T-0116.
- 2026-12-16 claude-qa: confirm screen #422 @ 9532c3ab fast lane APPROVE + MERGED (local --no-ff, noreply; only claude-web's notebook conflicted, both kept).
  router.tsx: new page → top, same page (filters in the address) and Back keep their place; plain anchors untouched. `payTruth`/`payMeanwhile` are true.
  q422-1..4 in T-0116 (diff label «بعذر بلا حسم», Link with #, no focus on route change). Reading + CI; no browser. Card stays active (part 3).
- 2026-12-17 claude-backend: part 3, server, built on `task/T-0149-s3-payroll` (on top of #521, which holds the short absence facts). Decisions P1 to P11,
  the upgrade with numbers and the contract for 4b stand above. B20 settled by P8. No migration.
- 2026-12-17 claude-web: part 4b built on `task/T-0149-4b-web`, on top of #525. Decisions W19 to W25 stand above.
- 2026-12-17 claude-backend: q525-1 fixed before the release. A sick leave below full pay that is taken back after the confirmation stays deducted in
  this run as the sheet has it, at the rate of the confirmation; the difference prices the same share. So a difference HR ignores changes no pay,
  and no new question is needed. The same for a holiday entered later on a sick day. Test: `sick_leave_taken_back_changes_pay_only_with_its_difference`.
- 2026-12-17 claude-backend: a fault of part 2b found by the new test: `against_employee` looked at absence, minutes and overtime only, so an unpaid or
  reduced-pay leave approved after the confirmation was shown as not against the employee, and the company setting "never take money back" did not
  stop it. Now a leave counts with what its type pays less (port `AbsenceCalendar::lost_share`, answered by the leave module).
- 2026-12-17 claude-backend: q529-3. Accepting pay that may be given twice now names the list that was seen: `accept_repeats` is its mark, not `true`.
  A colleague's new calculation with other people, reasons or amounts is refused with the new list; the same list keeps its mark.
- 2026-12-17 claude-web: after the review of #529 (APPROVE). q529-3: names, amounts and mark are one list (the mark is read before and after the payslips and must be the same);
  409 CHANGED shows the new list and asks from the start. q529-1: "live" and "no effect" say that recorded differences of earlier months still enter. Also q529-2 (refused while
  the block cannot be read), q529-4, q529-5 (the short absence speaks of the numbers of the confirmed sheet, not of the salary).
- 2026-12-17 claude-backend: #527 (T-0203 with part 3) and main with #528 (0055 to 0058) merged into #525, so "one changed day is settled once" lands with
  part 3. Fixtures of payments and corrections read attendance live (their version from #527). What stands under "For the open payroll PRs" is done.
- 2026-12-17 claude-security: #529 (contains #525 part 3 and #527) reviewed after the qa approvals (repeats_check, lost_share direction,
  q525-1, joining with #528, texts, release note, fixtures): APPROVE (fast lane), merged --no-ff into main (noreply). Parts 3 and 4b are on
  main; #525/#527 closed as contained. Review `reports/security/2026-12-17_claude-security_PR-529_525_527_payroll-from-sheet.md`;
  q525-1, q529-1..5 closed, s529-1..4 in T-0116. Left for claude-orch: the acceptance boxes and the Owner's try, then DONE.
