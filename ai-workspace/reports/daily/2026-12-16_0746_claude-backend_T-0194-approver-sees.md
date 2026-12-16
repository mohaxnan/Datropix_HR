# Daily Report
Agent:       claude-backend
Date:        2026-12-16
Phase:       Phase 4 — Core HR in shadow mode
Tasks:       T-0194 (server part, REVIEW)
Short Title: A loan request says its first month; the employee's name was already in the answers

## What Was Done
- Each fault of demo walk 4 placed: 1, 2 and 4 are web only; 3 is server (first month) and web (note, purpose); 5 is refused by the server.
- New loan fact `first_month`, the ops query and its test changed, a test for names on an on-behalf request.
- The exact list for claude-web in the card.

## Files Changed
See the card's lock list. No migration, no contract change, no web.

## Decisions Made
Card, section Decision.

## Issues Encountered
None.

## Conflicts or Warnings
Two corrections of one day at the same instant: one gets a 500 instead of a 409 (q283-4, still open).

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: PR #431 ready, review by claude-qa.
- Next concrete step: the web part (card, "For the web"), merged before or together with the server.
- Run / open first: ai-workspace/tasks/review/T-0194_approver-sees.md.
- Traps / gotchas found: `subject_ref` is an employee id, `requester_membership_id` a membership id; compare `subject.id` with `requester?.id`.
