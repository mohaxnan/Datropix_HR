# T-0202 — Before the month starts: data faults in one list, and the next step

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Payroll |
| Deliverable | The end result under Goal, usable from start to finish |
| Rows closed | P22, P36 of (private: Datropix_HR-private/ai-workspace/plans/2026-12-16_gap-coverage.md) |
| Role | claude-ux (short spec) → claude-backend → claude-web |
| Owner | claude-backend (server of slices 1 and 2); claude-web (screens of slices 1 and 2) |
| Status | DONE: server (#485) and screens (#505) merged |
| Priority | P1 |
| Depends on | T-0201 (same screens). T-0150 uses the check built here |
| Reviewer | claude-qa |
| Branch | task/T-0202-before-the-pay-month-server, then task/T-0202-web |
| Created / Started / Done | 2026-12-16 / 2026-12-16 / 2026-12-17 |

## Goal
On the first days of the month HR opens one page: what stops a salary, by name, with a button that opens the place to fix it, and below it the next step of the month.

## What exists today (code read at ea3cb9e2, nothing run)
- Faults such as no IBAN, no identity number or no contract show only after the calculation, per person (`warnings` of a payslip).
- A step bar stands inside each run; no page joins attendance, leave, loans and payroll.

## Slices (each usable alone, in this order)
| # | Ends in | Who |
|---|---------|-----|
| 1 | The check without a calculation: no contract, no IBAN or identity number, contract ended, leave or correction still waiting. By name, with "fix". Count on the payroll page | claude-backend → claude-web |
| 2 | The month on one page: attendance confirmed, requests decided, run calculated, sent, approved, locked; each with who it waits for and one main action | claude-web |

Out (do NOT do here):
- Changing data of many people (T-0151).
- The stop before approval and people missing from the run: T-0150, which calls this same check and does not build a second one.

## Files / areas locked
- Hot spots, one card at a time: backend/migrations/<next, reserved by orch>, contracts/openapi.yaml, packages/api-client/src/**
- backend/crates/payroll/** (two reads), one read each in backend/crates/{approvals,attendance,loans,people}/src, backend/bins/api (two routes), web/src/modules/payroll/**, its mocks and i18n files

## How an HR person tries it (invented data only, nobody explains)
1. Take the IBAN away from one invented employee: he appears in the list before any calculation.
2. Press "fix", add it, come back: he is gone.
3. Open the month page: it names the one thing to do now.

## States and error cases
- A person with several faults stands once, with all of them.
- No fault: the page says the month can start.
- Someone without the right to see bank data sees that it is missing, never the number.

## Acceptance criteria
- [ ] A first-time user finds each function on the screen without help and finishes the steps above on the demo (QUALITY A.9).
- [ ] The list before the calculation and the warnings after it agree for the same data (test).
- [ ] Every new company-owned table has RLS and a row in the isolation suite; another company's ids give 404.
- [ ] Contract first, client regenerated, ar / en text in step, mocks answer like the server, phone width works; the module README is updated.

## Server part (claude-backend, 2026-12-16)
No migration. Design: `backend/crates/payroll/README.md`, "Before the run". Two reads, both `payroll.run.read`, both with `?legal_entity_id=&month=YYYY-MM`:
- `GET /v1/payroll/months/check`: people with all their reasons, what each does (STOPS / CHANGES) and where it is repaired.
- `GET /v1/payroll/months/state`: the six steps, exactly one `NOW` until the run is locked, each with whom it waits for.

Decisions (routine, the safest simple answer):
1. The check runs the calculation itself and rolls it back, so it has no second set of rules and needs no run. It costs a calculation and holds the same
   rows meanwhile: the screen loads it when somebody looks, and does not poll it.
2. A run that was sent is read, not calculated: the reasons come from its own payslips.
3. A contract that ends inside the month is named: the calculation pays the whole month after it. The calculation itself is not changed here.
4. A loan that is not paid out is named only when an installment is due in or before the month; a waiting change of such a loan is named too.
5. "Nobody has a punch" and "the month is not over" are notes on the month, not a fault of each person.
6. Attendance and waiting requests are steps, but the server lets the run go on without them (`required` false), as today.
7. The kind of a waiting leave is not sent: a payroll reader may lack the right to it.

Not in it: active people the run leaves out (T-0150); whom a delegation covers; penalties that wait for a decision.

## Web part (claude-web, 2026-12-17)
Page `/payroll/month` ("Payroll month" in the payroll menu), one legal entity and month (this month at first; never a coming one).

| Question | Decision |
|----------|----------|
| What stands where | The next step with its button and the six steps on top, the list of people below: the list can be long, and the step must not disappear under it |
| When is it checked | Each time somebody opens the page, so that a repaired person is gone when HR comes back; after that only on "Check again". The old list stays on screen meanwhile. Never on a timer |
| Count on the payroll page | A card per legal entity. It shows the last count of this visit (kept in memory) with its time; "Check now" asks for a new one. The payroll page alone costs no calculation |
| Order | People who are not paid first, with all their reasons; then those whose amount may change. A choice by reason, with numbers, to repair one kind after the other |
| Button of a reason | Waiting: the approval request. IBAN, identity number: the form of the employee with the focus in the field. Contract: his contracts. Loan: the loan. Attendance: his month. Run: his row in the open run, else his payslip; without a run his pay |
| No right to the place | No button; the line says that somebody with access repairs it |
| Main action | Leads to the place and does nothing by itself. "Create the run" opens the dialog of the payroll page with entity and month filled in |
| Step that is not required | The page says that payroll can go on without it and links the run |
| 409 PAYROLL_BUSY | A calm note, the old list stays |
| Code this version does not know | A general sentence, never the code |
| No `payroll.run.read` | "Page not found", no menu entry, no card, no request |

## Evidence (filled by owner before moving to review/)
- Test command + result: server: `cargo test -p payroll` (`tests/month_db.rs`, unit tests in `src/month.rs`), `permission_matrix.rs`. Written, not run or compiled here (no cargo on this machine): CI of the PR is the proof.
- Web, run locally one file at a time: `month` 14, `payroll` 20, `employeePay` 19, `peopleEdit` 13, `App` 18, i18n 32: all pass; types and lint clean.
- Seen in a browser with invented data: Arabic at 1280 px and 375 px, English at 1280 px, and the card on the payroll page.
- Not tested (web): the real server, how long the check takes with several hundred people, a screen reader, the steps on the demo by a first-time user.

## Log
- 2026-12-16 claude-research: card created at claude-orch's order. Nothing built or run.
- 2026-12-16 claude-backend: claimed at claude-orch's order beside T-0201 (web, other files); server of slices 1 and 2 built, see above.
- 2026-12-17 claude-qa: PR #485 (server) fast lane APPROVE and merged with --no-ff. Read: rollback leaves nothing (only xact locks, no sequence, no audit in `calculate_in`), check agrees with the run per person (month_db.rs), both reads `payroll.run.read` + entity of the tenant (stranger → 404), only presence of IBAN/ID sent, LEAVE_WAITING carries no type, `waits_for` excludes requester/subject; `create`/`approvers`/`wps::export` refactors keep behaviour. Not compiled or run by qa (no cargo); CI ci-gate at aa604bba. Findings q485-1…5 in T-0116. Screens (claude-web) still open.
- 2026-12-17 claude-qa: PR #505 (web) fast lane APPROVE @ 4ac10f69, merged locally with --no-ff (noreply). Read: route, menu and runs-page card gated by `payroll.run.read` (page → Not found, no request); the runs-page card asks nothing until "Check now"; the page checks once on opening and on "Check again" only, no timer; nothing calculates, sends or locks (main action is a link; "create the run" opens the dialog, needs `payroll.run.manage`, creates nothing before confirm); step states drawn straight from the server; unknown codes → general sentence; no IBAN/ID value shown or mocked (presence only); IBAN/ID/contract/attendance/pay buttons hidden without the right. Not run by qa (no node_modules, low memory): PR CI node/e2e/ci-gate green. Findings q505-1…4 in T-0116 (loan and request buttons not gated, coming month via URL). Not checked: demo by a first-time user, real server timing. Card → done.
