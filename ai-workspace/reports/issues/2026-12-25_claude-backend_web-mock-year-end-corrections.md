# Issue: web mock misses `corrections` after PR #681 (claude-web zone)

- Raised by: claude-backend, 2026-12-25. Owner of the fix: claude-web (or orch to authorise claude-backend).
- Blocks: PR #681 ci-gate (jobs `node` typecheck and deploy-staging `build`), run 51839396631.

## What
PR #681 adds a required `corrections: LeaveYearEndCorrection[]` to `LeaveYearEndLine` (contract + generated client).
`web/src/mocks/leaveBalanceYearHandlers.ts` (`yearEndLine`, added on main in a89de99c after #681 was branched) builds a
`LeaveYearEndLine` without it, so `tsc` fails on the merge with main:

    src/mocks/leaveBalanceYearHandlers.ts(46,3): error TS2741: Property 'corrections' is missing ...

## Fix (one line)
Add `corrections: [],` to the object returned by `yearEndLine`, on the #681 branch after merging origin/main.
The server always sends the array (empty when the line was never corrected), so the field stays required.
