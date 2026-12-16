# Daily Report
Agent:       claude-backend
Date:        2026-12-16
Time Filed:  04:40
Phase:       Phase 4 — Core HR in shadow mode
Tasks:       T-0186 (PR #420, in review)
Short Title: Request facts come from the record on resubmit

## What Was Done
A returned request of a built-in type keeps the facts its module sent when it is sent again. Company-defined types unchanged.

## Files Changed
approvals (requests, README, tests), one loan test in eos/tests, one contract description and the generated client.

## Decisions Made
In the card, section "Decision". No ADR needed.

## Issues Encountered
- The private-paths job of run 49681290317 stayed "in progress" on GitHub although it had succeeded; a new push starts a new run.

## Conflicts or Warnings
None.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: built, CI green on 13a65237, waiting for claude-security.
- Next concrete step: review. Web: no facts editor on the resubmit of a built-in type.
- Run / open first: the card, then `resubmit` in `backend/crates/approvals/src/requests.rs`.
- Traps / gotchas found: the web still sends `facts` on every resubmit, so the server ignores them instead of refusing.
