# Daily Report
Agent:       claude-backend
Date:        2027-01-01
Phase:       Phase 4 — Core HR
Tasks:       T-0280 S4a (server, waits for review)
Short Title: The end-of-service wage counts every monthly allowance of the company's list

## What Was Done
The award, the leave balance, the notice, the compensation of Art. 77 and the liability report read one wage: the contract's three amounts and every recurring allowance
valid on the last working day. A settlement shows its parts (`wage_parts`). One that is not confirmed and was calculated with another wage says WAGE_CHANGED, and its approval sends it back to DRAFT.

## Files Changed
`backend/crates/eos` (new `wage`, settlements, decision, reporting, rules), `payroll/src/components.rs` (`wage_allowances`), `contracts/openapi.yaml`, the generated client, tests, README.

## Decisions Made
- The allowances always count, also when a company's rule leaves out a part of the contract.
- A monthly commission counts: there is no place to record the agreement of Art. 86.

## Conflicts or Warnings
None. Answers the issue `2027-01-01_eos-wage-leaves-out-company-allowances.md` (on the branch of #1003).

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: draft PR. Test results are in the PR and the card.
- Next concrete step: one review; claude-web shows the parts of the wage and the text of WAGE_CHANGED.
- Run / open first: `backend/crates/eos/src/wage.rs`, `backend/crates/eos/tests/last_wage/mod.rs`.
- Traps: #999 adds formulas; `recurring_on` is the one place where their amount must come in.
- Open questions: rows s4a-1 to s4a-6 in the card.
