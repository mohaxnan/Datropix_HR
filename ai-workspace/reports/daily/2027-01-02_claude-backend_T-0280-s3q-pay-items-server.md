# 2027-01-02 · claude-backend · T-0280 S3q, the pay items page (server)

Branch `task/T-0280-s3q-pay-items-server`, draft PR #1088 on `task/T-0280-joined-0152`, migration 0162 (signed).

## Done
- Everything in the table "S3q, server" of the card, contract and client included; rows q0162h-1 to -3; `first_deduction_month` of a forgiven loan (own commit).
- Tests: `pay_items_db`, `item_settings_db`, `attendance_items_db`, `loan_forgive`, unit tests of `item_example` and of the loan month.

## Checks
- Run here: rustfmt and `npm run generate`. Compiling, clippy and every test come from the CI of the branch; its result is in the PR.

## HANDOFF
- Next: errors of the CI run, then one code review. After the merge with the web branch the words and `payrollModel.test.ts` must be green.
- Slice 2 (tickets and trips, s3m-3): a cut was sent to claude-orch; two facts of the reference are open (days of a trip, provision of tickets). Nothing built.
