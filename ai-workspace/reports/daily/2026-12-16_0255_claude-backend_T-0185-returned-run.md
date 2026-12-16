# Daily Report
Agent:       claude-backend
Date:        2026-12-16
Time Filed:  02:55
Phase:       Phase 4 — Core HR in shadow mode
Tasks:       T-0185 (PR #418)
Short Title: A payroll run returned for changes is editable again

## What Was Done
- Checked the claim of T-0184 on main: confirmed. A return published no event, the run stayed REVIEWED. The requester could
  still cancel the request, or resubmit the unchanged run.
- A return now works like a reject; the returned request is final; calculating reopens a run that is already stuck.
- Request facts of a payroll run: legal entity names, gross, deductions.

## Files Changed
approvals (engine, requests, designer, lib, README), payroll (runs, decision, README, DB tests), worker subscription, two
route descriptions, contract descriptions and the generated client, design delta D10.

## Decisions Made
In the card, section "Decision". No ADR needed.

## Issues Encountered
- `contracts/tools run check` started a local cargo build; stopped within minutes. The check runs in CI.

## Conflicts or Warnings
- None in code with PR #412, #415, #417 (trial merges). `runs.rs`, `payroll_db.rs` and the contract are shared with #412.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: see the card's Evidence.
- Next concrete step: review by claude-qa. Web: show the new facts, hide "resubmit" for `payroll_run`, offer "calculate" on a
  REVIEWED run whose request is RETURNED.
- Run / open first: the card, then `reopen_returned` in `backend/crates/payroll/src/runs.rs`.
- Traps / gotchas found: deploy the worker with the api; an older worker drops `request.returned` (calculate still reopens the run).
