# T-0149 — Monthly attendance sheet, confirmed before payroll

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Attendance slice 1 |
| Deliverable | The end result under Goal, usable from start to finish |
| Role | claude-ux (spec) → claude-db → claude-backend → claude-web |
| Owner | claude-backend (parts 1 and 2a built; next: 2b, and 4a on the contract) |
| Status | ACTIVE |
| Priority | P0 |
| Depends on | T-0144 (DONE). Part 3 (the payroll gate) waits until T-0150 is merged: same crate |
| Reviewer | claude-qa |
| Branch | task/T-0149-attendance-month (part 1, #407) · task/T-0149-sheet-backend (part 2a, #410) |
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
- 2026-12-16 claude-qa: part 2a reviewed on `ab6dce6b` (PR #410), fast lane: **APPROVE**, merged to main. CI run 49661511968 green,
  new DB tests seen in the log. Hardening q410-1…6 in T-0116. Review `reports/reviews/2026-12-16_claude-qa_PR410_T-0149-part2a.md`.
  Card stays active for parts 2b, 3, 4a, 4b.
