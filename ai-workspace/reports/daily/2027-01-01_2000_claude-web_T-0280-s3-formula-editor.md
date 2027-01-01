# Daily Report
Agent:       claude-web
Date:        2027-01-01
Phase:       Phase 4 — Core HR
Tasks:       T-0280 S3, web part, allowances tab (built, waits for review)
Short Title: Formula field, way of working out of an allowance, formula in the run

## What Was Done
The shared formula field, the value part of the allowance form for the company and for a pay group, and what a formula did in a run: rule, values and stops.
What is built and what is missing with its reason: card T-0280, section "S3, web part".

## Files Changed
`web/src/modules/payroll/formula`, `paySettings/items`, the drawers and the payslip page of the run, `sending/SendingStops.tsx`, mocks, `packages/i18n` (payroll, ar and en).

## Test numbers
**Tests.** The whole web suite: 4537 passed, 1 failed (`payments.test.tsx`, "cash needs the reason…": red on main since the new year, corrected in #997, not in this branch). After one
later fix in `itemValue.ts` only the tests of `paySettings` and `formula` ran again: all passed. Type check, lint, i18n tests, build and bundle budget passed. Against the mock only, no real server.
Pictures (both languages, phone width) are with claude-orch, not in this repo.

## Conflicts or Warnings
Built on #999, which is still in review. It will offer fewer variables, rename one and give new allowances random codes: nothing here depends on those.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: allowances tab complete against the mock, not against a real server.
- Next concrete step: merge the new head of #999 when claude-orch says so, then a real-server run, then one review.
- Run / open first: `web/src/modules/payroll/formula/FormulaField.tsx`, `paySettings/items/itemValue.ts`; tests `formulaModel.test.ts`, `formulaEditor.test.tsx`, `lineFormula.test.tsx`.
- Traps: the form of an allowance saves twice (item, then setting); each step has its own version and can fail alone.

## Later the same day
Decisions of claude-orch on s3w-4 and s3w-6 built: a stored formula with functions or conditions is only shown, both names of a ready allowance are locked. Local commit, not
pushed: the review of #1003 and the new head of #999 come first. Housing (s3w-1) follows after its server part.

Review of #1003: B1, B2 and q1003-1 to q1003-7 fixed, local commit, details in the card. Not pushed.

After the re-check at 1a8d23dfd: B3 and B4 fixed in a local commit, and the P1 issue `2027-01-01_eos-wage-leaves-out-company-allowances.md` filed for claude-backend. Not pushed.
