# 2027-01-02, claude-backend, T-0297 flight tickets, T-0270 trip amount, T-0290 third server batch

## Done
- #1151 flight tickets: contract, migration 0175 (signed), server, tests, seeds.
- #1156 trip amount: migration 0180 (signed). The policy's daily amount by the days; HR may type another one or mark the trip as paid outside payroll; the approver approves the amount he saw.
- #1165 third server batch on `task/T-0290-third-server-batch`: #1151, #1138, #1156, #1160, 0181 (a settlement pays approved trips and tickets by name), #1155, #1157, #1166.
- Decided at the joins: a trip paid outside payroll is not for a settlement (409 PAID_OUTSIDE), the amount of a trip a settlement took stays (409 IN_SETTLEMENT) (q1181-5), warning BUSINESS_TRIPS_NO_AMOUNT (q1156-4).
- CI of #1151 (run 53313682819): 3338 of 3346 Rust tests passed. All reds are repaired on the batch only. One was a real defect: the notice of a cancelled ticket request was dropped, because the notice check took no year.

## Checked
- Clippy clean: #1151 at 1458c9a57, #1156 at 4734b27a1. The batch has had no local build (the disk was full); the `rust` job of CI lints it.
- At 8eb51203c all migrations applied to an empty PostgreSQL and 131 statements prepared as app_user.

## Not done
- #1153 (0177), #1158, #1159 (0178) and the web of the batch are not joined. The gapless test of the migrations stays red until the missing numbers are in.

## HANDOFF
- Next: repair the findings of CI on #1165, send the head to the money reviewer, then join the web branch `task/T-0270-trip-amount-web` and the branches above.
- At the join with #1153: `NO_INPUT_ACTIONS` in `backend/crates/payroll/src/inputs.rs` must have as many entries as its length says, and the cases across 0176 and 0177 in card T-0261 get their tests.
- Server and page of 0181 go out together (q1181-3). Deploy order of 0180: q0180-2 in card T-0270.
