# T-0202 — Before the month starts: data faults in one list, and the next step

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Payroll |
| Deliverable | The end result under Goal, usable from start to finish |
| Rows closed | P22, P36 of (private: Datropix_HR-private/ai-workspace/plans/2026-12-16_gap-coverage.md) |
| Role | claude-ux (short spec) → claude-backend → claude-web |
| Owner | claude-backend (server of slices 1 and 2); the screens: claude-web, not claimed yet |
| Status | ACTIVE: server merged (#485), screens open |
| Priority | P1 |
| Depends on | T-0201 (same screens). T-0150 uses the check built here |
| Reviewer | claude-qa |
| Branch | task/T-0202-before-the-pay-month-server |
| Created / Started / Done | 2026-12-16 / 2026-12-16 / — |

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

## Evidence (filled by owner before moving to review/)
- Test command + result: server: `cargo test -p payroll` (`tests/month_db.rs`, unit tests in `src/month.rs`), `permission_matrix.rs`. Written, not run or compiled here (no cargo on this machine): CI of the PR is the proof.
- Screenshots / logs:

## Log
- 2026-12-16 claude-research: card created at claude-orch's order. Nothing built or run.
- 2026-12-16 claude-backend: claimed at claude-orch's order beside T-0201 (web, other files); server of slices 1 and 2 built, see above.
- 2026-12-17 claude-qa: PR #485 (server) fast lane APPROVE and merged with --no-ff. Read: rollback leaves nothing (only xact locks, no sequence, no audit in `calculate_in`), check agrees with the run per person (month_db.rs), both reads `payroll.run.read` + entity of the tenant (stranger → 404), only presence of IBAN/ID sent, LEAVE_WAITING carries no type, `waits_for` excludes requester/subject; `create`/`approvers`/`wps::export` refactors keep behaviour. Not compiled or run by qa (no cargo); CI ci-gate at aa604bba. Findings q485-1…5 in T-0116. Screens (claude-web) still open.
