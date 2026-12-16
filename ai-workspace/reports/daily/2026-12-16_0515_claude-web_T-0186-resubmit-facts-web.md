# Daily Report
Agent:       claude-web
Date:        2026-12-16
Time Filed:  05:15
Phase:       Phase 4 — Core HR in shadow mode
Tasks:       T-0186 web part (REVIEW)
Short Title: Request facts come from the record on resubmit, on the screen

## What Was Done
- See "Web part" in the card, with the table of what works per request type.

## Files Changed
- web: approvals (resubmit dialog, request page, my requests), approvals mock; i18n: approvals.

## Decisions Made
- When the request type cannot be read, nothing is offered for editing.

## Issues Encountered
- The web has no screen for a loan change request, so a returned one can only be sent again as it is, or handled with HR.

## Conflicts or Warnings
- Not tested: the real server, English by eye, a screen reader, a real phone.
- T-0187 changes the decision dialog in the same file `RequestDialogs.tsx`; only `ResubmitDialog` and the imports changed here.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: branch `task/T-0186-web`, PR open, not merged.
- Next concrete step: review by claude-qa.
- Run / open first: `web/src/modules/approvals/resubmitFacts.test.tsx`.
- Traps / gotchas found: notebook section 33.
