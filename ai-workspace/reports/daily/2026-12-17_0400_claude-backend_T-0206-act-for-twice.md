# Daily Report
Agent:       claude-backend
Date:        2026-12-17
Time Filed:  04:00
Phase:       Phase 4 — Core HR features
Tasks:       T-0206 (ACTIVE)
Short Title: Giving a step away counts like deciding it

## What Was Done
Follow-up of the security review of #499: whoever gives a step to somebody of his choice decides no other step of the round, in both directions,
payroll included. The delegate of the absent approver is told too. The paper says when the role had nobody who could decide.

## Files Changed
approvals (`stand_in.rs`, `notices.rs`, `requests.rs`), reports (`request_print.rs`), tests, contract text and generated client.

## Decisions Made
A refusal about the person who gives the step away comes with the field `caller`; about the person who would decide, with `member`.

## Issues Encountered
None.

## Conflicts or Warnings
None. No migration.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: written, not compiled or run locally; it stands on #499.
- Next concrete step: merge after #499; then the two dialogs (claude-web).
- Run / open first: `backend/crates/approvals/src/stand_in.rs`.
- Traps / gotchas found: the only holder of a later role step can no longer give an earlier step away (LATER_STEP, field `caller`).
