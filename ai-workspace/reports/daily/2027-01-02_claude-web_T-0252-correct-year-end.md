# Daily Report
Agent:       claude-web
Date:        2027-01-02
Phase:       Phase 4 — Core HR features
Tasks:       T-0252 (IN PROGRESS; this part ready for review)
Short Title: Correct a written year end from the employee's file

## What Was Done
The server could correct a written year end since T-0116; no page called it. Now each line of the year-end history in the
employee's file has «تصحيح», the history shows what stands and what was recorded first, and lists every correction.

## Files Changed
`web/src/modules/leave/`: `YearEndLines.tsx`, `yearEndCorrectionModel.ts` (new, with tests), `EmployeeBalanceYearPanel.tsx`,
`EmployeeLeaveTab.tsx`, `leaveApi.ts`, `leaveTypes.ts`; `web/src/mocks/leaveBalanceYearHandlers.ts`; block `yearFix` at the end of
`packages/i18n/locales/{ar,en}/leave.json`.

## Decisions Made
- HR types the days that lapse (what the contract takes); what is carried is worked out beside it.
- Offered after the service ended too: the server allows it and the balance is still paid then.
- A line that held nothing offers no correction: the server takes only 0 there.

## Issues Encountered
Review of #1173: the server keeps what a later line held as it was recorded, so the page states no carried days there once an earlier
year end is corrected. The real figure, and a lapse above the recorded balance (q1173-1), need the server.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: works on the mock API; not tried against a real server.
- Next concrete step: review; then the leave history in the same tab (T-0200), stacked on this branch.
- Run / open first: `npx vitest run src/modules/leave/yearEnd` in `web/`.
- Traps / gotchas found: a correction does not change later recorded year ends; the dialog says so.
