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

- After the first CI run: reds explained and repaired on #1111, #1112, #1113; follow-up #1127 (warning for an open sheet, sums by hand, days on no sheet). Table in the card.

## Tests
- clippy of six crates with all targets: green on the joined tree. The first CI run (53295611541) was red in these slices; the repairs since then are not compiled or tested yet.
- Expected red there: migration numbers without gaps (0164, 0165, 0168, 0169 are in other branches).

## Issues Encountered
- `reports/issues/2027-01-02_module-boundaries-row-of-eos.md`

## HANDOFF
- Current state: #1111 088305b20, #1112 d7672b55d, #1113 23e30d4db, #1117 and #1127 379853fcd are approved by reading, subject to CI.
- The batch branch is `task/T-0287-joined-batch-server`. The join of #1127 and #1125 for it is the commit 8ad82635b, a fast-forward from 23eabded9. Nothing more goes to `task/T-0290-joined-settlement-tests`.
- Next concrete step: read the compile errors and the CI run of the batch; repair on the branch of each PR, then join again.
- Run / open first: the card T-0290, "After the first CI run of these slices".
- Traps: #1106 merges before #1113. #1111 merges together with #1093, never after it. #1127 is not released before T-0293, and its web has to send `decision_id` in `replaces`.
