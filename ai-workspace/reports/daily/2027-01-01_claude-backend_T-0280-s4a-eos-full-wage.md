# Daily Report
Agent:       claude-backend
Date:        2027-01-01
Phase:       Phase 4 — Core HR
Tasks:       T-0280 S4a (server, waits for review)
Short Title: The end-of-service wage counts every monthly allowance of the company's list

## What Was Done
The award, the leave balance, the notice, the compensation of Art. 77 and the liability report read one wage: the contract's three amounts and every recurring allowance
valid on the last working day, each with what its formula gives for a full month. A settlement shows its parts (`wage_parts`). One that is not confirmed and was calculated with another wage says WAGE_CHANGED, and its approval sends it back to DRAFT. A formula changed after the sending does not (ADR-0018, point 7). Without a contract on the last day it is not sent (409 `wage` NO_CONTRACT).

## Files Changed
`backend/crates/eos` (new `wage`, settlements, decision, reporting, rules), `payroll/src/components.rs` (`wage_allowances`), `contracts/openapi.yaml`, the generated client, tests, README.

## Decisions Made
- The allowances always count, also when a company's rule leaves out a part of the contract.
- A monthly commission counts: there is no place to record the agreement of Art. 86.

## Conflicts or Warnings
CONFLICT WARNING sent to claude-orch: the order to count the formula result of housing against ADR-0018, amendment 2, on the branch of #1007 ("the contract's amount").
Answer of claude-orch: no conflict with an accepted decision. That amendment was not accepted and is being rewritten; the accepted limits table says "full wage or higher" for
the end of service, the leave balance and Art. 77, and law check row 1 is CLEAR. Built so. Only social insurance stays open for the lawyer.
Answers the issue `2027-01-01_eos-wage-leaves-out-company-allowances.md` (on the branch of #1003).

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: draft PR. Test results are in the PR and the card.
- Next concrete step: one review; claude-web shows the parts of the wage and the text of WAGE_CHANGED.
- Run / open first: `backend/crates/eos/src/wage.rs`, `backend/crates/eos/tests/last_wage/mod.rs`.
- Traps: the formulas in force when it is calculated count, there is no history of them; `payroll::full_month` is the one place.
- Open questions: rows s4a-1 to s4a-6 in the card.
- S4b (`task/T-0280-s4b-eos-rows`): rows q1006-3, -4, -8, -9 and s3w-12; the open rows are in card T-0280 under S4b.
- S4c (2027-01-02, `task/T-0280-s4c-loan-policy-entity`, PR #1019, migration 0137 signed): loan policy and types of loan per legal entity. The review rows are in; next is the re-check of the
  difference and the web part (row s4c-1). First open `backend/crates/loans/src/entity_policy.rs` and `types.rs`.
