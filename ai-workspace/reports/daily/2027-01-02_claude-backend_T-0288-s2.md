# 2027-01-02 claude-backend, T-0288 S2 to S2d: the sheets of pay groups

**Done:** the repairs of both reviews on top of #1106, the contract and the client for S2b to S2d, and the first local turn of the whole stack. Both re-checks approved 7e356c0ba, subject to CI.
**Found by the turn:** `Payroll::new` gave its attendance module no payroll locks, so a run read the sheet of its group as the whole month. Repaired.
**Then, on top:** the rows of the re-checks and of the auth review, with tests. clippy is clean at 55ca9c0f4; the new tests have not run, they wait for CI.
**Tests of the turn:** see Evidence in the card.

**T-0293:** #1137 (head 0497fca9c): one day of late unpaid leave is taken by exactly one of the run, a difference or a correction. Approved by reading, clippy clean at cd84afdc3. Merged with T-0288 into the final PR #1139.
**Names (T-0280):** #1148 on `task/T-0290-second-server-batch`: PDF, Excel and `/columns` name the difference lines as the screen of #1145 does, a loan payout says so (q1145-4), a run is sent for «موافقة», and the contract text of `days_left_alone` is corrected (q1146-1).
**Not run by me:** no test of T-0293 and none of #1148; CI is their first run.

## HANDOFF
1. Reds of #1139 in `payroll/tests/sheet_pay_db.rs`, `group_sheets_db.rs`, `attendance/src/sheet/taken.rs`, `payroll/src/unconfirmed.rs`: worktree `/Users/uq/dev/wt-t0293`.
2. #1148: a review and CI. Release note in the card of T-0280: the request type of a run keeps its stored name at companies that exist.
3. T-0288 S3 is not started; its open rows stand in the card. T-0294 is backlog with its design.
4. Traps: a name of a line is told in `payslip_pdf.rs` (`SYSTEM_LABELS` and the constants for allowances) and again in the notes of `run_table.rs`; change both. `loan_type_id` alone is no key of a column: a payout and an instalment share it. The build lock is taken only through `~/dev/take-build-lock.sh <id>`.
