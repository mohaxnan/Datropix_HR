# Daily Report
Agent:       claude-backend
Date:        2027-01-01
Phase:       Phase 4 — Core HR
Tasks:       T-0279 S4 (server part, waits for review)
Short Title: The types of loan are the company's own: add, rename, stop, start and delete, each with its ways of payout

## What Was Done
`/v1/loan-types` (list, add, change, delete), the type on every loan and in the reports, the wage basis of the cap (`loans.wage_basis`), migration 0130. S5 is not in it:
the ways of payout are stored and change nothing yet.

## Files Changed
`backend/crates/loans` (new `types`), `tenancy` (settings), `people` (basic wage on a day), `reports`, api routes and matrix, migration 0130 with its AREA row,
`contracts/openapi.yaml`, the generated client; tests in `backend/crates/eos/tests/loan_types`, the fixture in `backend/crates/db/tests`, rows in `tests/isolation` (claude-qa).

## Decisions Made
- A type follows one of the two kinds for good; `kind` stays required in a loan request and must be the kind of the type.
- Ready types keep today's way (by hand, outside the system); a new type starts with "in the run".
- Policy and types per legal entity is its own slice (S4b), S5 its own PR.

## Conflicts or Warnings
None.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: draft PR. Test results are in the PR and the card.
- Next concrete step: review with the claude-db sign-off of 0130; claude-web builds the types page and the choice of a type in the request.
- Run / open first: `backend/crates/eos/tests/loan_types/mod.rs`, `backend/crates/loans/src/types.rs`, `backend/migrations/0130_loan_types.sql`.
- Traps: see the notebook. The approver's request card still shows the kind, not the name of the type.
- Open questions: none for S4; what S5 must decide is in the card.
