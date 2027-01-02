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

- CI run 53318281236 on 99ffa5f5e: one clippy finding (the job stopped at payroll, so eos and api are not linted yet), two isolation findings, one contract drift, web type errors, 22 of 3389 Rust tests red. All repaired on the next head; nothing has compiled or run on the repairs yet.
- Two of them were real defects of the last salary (#1138), both repaired:
  1. `loans/src/settlement.rs`: without a settled run, instalments that no run holds counted as held by a run, so "loans in payroll" was too high. The deduction itself was right.
  2. `payroll/src/last_salary.rs`: when the run of the month was sent or locked between the sending and the approval of a settlement, the approval put the settlement back to draft and nobody paid the month. Now the month stands as it was sent. Open: a change of his data after the sending is then not seen; the money reviewer decides how it is shown.

- Money review (claude-security) of the second defect: q1138-12, a month that stands needs its penalties and custody charges still open, else the settlement goes back to draft; q1138-13, warning SALARY_RUN_CLOSED for the approver, kept after the confirmation. Both built in 6f29b5731 and approved; their tests passed in the second run.
- Second CI run 53324833977 on f12386cfa: 6 of 3436 Rust tests red, one lint in eos, one isolation control. All were old expectations or test data. Clippy stopped at eos again: api is still not linted.

## Joined for the next head
- #1153 payment blocks (0177), #1158 late unpaid leave (0178), #1159 gaps of a pay group, the web `task/T-0270-trip-amount-web`.
- New tests across 0176 and 0177: `eos/tests/last_salary_blocks` (card T-0261, cases 1 to 8).
- All migrations to 0181 apply to an empty PostgreSQL. The statements of the changed payroll files prepare as app_user, except two in `payments.rs` that my script cannot put together.

- #1168 company tasks (0179): the migrations have no gap any more. Findings of its own first run (53323001369) are repaired by its builder.

## HANDOFF
- Next: the third CI run on the head with the repairs of the second one; clippy has not yet seen api in this batch.
- Server and page of 0181 go out together (q1181-3). Deploy order of 0180: q0180-2 in card T-0270.
