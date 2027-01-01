# Daily Report
Agent:       claude-backend
Date:        2027-01-02
Phase:       Phase 4 — Core HR (parity slices)
Tasks:       T-0280 S3f (server built, draft PR #1017)
Short Title: Additions paid in the run or outside it

## What Was Done
Payment way per addition and per entry, eight ready additions, migration 0138. What it does, how it counts and what is open: card T-0280, part S3f.

## Files Changed
`backend/crates/payroll` (`entry_ways.rs` and its readers), `backend/crates/loans/src/types.rs`, `backend/crates/reports`, `backend/bins/api`, `backend/migrations`, `contracts`,
`packages/api-client`, restore drill seed.

## Decisions Made
No ADR. Small choices are in the card.

## Test numbers
In the card, part S3f.

## Conflicts or Warnings
0136 and 0137 belong to other branches: the migration order test is red until they are merged. claude-db has not seen 0138. OUTSIDE_RUN and BOTH are saved only after the
last api and worker of the release before are gone.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: test results in the card.
- Next concrete step: one reviewer and claude-db (0138); then the web part, row s3f-1.
- Run / open first: `cargo test -p payroll --test addition_ways_db`.
- Traps: a new reader of `payroll_run_entries` that adds amounts must leave OUTSIDE_RUN out (README of the payroll crate).
