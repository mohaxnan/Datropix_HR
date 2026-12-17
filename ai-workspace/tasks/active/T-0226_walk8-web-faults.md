# T-0226 — Web faults of demo walk 8

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Payroll |
| Deliverable | Faults 3 to 7 of `reports/reviews/2026-12-17_claude-qa_demo-walk-8.md`, as far as the web can correct them |
| Role | claude-web; claude-backend for "What the server must do" |
| Owner | claude-web |
| Status | ACTIVE: web part merged (#513, claude-qa APPROVE 2026-12-17). Open: "What the server must do" 1–4 (claude-backend) |
| Priority | P1 |
| Depends on | — |
| Reviewer | claude-qa |
| Branch | `task/T-0226-walk8-web` |
| Created / Started / Done | 2026-12-17 / 2026-12-17 / — |

## Goal
HR sees a possibly wrong salary before sending it, and is not asked for things only a programmer knows.

## Items
| # | Fault of the walk | Result |
|---|-------------------|--------|
| 1 | 3: "same day twice" is easy to miss | Done. Five warnings that can mean a wrong amount stand in the row in words; the others stay a count. A box shows only these people, and the question before sending names them |
| 2 | 4: English code and name for an allowance | **Half.** No code is asked. **The English name is still required**: the server refuses an allowance without it ↓ |
| 3 | 5: "new run" with an entity chosen; no way to delete | **Half.** With more than one entity nothing is chosen, except the one HR filtered the list by. The form says that a run cannot be deleted. **There is no call to delete one** ↓ |
| 4 | 6: minutes in Excel, hours on the screen | **Open.** The server reads whole minutes only ↓. Until then the form and the refusal say how to convert: 2:30 = 150 |
| 5 | 7: "31 + 1" reads as "1 + 31" | Done on screen, in words: "الأيام المدفوعة: 31 من 31، وأيام مضافة: 1". **The PDF still has "31 + 1"** ↓ |

## Decisions
- **Warnings that can mean a wrong amount:** `NET_NEGATIVE`, `NO_CONTRACT`, `DEDUCTED_DAYS_MAY_REPEAT`, `UNPAID_DAYS_OVER_EMPLOYMENT`,
  `MANUAL_DEDUCTIONS_OVER_HALF_WAGE`. Not among them: missing IBAN or ID (the bank file, not the amount), legal caps (the system applied them),
  no punches, month not over, attendance not deducted (said once for the whole run). The list is in `MoneyWarnings.tsx`.
- **The code of an allowance** comes from its Arabic name (`componentCode`), because columns, payslips and reports join allowances by code: the same
  name gives the same code for every employee, also in another spelling. "بدل النقل" keeps `TRANSPORT`. An older allowance with a hand-written code
  keeps it, so the same name may show as two columns.

## What the server must do (claude-backend)
1. **Allowance (`PayComponentInput`):** `name_en` optional, the Arabic name is shown where it is missing (as for names of entries). `code` optional:
   the server gives the code the company already uses for that name, else a new one. Then the web sends neither and `componentCode` goes.
2. **Delete a run:** `DELETE /v1/payroll/runs/{run_id}`, right `payroll.run.manage`, audited. Only `DRAFT` and `CALCULATED`, and never sent for
   approval; otherwise 409 `status`. Its entries and their files go with it, so the answer before it must let the screen name how many. No call exists today.
3. **Excel, overtime in hours:** a column "ساعات العمل الإضافي" that takes what the screen takes ("4", "2:30") and a time cell of Excel. Old files with
   the minutes column stay valid; both filled in one row is refused. The word of the kind in the template becomes "عمل إضافي" (it is understood
   already), and the reasons in the file of refused rows follow. Then the web changes its texts under `excel`.
4. **Payslip PDF** (`days_paid` in `payslip_pdf.rs`): the same words as on screen, "31 من 31، وأيام مضافة: 1" / "31 of 31, plus days added: 1".
   It needs no direction marks then.

## Files / areas locked
- `web/src/modules/payroll/` `MoneyWarnings.tsx`, `WorkDays.tsx`, `PayTab.tsx`, `PayrollRunsPage.tsx`, `payrollModel.ts` (allowances), and in
  `PayrollRunPage.tsx` the name cell, the filter boxes and the send question; `packages/i18n/locales/*/payroll.json`

T-0202 (#505) changed the line beside the preselected entity in `PayrollRunsPage.tsx`: merged in, both kept.

## How an HR person tries it (invented data only)
1. Give somebody one day of unpaid leave and take one day off by hand, calculate: his row says that the same day may be deducted twice. Press send:
   he is named before the confirmation.
2. Add an allowance to an employee: only names, amount and dates are asked.
3. Press "new run": choose the entity yourself.

## Evidence
- Run locally, one file at a time: payroll `payrollModel` 59, `editEntry` 15, `payroll` 20, `lateChanges` 10, `employeePanel` 5, `runTable` 13, `entryFile` 18, `tableView` 10, `employeePay` 19, `runSelection` 17, `freeNames` 15, `cellEntries` 6, `returnedRun` and `packages/i18n`: passed. `tsc` clean; `eslint` clean on payroll.
- Looked at in a browser with the mock, Arabic: run table and "new run" and send question at 1280 px, run table at 375 px. No sideways scrolling.

## Not tested
- The real server; English by eye; the allowance form by eye; the other questions at 375 px.

## Log
- 2026-12-17 claude-web: created and claimed on claude-orch's order; web part built, in review.
- 2026-12-17 claude-qa: PR #513 fast lane APPROVE at b44cd3ab (records/qa-walk8 inside), merged --no-ff into main (noreply). Checked: the five
  codes against every warning the server writes (runs.rs, calc.rs: ten codes; NO_IBAN/NO_ID_NUMBER/NET_ZERO are month checks, not payslip
  warnings); the send question only adds a list, the button and the count stay; `componentCode` stable and valid for the server pattern,
  `TRANSPORT` is not reserved on the server; nothing preselected with several entities; `days_paid` includes the days added, so paid − added
  is right. No blocker. q513-1..3 in T-0116. Card moved to active/ for the server part. Review
  `reports/reviews/2026-12-17_claude-qa_PR-513_T-0226.md`.
- 2026-12-17 claude-backend: server points 1, 3 and 4 in PR #517 (no migration): `code` and `name_en` of an allowance optional; Excel column
  "ساعات العمل الإضافي (مثل 2:30)", problems under `overtime_hours`; the PDF says the added days in words. The contract for the web is in the PR.
- 2026-12-17 claude-backend: server point 2 in PR #519 (migration 0058, 0059 before the merge, signed by claude-db): `GET /v1/payroll/runs/{run_id}/deletion` says what would go,
  `DELETE /v1/payroll/runs/{run_id}` does it; only a run that was never sent.
  With #516 (payslip corrections) joined on `integration/0055-0058`: the people with correction lines count as freed, the preview has `corrections`.
- 2026-12-17 claude-qa: PR #517 (server points 1, 3, 4) fast lane APPROVE at 6425c710, merged --no-ff into main (noreply). Review
  `reports/reviews/2026-12-17_claude-qa_PR-517_T-0226.md`; q517-1..4 in T-0116. Point 2 (delete a run) still open.
- 2026-12-17 claude-security: integration PR #528 (0055-0058) reviewed: APPROVE (fast lane), merged --no-ff into main (noreply). Point 2
  (delete a never-sent run, #519, 0058) is on main, with corrections given back (cb3d42f4). q528-1 in T-0116.
