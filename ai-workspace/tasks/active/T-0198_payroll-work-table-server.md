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

## Evidence (filled by owner before moving to review/)
- Item 1: see the PR.

## Log
- 2026-12-16 claude-backend: card written at claude-orch's order; item 4 handed to T-0198d.
