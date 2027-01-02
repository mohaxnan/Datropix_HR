# T-0284 — Exemption from attendance deductions alone

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR (parity slices) |
| Deliverable | An employee can be exempt from deductions while his attendance and overtime still count |
| Role | claude-backend → claude-web |
| Owner | claude-backend |
| Status | IN_PROGRESS |
| Priority | P1 |
| Size | M |
| Depends on | — |
| Reviewer | claude-qa |
| Branch | task/T-0284-exempt-deductions-server |
| Created / Started / Done | 2027-01-02 / 2027-01-02 / — |
| Source | Build sheet of the pay group settings (private, with claude-orch) |

## Goal
A company can say of an employee: his attendance is recorded and judged as for everybody, and the run takes nothing for it. Today the only exemption leaves
the day unjudged, so the exempt employee also loses his overtime, except for work on a public holiday when his schedule counts overtime. That one stays, as a second choice with its own clear name.

## Scope
- In: a third kind of special case, `deduction_exempt`, beside `punch_exempt` and `ramadan_reduced`, with dates and a reason.
- In: the sheet, the confirmed sheet, the run, the pay estimate and the settlement treat it in the same way.
- In: adding and ending the exemption for several employees in one request.
- In: web: the tab of exempt employees offers the two kinds by name, this one first; the page of special cases and the employee's own sheet show which one holds.
- In: the list of today stops at 1,000 rules, ended ones included. The page reads the new filter; until then it gets a line when exactly 1,000 come back.
- Out: exemption by department or job title; exemption from one sort of deduction only.

## Contract draft
`EmployeeRuleDetails` gets `deduction_exempt: boolean` (default false; older clients keep working). At least one of the three is true, else 400 as today.
`deduction_exempt` together with `punch_exempt` over the same days: 400 `EXEMPTION_TWICE`, because the second already holds the first.

| Call | What |
|---|---|
| `GET`, `POST`, `PUT`, `DELETE /v1/time/employee-rules` | as today, with the new field; list rows also carry `org_unit`, `job_title`, `work_location` |
| `POST /v1/time/employee-rules/batch` | `{ employee_ids[1..200], rule }` → one answer per employee: created, or the code of its refusal. One refusal does not stop the others |
| `GET /v1/time/employee-rules?effective_on=&kind=` | who is exempt on a day, by kind, filtered on the server and paged |

The day of a sheet keeps its result (late, early leave, absent, missing punch) and carries `deduction_exempt: true`. Read `time.attendance.read`, change
`time.exemption.manage`; a day before today also needs `time.roster.change_past`; 409 `SHEET_CONFIRMED` as today.

## Effect on pay
- Late, early leave, absence and missing punch of an exempt day: 0. The run shows the minutes and days with amount 0 and the word "exempt", so the reader sees why.
- Overtime of an exempt employee is paid. This is the difference from the present exemption.
- Unpaid leave is no attendance deduction: it is still taken.
- Nobody's pay changes on the day this arrives: rules that exist today stay `punch_exempt`.
- A change marks every run of the month that was not sent for a new calculation. A confirmed or sent month keeps what it had; a difference goes the way of later corrections.

## Files / areas
- backend: `attendance` (rules, sheet, confirmed facts), `payroll` (run, estimate, settlement), migration for the column, OpenAPI
- web: `modules/payroll/paySettings`, `modules/time/SpecialCasesPage.tsx`, i18n

## Acceptance and tests
- [ ] An employee with lateness, an early leave, an absence, a missing punch and two hours of overtime in one month: exempt → only the overtime changes his pay; not exempt → all five.
- [ ] The same month with `punch_exempt` → no overtime, except for work on a public holiday when his schedule counts overtime, as today.
- [ ] A rule that starts or ends in the middle of the month exempts only its own days.
- [ ] The estimate, the run and the settlement give the same amount for the same days.
- [ ] Batch: 3 employees, one of them outside the caller's scope → two created, one refused, and the answer names him by id only.
- [ ] Tenant isolation on the new column and the batch; the permission matrix has the new call.
- [ ] Web: both kinds read differently in Arabic and English, and the first says that overtime stays.

