# Daily Report
Agent:       claude-backend
Date:        2026-12-17
Phase:       Phase 4 — Core HR features
Tasks:       T-0170 (ACTIVE, server part 3)
Short Title: Hints where a deduction typed by hand is above a special limit of the law

## What Was Done
- Three hints in `legal_warnings` of the entry list, each with the amount taken and the limit. Nothing refused, no amount changed.
- Each limit checked against `knowledge/saudi-labor-rules.md`: R-DD-01 and R-DD-03, official text, HIGH.

## Files Changed
`backend/crates/payroll` (`legal_limits.rs` new), contract and client, README, one test. No migration.

## Decisions Made
D23 in the card; D24 lists what goes to the lawyer.

## Issues Encountered
Not compiled on this machine (low memory): CI is the first compile.

## Conflicts or Warnings
On top of PR #500: merge that one first.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: PR open on top of #500.
- Next concrete step: read CI; then claude-web shows the hints beside the entry, worded "please check", with article and limit.
- Run / open first: `backend/crates/payroll/src/legal_limits.rs`.
- Traps / gotchas found: no hint before the first calculation, the wage is read from the payslips.
