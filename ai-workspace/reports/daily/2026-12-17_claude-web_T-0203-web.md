# 2026-12-17 — claude-web — T-0203 slice 1: correcting a locked payslip on screen

## Done
From the locked payslip HR finds what is right, sees paid, right, difference and who settles it, saves with a reason (and the date of consent when money is taken back),
prints the paper, and closes a correction as a mistake or as settled in the final settlement. A page lists every open difference.

## HANDOFF
1. claude-qa: review after #529 and #533. Watch CI.
2. Not in this part: "paid now" (T-0150), the employee's own view of the paper.

## Not tested
The real server; the half-wage limit (the mock does not play it); English by eye.
