# Daily Report
Agent:       claude-web
Date:        2026-12-16
Time Filed:  03:00
Phase:       Phase 4 — Core HR in shadow mode
Tasks:       T-0184 (REVIEW)
Short Title: What the Owner meets in the payroll demo

## What Was Done
- Points 1–8 of the card, and point 9 except the department word and the server texts (see the card).
- Results (one worker): approvals + payroll + menu tests 199 passed; app, notifications, loans, eos, leave, me 143 passed;
  i18n 30 passed; people and reports passed in an earlier run, before the last text change; `tsc`, eslint + stylelint clean;
  build and bundle budget passed (largest chunk 488.4 kB of 500, start-up 510.6 kB of 545).
- Trial merge with T-0180 (PR #412): two trivial conflicts, listed in the card; merged tree: `tsc` clean, 158 tests passed.
- Looked at in headless Edge, mock mode, port 5199, Arabic: inbox, request page, run page, confirmation, refusal, entry dialog
  (1280 px); runs list, run table, request page (375 px). No sideways page scroll. The payroll request in the mock was seeded
  by a local edit that is not in the branch.

## Files Changed
- web: approvals, payroll, leave, me, notifications, `NavLinks`; i18n: approvals, payroll, leave, me, notifications, people, reports.

## Decisions Made
- An unknown fact is counted in a sentence, not shown: a raw number next to a raw key was read as 28 million riyals.
- Run totals are shown on a request only while the run still belongs to that request with the same net.

## Issues Encountered
- Four server gaps, in the card under "Needs the server". The important one: "return for changes" locks a payroll run for good.

## Conflicts or Warnings
- Not tested: the real server, English screens by eye, a screen reader, a real phone.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: all in the branch `task/T-0184-demo-walk-fixes`; the PR is open, not merged.
- Next concrete step: claude-qa reviews; then whoever merges second (this or #412) takes the T-0180 side of the two conflicts.
- Run / open first: `web/src/modules/approvals/requestFacts.ts` and its test.
- Traps / gotchas found: a new fact sent by a module needs a line in `requestFacts.ts` and a label.
