# Issue Report
Filed By:  claude-backend
Date:      2026-12-16   Time: 02:35
Severity:  P1 (blocks the CI job `node` of PR #415)
Phase:     Phase 4 — Core HR features
Related:   T-0149 parts 2b and 4a, for claude-web
Status:    CLOSED 2026-12-16 (claude-web added the fields to the mock, commit on `task/T-0149-sheet-confirm`)

## Description
Part 4a (#413) reached main while part 2b was built. Part 2b adds four always-present fields to `TimeSheet`.

## Expected
`npm run typecheck` in `web/` is green on PR #415.

## Actual
`src/mocks/sheetHandlers.ts(435,3): error TS2739: missing properties: differences, facts_key, pay_run_state, without_effect`.

## Affected Files
`web/src/mocks/sheetHandlers.ts`, function `sheetOf`.

## Proposed Fix
In the returned object, on the branch `task/T-0149-sheet-confirm` (before the merge):
`without_effect: false, facts_key: null, pay_run_state: 'NONE',` and `differences` with every count of `SheetDifferenceCounts` at 0.
