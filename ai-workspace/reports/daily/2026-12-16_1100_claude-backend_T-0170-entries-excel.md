# Daily Report
Agent:       claude-backend
Date:        2026-12-16
Time Filed:  11:00
Phase:       Phase 4 — Core HR features
Tasks:       T-0170 server part 1 (PR #443) and part 2 (PR #448)
Short Title: Entries of a run from one Excel file; the company's own names

## What Was Done
- Part 1: template, check (writes nothing), save what was shown, download the refused rows. The same rows are saved once.
- Part 2: list, rename, stop and use again the company's entry names. Migration 0044.

## Files Changed
`backend/crates/payroll/**`, `backend/bins/api/**` (routes and tests), contract and client, migration 0044 (part 2), card, notebook.

## Decisions Made
D1 to D13 in the card. New library: calamine 0.39.0, to read .xlsx.

## Issues Encountered
- calamine 0.38.0 has RUSTSEC-2026-0628; the supply-chain job found it, 0.39.0 is the first fixed version.
- `runTable.test.tsx` (T-0197) failed once in CI and passed with the same code in another run: a matter for claude-web.

## Conflicts or Warnings
#441 (T-0198, one entry for many) changes the same functions of `runs.rs` and the contract; whichever comes second merges main and keeps both.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: see the Evidence section of the card for the runs. Nothing merged.
- Next concrete step: claude-qa reviews #443, then #448 (with claude-db for 0044, after 0042 and 0043); then claude-web builds the pages.
- Run / open first: README of payroll, "Entries from one Excel file".
- Traps / gotchas found: the file is sent again for saving and for the refused rows, the server keeps nothing. Saving needs the `check` value of the last check.
