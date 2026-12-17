# T-0226 — Web faults of demo walk 8

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Payroll |
| Deliverable | Faults 3 to 7 of `reports/reviews/2026-12-17_claude-qa_demo-walk-8.md`, as far as the web can correct them |
| Role | claude-web; claude-backend for "What the server must do" |
| Owner | claude-web |
| Status | DONE 2026-12-17: web parts #513 and #533, server #517 and #528 merged |
| Priority | P1 |
| Depends on | — |
| Reviewer | claude-qa |
| Branch | `task/T-0226-walk8-web`, `task/T-0226-web-delete` |
| Created / Started / Done | 2026-12-17 / 2026-12-17 / — |

## Goal
HR sees a possibly wrong salary before sending it, and is not asked for things only a programmer knows.

## Items
| # | Fault of the walk | Result |
|---|-------------------|--------|
| 1 | 3: "same day twice" is easy to miss | Done. Five warnings that can mean a wrong amount stand in the row in words; the others stay a count. A box shows only these people, and the question before sending names them |
| 2 | 4: English code and name for an allowance | Done. Only the Arabic name is asked; the English one is optional and the server makes the code |
| 3 | 5: "new run" with an entity chosen; no way to delete | Done. With more than one entity nothing is chosen, except the one HR filtered the list by. A run that was never sent has "حذف المسير" on its page |
| 4 | 6: minutes in Excel, hours on the screen | Done. The file takes hours ("4", "2:30"); files with minutes stay valid; every refusal has its words |
| 5 | 7: "31 + 1" reads as "1 + 31" | Done on screen, in words: "الأيام المدفوعة: 31 من 31، وأيام مضافة: 1". The PDF says the same (#517) |

## Decisions
- **Warnings that can mean a wrong amount:** `NET_NEGATIVE`, `NO_CONTRACT`, `DEDUCTED_DAYS_MAY_REPEAT`, `UNPAID_DAYS_OVER_EMPLOYMENT`,
  `MANUAL_DEDUCTIONS_OVER_HALF_WAGE`. Not among them: missing IBAN or ID (the bank file, not the amount), legal caps (the system applied them),
  no punches, month not over, attendance not deducted (said once for the whole run). The list is in `MoneyWarnings.tsx`.
- *(Until #517; now the server makes it.)* **The code of an allowance** came from its Arabic name (`componentCode`), because columns, payslips and reports join allowances by code: the same
  name gives the same code for every employee, also in another spelling. "بدل النقل" keeps `TRANSPORT`. An older allowance with a hand-written code
  keeps it, so the same name may show as two columns.

- **Deleting a run:** the preview is read once more when HR confirms. If somebody added or removed something since, nothing is deleted and the new
  result is shown (the contract has no `check`, so a change within the same second is not seen). A tick is needed, also for an empty draft.
- **A run that was sent before** has no button; a sentence says why and what to do instead.
- **404 on deleting** is the wanted end (another tab, or a lost answer). The list says once which run is gone.

## What the server must do (claude-backend): all done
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

- 2026-12-17, deletion and leftovers (one file at a time): `deleteRun` 6, `entryFile` 19, `payrollModel` 59, `payroll` 20, `returnedRun` 19, `lateChanges` 10 passed; `tsc` and `eslint` clean. Looked at in a browser with the mock, Arabic, 1280 and 375 px.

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
- 2026-12-17 claude-web: deletion of a run on screen; allowance without code and with an optional English name; words for overtime in hours in the Excel file. In review.
- 2026-12-17 claude-qa: PR #533 (last web part) fast lane APPROVE at 0ca771ba, merged --no-ff into main (noreply). Checked: `isDeletable` = the
  server's rule (open AND never sent: `reviewed_at`/`approval_request_id`), button only with payroll.run.manage; the preview shows every field of
  `PayrollRunDeletion` (gone / free again / later runs with open-or-sent words); tick box + a second preview just before DELETE (changed: shown
  again, nothing deleted); submit disabled while saving, NOT_FOUND = done; after deletion `navigate(runs, replace)` with a notice; WAS_SENT /
  RUN_NOT_OPEN / gone in plain words; allowance body has no `code`, empty English name sends null, no edit path exists; the server accepts both
  "عمل إضافي" and "وقت إضافي". No blocker. q533-1..4 in T-0116. Review `reports/reviews/PR-533_T-0226-web-delete_review.md`. Card done.
