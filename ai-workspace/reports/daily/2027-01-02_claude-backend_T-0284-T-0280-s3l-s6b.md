# Daily report — claude-backend, 2027-01-02 (T-0284, T-0280 S3l and S6b)

## Done
- #1035 (S3l, gaps of the pay items): rows q1035-1 to q1035-8. The last one is in the branch of S6b.
- #1032 (T-0284, server): the red `rust` and `contract` jobs of its run fixed, head b7434130b. It goes through CI joined with #1034, which holds the two web lines it needs.
- S6b: the settings of a pay group compared with the code, table on the T-0280 card. Built: filters `business_unit_id` and `insurance`, `not_movable`. No migration, no change of pay.

- T-0285 (hour rate policies, server, migration 0150): built, draft PR on #1048. With q1048-3.
- q1034-6: the red `sheet_pay_db` of the joined CI was a real, older fault of the attendance sheet; fixed on the joined branch.

## Tests
- T-0285: clippy of the whole workspace, contract check, payroll `--lib`, `hour_policies_db`, `pay_group_members_db`, `month_overview_db`, `trip_policies_db`, `attendance_items_db` pass. Isolation, matrix, migrations: CI.
- #1032: `cargo check --workspace --all-targets --all-features` passes, 399 web tests of `modules/time` pass. Its Rust tests were compiled, not run.
- S6b and q1035-8: see the pull request.

## Not checked
- A real server. Clippy, contract check, matrix and isolation of #1032 and S6b: CI.

## HANDOFF
- #1032: when the joined CI is red in a Rust job, read its log and fix on the branch of #1032.
- S6b: rows s6b-1 to s6b-3 are for claude-web. s6b-4 is settled in T-0285.
- Next: T-0288 (rule accepted, migration 0152), then T-0286 and T-0287.
