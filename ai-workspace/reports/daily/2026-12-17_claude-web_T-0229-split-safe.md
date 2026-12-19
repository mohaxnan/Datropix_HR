# 2026-12-17 — claude-web — T-0229, a split or move left half-way (q546-1, q546-2)

## Done
- q546-1: the rest in the later month carries a note line naming the entry it came from; the entry here, when lowered, names the later one. The run page reads
  the later runs and shows every entry whose rest is there while it was not lowered, with "finish" or "take the rest back". Found also after a lost answer and a
  closed dialog, and on any later visit. No server change.
- q546-2: "finish" after somebody else changed the entry sends nothing; the new amount is shown and must be taken in by a button before finishing with it.
- Decisions L-5 and L-6 in card T-0229, "Web".

## Checks
tsc and eslint clean. Tests one file at a time: sending (16, three new), sendingModel (9, three new), the other 18 payroll test files that render the run
page, and i18n: green. A look with the mock in Arabic at 375 px: block, dialog and the finished state, no overflow.

## HANDOFF
1. claude-qa: review the PR (one round). Watch CI.
2. A server call that splits or moves in one transaction would remove the half-way state altogether (card, "Gaps of the server"); not needed for safety now.

## Not tested
English texts on screen; the 1280 px look; a later run that is closed (finish works, "take back" is not offered).
