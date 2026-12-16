# T-0170 — Payroll slice 3: the company's own names and fast entry

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Payroll slice 3 |
| Deliverable | The end result under Goal, usable from start to finish |
| Role | claude-ux (spec) → claude-db → claude-backend → claude-web |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P0 |
| Depends on | T-0150 (tried by the Owner) · T-0180 (free names) · T-0111 last part for the file (not blocking) |
| Reviewer | claude-qa |
| Branch | task/T-0170-company-pay-names-fast-entry |
| Created / Started / Done | 2026-12-15 / — / — |

## Goal
HR adds a deduction called, for example, "Till shortage" to the company's list, uploads one Excel file with the month's thirty entries, and sees each one by that name in the run, the payslip and the reports.

## Scope
In:
- The Owner's answer: HR writes the name freely, adds a note and attaches a file. The free name comes earlier, in T-0180; the file in the last part of T-0111. This card keeps both working in every way of entry.
- Page for the company's names: the 11 listed types and every name written freely so far. Arabic and English name, kind, and for a deduction its legal basis or written consent. Rename, join two that mean the same, stop; a used name is never deleted. No list is needed from the Owner beforehand.
- A free name stays allowed everywhere, also in the Excel file: a new name is shown as "new" in the check before saving.
- Note column in the Excel file; the file itself is added on the entry afterwards.
- Excel entry: template download, check before saving, then a file holding only the rejected rows, each with its reason in Arabic.
- Monthly deduction with start and end month; one month can be changed or skipped. Today only monthly allowances repeat.
- Edit an entry in place before approval.
- The single deductions column opens into absence, loans, penalties, social insurance and other.
- Payroll keys of T-0157: overtime rate, day-wage divisor, lower deduction cap.
- Hardening rows q398-1, q398-2 and q398-3 of T-0116.

Out (do NOT do here):
- Formulas written by the user; accounting codes (slice 5); pay groups.

## Rows closed, and what this card leaves open (2026-12-16)
Closes P6, P9, P11, S9 and S12 of (private: Datropix_HR-private/ai-workspace/plans/2026-12-16_gap-coverage.md). Left open:
- Items by percentage or formula (P12): a line in the roadmap, no card.
- A repeating allowance is entered in the employee's pay tab. The repeating deduction must stand in the same place, beside it,
  so that HR looks in one place. Please do this here.
- Edit of an entry in an open run is built in T-0198 item 3, not here.
- Opening an amount into its parts and choosing columns: T-0201. This card only splits the deductions column.

## Build steps (each part is one agent session, in this order)
| Part | Role | Steps |
|------|------|-------|
| 0 | claude-ux | Spec: list page, where-it-appears preview, upload steps, rejected file. |
| 1 | claude-db | Company pay-type table seeded from the 11 types; recurring lines that can be deductions; update right on entries of an open run. |
| 2 | claude-backend | Contract · types · entry by type id · preview and commit of the file · recurring deductions in calculation · T-0157 payroll keys with today's values as defaults. |
| 3 | claude-web | List in Settings · upload page · in-place edit · split of the deductions column. |

## Files / areas locked
- Hot spots, one card at a time: backend/migrations/<next, reserved by orch>, contracts/openapi.yaml, packages/api-client/src/**
- backend/crates/payroll/**, backend/crates/settingshub/** (payroll keys)
- web/src/modules/payroll/**, web/src/modules/settings/** (one page), their mocks and i18n files

## How an HR person tries it (invented data only)
1. Open the list of names: the ones you typed freely last month are there. Give one its basis and English name, and join two that mean the same.
2. Download the template and fill five rows: one with a wrong employee number, one with a negative amount.
3. Upload: three rows are ready, two are rejected with a reason. Save, then download the rejected file.
4. Open the run: the three entries show your name, and the column total opens into its parts.
5. Add a deduction for three months, then skip the second month.
6. Stop the type: it leaves the choices, and old payslips still show it.

## States and error cases
- Same file uploaded twice: warns about the repeated rows before saving.
- Run already approved or locked: upload refused, with the month named.
- Two types with the same name; a name that matches a calculated line: refused.
- Joined names: open months change, locked payslips keep the name they were printed with.
- Deductions above the cap: the remainder is carried forward and shown, as today.
- Empty file, wrong columns, too many rows: one clear message each, nothing saved.

## To check at the official source
- Which deductions are allowed without written consent, and the caps: R-DD-01 to R-DD-03.
- Overtime base and rate: R-OT-01, R-OT-02. The server refuses a value below the law.

## Acceptance criteria
- [ ] The steps under "How an HR person tries it" pass on the demo, and the Owner says the slice is done.
- [ ] With the default settings, every payslip of the test set equals today's result to the halala.
- [ ] Changing a type name never changes a locked payslip.
- [ ] The rejected-rows file can be corrected and uploaded again without duplicating saved rows (test).
- [ ] Every new company-owned table has RLS and a row in the isolation suite; another company's ids give 404.
- [ ] Contract first, client regenerated, ar / en text in step, mocks answer like the server, phone width works; the module README is updated.

## Evidence (filled by owner before moving to review/)
- Test command + result:
- Screenshots / logs:

## Log
- 2026-12-15 claude-research: card created with the core HR roadmap. Code read at cf7bbbde; nothing built or run.
- 2026-12-15 claude-research: updated with the Owner's answers of the same day.
- 2026-12-16 claude-research: rows and open points added at claude-orch's order. The card was started on 2026-12-16 (branch task/T-0170-entries-excel)
  and does not wait for T-0150; its header is updated on that branch.
