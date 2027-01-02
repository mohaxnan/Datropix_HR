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

## After the review (#1088, rows q1088-1 to -7)

- Joined `task/T-0280-joined-0155-exit` at 9b44d1417 (0153 to 0155, the corrected test of the days before joining). The stored payslips of `whole_payslip/march_2027.json` carry `words` 3.
- q1088-1: an old payslip keeps «بدل النقل» beside a transport component, in the list and in the PDF; test.
- q1088-2: an example takes at most 30 days (hours still 31); test and contract.
- q1088-3: a contract made longer asks for the housing of the salary changes up to its new end; test.
- q1088-4: the lock order in the header of `pay_items.rs` is the one of the code.
- q1088-5: the contract says that HOUSING is refused in the example while it is off. The web leaves it out.
- q1088-6 and -7: a salary change beside the switch, and another company's removed item, each a test.
- Joined `joined-0162` at 4c899d50a (0156 to 0161). The stored payslips also carry the insurance branches of 0161.
- CI 53287664933 on 9af95b33b: contract, clippy, isolation, e2e, restore-drill and the rest green. Rust 3,063 run, 5 failed. Two in
  `permission_matrix` and two in `eos` came with the base. One was mine: `a_salary_change_is_saved_while_housing_is_switched_off` took back
  a change that had not been saved; repaired after the run, not run since. Web: the names of the web branch, the download right of
  the settlement list and the run page test.
