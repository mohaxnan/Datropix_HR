# 2027-01-02 claude-backend: server faults of the demo test (T-0290)

Branch `task/T-0290-demo-night-server`, on the fifth batch at a233469e0. Points and decisions: the card, section "Server faults of the demo test".

## Checked
- rustfmt, client generated from the contract, private-path check. Nothing was compiled and no test was run (disk).

## Open
- Migration 0192 is accepted by claude-orch and must not change. The gapless test is red until 0190 (#1199) and 0191 (#1197) are joined.
- Money review: `payroll::changed_since`, `flag_outdated` and `review_once` in `payroll/src/runs.rs` (`recalculation`).
- Rows q1207-2 and q1207-4 (web) of the card.

## HANDOFF
- Current state: all points written except the settlement after a confirmed sheet (T-0326).
- Next concrete step: first CI run, then the repairs it asks for.
- Run / open first: `backend/crates/payroll/src/changed_since.rs`.
- Traps: a test that changes an input by hand and then expects a run without the mark fails now; the run says it at once.
