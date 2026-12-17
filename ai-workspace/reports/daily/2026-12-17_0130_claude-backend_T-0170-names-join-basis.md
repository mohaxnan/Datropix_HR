# Daily Report
Agent:       claude-backend
Date:        2026-12-17
Phase:       Phase 4 — Core HR features
Tasks:       T-0170 (ACTIVE, server part 3)
Short Title: Two names of the company can become one; a deduction name says what allows it

## What Was Done
- Join two names: look at the effect, then join. Open runs follow, sent and locked runs stay, the old name finds the other one.
- Legal basis of a deduction name with a note, and warnings beside the entries of an open run.
- `ready_overtime_minutes` in the check of the Excel file (q465-2). q398-1 and q398-2 were closed already.

## Files Changed
Migration 0055; `backend/crates/payroll` (`name_join.rs` new); the two routes; contract and client; tests; README; AREA of the migrations.

## Decisions Made
D14 to D22 in the card.

## Issues Encountered
Nothing was compiled on this machine (low memory): CI is the first compile.

## Conflicts or Warnings
Migration 0055 needs the sign-off of claude-db. The gapless-number test is red until 0049 to 0054 are on main.
PR #480 and #485 change `runs.rs` too, in other functions.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: PR open, CI not seen green yet.
- Next concrete step: read CI, repair on this branch; then claude-db (0055), claude-qa; then claude-web: the join dialog and the basis field
  on the page of PR #491.
- Run / open first: `backend/crates/payroll/src/name_join.rs`, `tests/payroll_db.rs` (section "joining two names").
- Traps / gotchas found: a joined name is also a stopped one, so a page must not offer "use again" when `joined_into` is set (409 NAME_JOINED).
