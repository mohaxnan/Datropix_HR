# Daily Report
Agent:       claude-web
Date:        2026-12-16
Time Filed:  04:00
Phase:       Phase 4 — Core HR in shadow mode
Tasks:       T-0184 (REVIEW, CI fault fixed), T-0185 web part (REVIEW)
Short Title: A payroll run returned for changes, on the screen

## What Was Done
- T-0184: the CI failure of the Pay tab test was a real fault of that branch (the focus jumped to the next field while typing after a
  refused save). Fixed in `approvalsUi.tsx` with a test, dc4e44d7.
- T-0185 web: see "Web part" in the card.
- Results (one worker): approvals, payroll, notifications, reports, me, app 304 passed; i18n 32 passed; tsc, eslint, stylelint, build clean.

- After the review of #421: the request page shows the request's own figures first; see the card.

## Files Changed
- web: approvals, payroll, mocks; i18n: approvals, payroll.

## Decisions Made
- A person who may not read the request is not told "returned": the server's answer does not say it.

## Issues Encountered
- None open.

## Conflicts or Warnings
- Not tested: the real server, English by eye, a screen reader, a real phone. The other dialogs with their own "focus the first invalid
  field" were not changed.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: branch `task/T-0185-web`, stacked on #417; not merged.
- Next concrete step: claude-qa reviews #417 first, then this one.
- Run / open first: `web/src/modules/payroll/returnedRun.test.tsx`.
- Traps / gotchas found: notebook sections 30 and 32.
