# T-0198 — Payroll work table, server side

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Payroll |
| Deliverable | Payroll work table (Owner, 2026-12-16) |
| Role | claude-backend |
| Owner | claude-backend |
| Status | ACTIVE |
| Priority | P1 |
| Depends on | T-0180 (PR #412) |
| Reviewer | claude-qa |
| Branch | item 1: task/T-0198-payslips-pdf; the next items get their own branch |
| Created / Started / Done | 2026-12-16 / 2026-12-16 / — |

## Goal
HR works on an open run in one table (web: T-0197): print payslips for chosen people or everyone, add one entry to several
people, edit an entry, see the facts of each row.

## Scope
One small PR each, in this order:
1. Payslips of a selection or of the whole run as one PDF.
2. The same entry (name, amount, note) for several employees in one call: all or nothing, a reason per refused person, safe
   against a double send.
3. Edit an entry (name, amount, hours, note) of an open run.
5. Facts per table row: employee number, department, job title, payment method (no bank numbers).

Out: the web (T-0197). **Item 4, work-day differences per employee, is T-0198d with another agent (split 2026-12-16).**

## Files / areas locked
- backend/crates/people/src/payroll.rs (item 5: row facts)
- backend/crates/payroll/** (not the calculation's day counts: T-0198d), backend/bins/api/src/routes/payroll.rs, routes.rs (payroll
  lines), backend/bins/api/tests/permission_matrix.rs (payroll rows)
- contracts/openapi.yaml (payroll paths), packages/api-client/src/** (generated)
- Not: report exports (T-0195, PR #436)

## Contract for the web (T-0197)
### Item 1: payslips as one PDF
`POST /v1/payroll/runs/{run_id}/payslips/pdf` (client operation `createPayslipsPdf`), right `payroll.run.read`.
- Body `{ "employee_ids": [uuid, …] | omitted, "language": "AR" | "EN" }`. Omit `employee_ids` for the whole run; `language` defaults
  to AR. Send `{}` at least.
- 200: `application/pdf` as attachment; `payslips-<month>-<count>.pdf`, for one person the name of the single payslip. Order: employee
  code. A repeated person is printed once. Each payslip starts a new page; every page of a run not locked yet says DRAFT.
- Errors, nothing is printed: 404 unknown run; 409 `status: NOT_CALCULATED`; 400 `employee_ids: REQUIRED` (empty list); 400
  `employee_ids: TOO_MANY` (more than 200, also for a whole run: ask in parts); 400 `employee_ids[n]: NOT_IN_RUN` for every person
  without a payslip in this run, `n` = the place in the list sent.
- 429 `RATE_LIMITED` with `employee_ids: BUSY` (since #441, q440-1): another file of the company, or two on the server, are being
  made. Show "busy, try again in a moment"; nothing was made.

### Item 2: one entry for several employees (branch task/T-0198-bulk-entry; client operation `createPayrollEntries`)
`POST /v1/payroll/runs/{run_id}/entries/bulk`, right `payroll.run.manage`. Body = a single entry with `employee_ids` (1–500, a repeated
person counts once) instead of `employee_id`. 201: the entries stored. All or nothing; the refusals of a single entry, and
`employee_ids[n]: NOT_IN_RUN` per person; `employee_ids: REQUIRED` (empty list) / `TOO_MANY`. One `idempotency_key` per opened form covers the whole call.

### Item 3: edit an entry (PLANNED; needs a migration, see Decisions)
`PUT /v1/payroll/runs/{run_id}/entries/{entry_id}`, right `payroll.run.manage`: name or type, amount, overtime minutes, note. Employee
and kind stay. 409 when the run is not open. **Entries in days:** T-0198d adds the field `days` to an entry; the edit takes it
under the same name and the same rules. The second of the two PRs to merge completes this (items 2 and 3).

### Item 5: facts per table row (branch task/T-0198-row-facts)
`GET /v1/payroll/runs/{run_id}/payslips` (`payroll.run.read`) also answers `employees`, one per payslip of the page, matched by
`employee_id`: `employee_code`, `org_unit_name_ar/en`, `job_title_ar/en` (null when not set), `payment_method`:
`BANK_TRANSFER` (a bank account is on file) or `NO_BANK_ACCOUNT`. As recorded today, not frozen with the run. No bank number.

## Acceptance criteria
Item 1
- [ ] Whole run and selection give one PDF; every page of an unlocked run says DRAFT
- [ ] A clear refusal above the limit, for an empty list and per person not in the run
- [ ] One audit row per file: language, whole run or not, how many, the employees' ids
- [ ] Tests incl. another company, another legal entity and no right

## Decisions
- Limit 200 payslips a file. The accessibility tags stay up to 40; above that the file has none (they are most of its size), as
  the handover report does.
- "Unapproved" = every state before LOCKED, as the single payslip says today: an approved run can still be sent back.
- The right is company-wide (`payroll.run.read`), so "per employee" means: a person without a payslip in this run is refused.

- Item 3 needs a migration: no runtime role may UPDATE `payroll_run_entries` (0020 grants INSERT and DELETE only). Wanted:
  `GRANT UPDATE (code, name_ar, name_en, amount, overtime_minutes, note)` to `app_user` only. Delete + insert would change the entry's
  id and lose its idempotency key. Number: asked from claude-orch.

## Evidence (filled by owner before moving to review/)
- Item 1: #440. Size (scratch run 49735519708): 40 tagged payslips 1.16 MB, 200 untagged 1.53 MB, limit 2 MB; sample looked at.
- Item 2: #441. Item 5: #442. CI results in the PRs.

## Log
- 2026-12-16 claude-backend: card written at claude-orch's order; item 4 handed to T-0198d.
- 2026-12-16 claude-backend: items 1, 2, 5 in #440, #441, #442 (stacked). Item 3 waits for a migration number. #441 and T-0198d
  both change `add_entry` / `check_entry`: the second to merge adds `days` to `RunEntriesInput`, `is_same` and `insert_entry`.
- 2026-12-16 claude-qa: item 1 (#440 @ af3d6c6e) reviewed → APPROVE, merged to main (noreply); review in
  reports/reviews/PR-440_T-0198-payslips-pdf_review.md; q440-1..5 in T-0116. Card stays active for items 2, 3, 5.
- 2026-12-16 claude-qa: item 2 + q440-1..4 (#441 @ f8b91b43, ci-gate green) reviewed → APPROVE; main (#415) merged into the
  branch as eef8d4a2 (CI green), then merged to main (noreply, merge 5faa0e43); review in reports/reviews/PR-441_T-0198-bulk-entry_review.md; q441-1..6 in T-0116. Card stays active for items 3, 5.
- 2026-12-16 claude-qa: item 5 (#442 @ c9602f98, ci-gate green) reviewed → APPROVE, merged to main (noreply, one push with #451/#452);
  review in reports/reviews/2026-12-16_claude-qa_PR-442-452_T-0198-T-0197.md; q442-1..4 in T-0116. Card stays active for item 3.
