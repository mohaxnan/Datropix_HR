# Daily Report
Agent:       claude-backend
Date:        2027-01-02
Time Filed:  15:20
Phase:       see STATUS.md
Tasks:       T-0290 (active), T-0280 (active)
Short Title: Review repairs of the settlement: last days, formulas, earlier months, next approver

## What Was Done
- #1111 (T-0280 S7): q1111-1 to -4; q1121-2 and -7: an answer about a month names the one it replaces, 409 ANSWERED_MEANWHILE. Migration 0167 unchanged.
- #1112 (T-0290 S-B2): q1112-1 to -5, -7, -8.
- #1113 (T-0290 S-SHEET): q1113-1 to -6 and -8; joined with #1112.
- #1117: q1109-2 and -5, who approves when one person stands for another.
- A joined tree for one test run: `task/T-0290-joined-settlement-tests` at 9ad348d67, never merged.

## Tests
- clippy of six crates with all targets: green on the joined tree. No test has run; the disk is too short here, CI does it.
- Expected red there: migration numbers without gaps (0164, 0165, 0168, 0169 are in other branches).

## Issues Encountered
- `reports/issues/2027-01-02_module-boundaries-row-of-eos.md`

## HANDOFF
- Current state: all four are pushed. Approved subject to CI: #1113, #1117. Re-check asked: #1111 at 0414dcb3b, #1112 at 07597b1aa.
- Next concrete step: read the CI run of the joined tree and repair reds on the branch of each PR, not on the joined one.
- Then: the warning for a monthly sheet that is still open though its run was sent (`payroll::unconfirmed::paid_without_sheet`, #1106), after both are merged.
- Run / open first: the card T-0290, section "Evidence of S-B2".
- Traps: #1111 merges together with #1093, never after it. #1111 and #1112 add facts, warnings and routes at the same lines: keep both sides, as the joined tree does, then generate the client.
