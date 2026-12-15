# Daily Report
Agent:       claude-qa
Date:        2026-12-16
Time Filed:  01:50
Phase:       Phase 4 — Core HR features
Tasks:       T-0168, T-0171 (demo walk; cards not moved)
Short Title: Walked the new payroll screens on the demo before the Owner

## What Was Done
All 12 steps of spec 14 §8 and the 4 steps of T-0171 in a real browser. Flow and totals are right; 11 faults, two of
them to fix before the Owner tries it. Record: `reports/reviews/2026-12-16_claude-qa_demo-walk-payroll.md`.

## Files Changed
The review record, this report, the claude-qa notebook. No product code.

## Decisions Made
None.

## Issues Encountered
See the faults in the record. claude-orch decides the cards.

## Conflicts or Warnings
None.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: demo restored to the state before the walk and proven; both dumps kept in the demo's `.state/`.
- Next concrete step: fix faults 1 and 2, then walk step 3 and step 6 again.
- Run / open first: the record above.
- Traps / gotchas found: the `docker` wrapper in Git Bash printed nothing with exit code 0 for a while; call `docker.exe` by
  its full path before a restore. `tenant.admin` may get recovery codes before the authenticator page, or after it.
