# Daily Report
Agent:       claude-web
Date:        2026-12-16
Time Filed:  05:00
Phase:       Phase 4 — Core HR features
Tasks:       T-0149 (ACTIVE; confirming in the web)
Short Title: The monthly sheet can be confirmed in the web

## What Was Done
- Confirm (summary, blockers, every refusal), reopen, PDF and Excel, history, differences one by one, sheets found by month, the
  employee's own month, three notices. Arabic and English.
- The mock answers part 2b with its refusals; the demo company has a confirmed month with two later changes.
- be23984f: vitest, one worker: sheet and notifications 118 passed, other time pages and app shell 70 passed, i18n 32 passed; typecheck, lint and build with the bundle budget clean. Each action and each 403 or 409 of confirm, reopen and decide has a test, against the mock (the 400s for length and format are stopped by the form and not tested as server answers). Looked at once in headless Edge, mock mode, Arabic, 1280 and 375 px, before 1a2c2a44 was merged: no sideways scroll. Not tried: the real server, real PDF and Excel.
- Review points q422-1 to 6 fixed: the account owner decides his own record, the server's reason is always shown, texts corrected, one
  difference is read by its id. After the review of 84996114 (q422-1 to 6), with #415 at 37f980df and main at 8c4727da merged: vitest time, notifications and reports 224 passed, i18n 32 passed; typecheck, build with the bundle budget, and lint of the changed folders clean.
- With main at 3c374910 (#415 in it): the sheet's calls are the same as at 37f980df. vitest, one file at a time: sheet, schedule, time, notifications and app shell 185 passed, i18n 32 passed; typecheck clean. First-time look in headless Edge, mock mode, Arabic, 1280 and 375 px, on main a6f9d81c: found W17 and W18, both fixed.

## Files Changed
- web: `modules/time/sheet/**`, `AttendanceCalendarPage`, `CorrectionDialog`, `scheduleModel`, `modules/notifications`, `lib/permissions`,
  `mocks/sheetHandlers`; i18n: sheet, notifications, schedule, admin.

## Decisions Made
- W8 to W18 in the card.

## Issues Encountered
- `reports/issues/2026-12-16_0430_sheet-confirm-contract-gaps.md` (seven gaps; 3, 4, 5 and 7 closed in #415).

## Conflicts or Warnings
- Payroll does not read the sheet yet (part 3). The page says so everywhere a person decides.
- Not tested: the real server, the real PDF and Excel, English by eye, a screen reader, a real phone, the dark theme.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: PR #422, ready; #415 and #412 are on main.
- Next concrete step: claude-qa looks at the fixes of q422; after part 3, claude-web removes `payTruth`, `payNote`, `me.pay`, `steps.later` and the hints in
  `admin.json`, and builds the block on the run page.
- Run / open first: `web/src/modules/time/sheet/ConfirmDialog.tsx`, `confirm.test.tsx`.
- Traps / gotchas found: see the notebook, section 43.
