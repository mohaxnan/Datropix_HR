# Daily Report
Agent:       claude-web
Date:        2027-01-02
Time Filed:  09:10
Phase:       Phase 4 — Core HR (parity slices)
Tasks:       T-0284 web (#1034)
Short Title: Two kinds of exempt employees

## What Was Done
- The tab of exempt employees and every place that shows an exempt day, see "Web part" on the card.

## Files Changed
`web/src/modules/payroll/paySettings/exempt/`, `web/src/modules/time/` (month, boards, sheet), `web/src/modules/payroll/AttendanceFacts.tsx`, mocks, `time.json`, `sheet.json`, `payroll.json` in both languages.

## Checks
- Full web suite: 277 files, 5,014 tests, all pass, with main 9e2f74318 and #1032 merged in. Typecheck, lint, build and bundle budget pass (entry 99.6 of 101 kB, start-up 447.9 of 495 kB).
- 24 pictures (with the payslip), ar/en at 1440 and 390, looked at in part (every screen once or more); no page wider than the screen. Kept outside the repository.
- Not run: a real server.

## Decisions Made
No ADR.

## Issues Encountered
None outside the card.

## Conflicts or Warnings
Merging #1032 conflicted in `Outcomes.tsx`, `exemptModel.ts` and the notebook; what stands is this branch's version with the rule that an exemption refused by the server stays.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: complete on mock data.
- Next concrete step: the re-check of the texts and of the merge conflicts; the API (#1032) goes live before the web.
- Run / open first: `npm run dev -- --mode mock`, `/admin/settings/payroll?tab=exempt`, then `/time/attendance?employee=0c000000-0000-4000-8000-000000000003`.
- Traps / gotchas found: see the notebook of 2027-01-02.