## Open questions
- Does a warning or penalty under the discipline rules still count the lateness of an exempt employee? Proposal: no proposal is made for an exempt day, the record stays.
- Should an exempt employee be told on his own sheet? Proposal: yes, one line.

## Related
T-0144, T-0280, T-0289 (ending an exemption)

## Hand-off (always current)
Server part, draft PR on `task/T-0284-exempt-deductions-server`, with main 7fe10bbb7 (#1021) merged, and with the `attendance/src` part of T-0289 (#1027) taken over unchanged.

- Done: contract and generated client; migration 0143 and its row; attendance, payroll, reports, api; tests (`attendance/tests/employee_rules_db.rs`, two
  tests and one addition in `payroll/tests/sheet_pay_db.rs`, matrix rows); READMEs. 0143 is signed: the file is not touched any more.
- Done after the reading of #1032, each with a test:
  - q1032-1: a change without `deduction_exempt` keeps what the rule has; the special cases page shows and sends it (third badge and checkbox,
    one exemption takes the place of the other, texts for the refusals in both languages).
  - q1032-2: writers of one employee's rules wait for each other. q1032-3: with hours per week the changed days go to the end of the week.
  - q1032-4: 403 `OWN_RECORD` for both exemptions in create, change, delete, batch and end, except the account owner.
  - q1032-5: the five tests. For #1021: a sent run of a sheet without `switches` is refused at the lock.
- **Nothing is compiled or run yet**, neither Rust nor web.
- Next: first build and tests of attendance, payroll, reports, api (slot from claude-orch), clippy, contract check against the server, web typecheck and
  `schedule.test.tsx`. Then the tab of exempt employees in the pay settings (claude-web), which still offers `punch_exempt` only.
- When #1027 lands first: its tests of T-0289 need `deduction_exempt: false` in their rules; `attendance/src` is the same on both sides.

Decided while writing the contract:
- Ending several at once is its own call, `POST /v1/time/employee-rules/end` `{ rule_ids[1..200], effective_to }`; it never makes a rule longer.
- The run says it in `attendance.exempt` of the payslip: days, absence, minutes and missing punches that cost nothing.
- On an open sheet the absence and the missing punch of an exempt day are settled: nobody is asked about them and they do not hold the confirmation.
- Discipline: no code reads attendance today to propose a penalty, so nothing is to be switched off there.
- A change of any special case marks the calculated runs of its days, also the two kinds of today: until now nothing told HR that such a run was old.
- A sent run that takes attendance live (no sheet) is stopped at the lock with `INPUTS_CHANGED`, as after every other change of attendance. Only a confirmed
  sheet keeps its month.
- The settlement of a leaver reads no attendance today; his last month is paid by the run.

## Web part (claude-web), branch `task/T-0284-exempt-deductions-web`
- 2027-01-02: claimed, on 5e129d94e. Files: `payroll/paySettings/exempt/**`, the sheet, board and payslip screens, `mocks/scheduleHandlers.ts`. `SpecialCasesPage.tsx` stays with the server branch.
  - Written, not run: the tab with both kinds (column, filter, what each does, choice when adding), the batch calls, the list by kind with its cursor.
  - Next: place names in the mock rows, tests of the tab, what the sheet, the board and the payslip say on exempt days, pictures. Paused for the review of #1029.
  - Handoff 2027-01-02 (weekly limit): **this branch does not compile yet.** Typecheck fails in `mocks/scheduleHandlers.ts` 180-182 (employees have no unit, position or place names: take them from the units, the job data and the places) and in `time/sheet/confirmModel.ts` 79-80 (`deduction_exempt_days` may be absent). No test, lint or build was run.
  - In `exempt.test.tsx` the single calls become `/batch` and `/end`, and nobody is signed in as the first employee (OWN_RECORD). To add: kind, filter, OWN_RECORD, more than one page.
  - Exempt days still to be said in: `DayStatusBadge`, `ItemRow` and `sheetModel.actionsOf`, `SheetTotalsList`, `MyMonthSheet`, the board row, `payroll/AttendanceFacts.tsx`.
