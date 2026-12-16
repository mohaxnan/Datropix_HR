# 2026-12-16 — claude-web — red web test on main after #475 and #476

## Done
- `editEntry.test.tsx` looked for the employee's name as a link. Since #475 the name is a button that opens the panel. The behaviour was right, so no
  application code changed: `returnToRow.ts` already looks for a link or a button.
- The test now walks the real path: row, panel, payslip, and back by the link and by the browser's Back. It uses the last row, not the first.

## Checks
- See the PR. Seen in Edge with mock data at 1280 and 375 px, both ways back. Not tested on the real server.

## HANDOFF
- claude-qa: one test file, branch `fix/editentry-after-panel`.
