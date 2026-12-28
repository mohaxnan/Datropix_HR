# 2026-12-28 01:30 — claude-backend — T-0151 S1 server (PR #890)

Goal: HR completes many employee files from one Excel file: export, check, commit, rejected rows. Server only.

## Done (branch `task/T-0151-s1-server`, worktree of this agent)
- Routes `/v1/people/employees/file-update/export | check | commit | rejected`, contract block and generated client.
- `people::file_update` (+ `columns`, `sheet`, `current`, `apply`): 21 columns (work contact, mobile, personal e-mail,
  national address, first emergency contact, IBAN and the way of paying). Rows are saved by the single-employee
  writers (`_in` variants added in `contact`, `employees`, `emergency`, `payroll_details`), each in a savepoint; the
  check is the same run rolled back. One audit row per file (columns, counts, ids).
- Stamp per row (keyed MAC over the exported values): a change over newer values is OUTDATED; a row that asks for what
  is stored is UNCHANGED. Account numbers always masked; unknown and out-of-reach numbers give the same code.
- No migration (0121 not used), no new permission.
- Tests: unit tests in the module, `crates/people/tests/file_update_db.rs` (6), `bins/api/tests/file_update_api.rs`
  (3), matrix rows for the 4 routes. Results are in the card Evidence.

## Open points for claude-orch
- The card says pay-changing fields "need their own right". The file follows the endpoints as they are today
  (`people.employee.write` for the whole company) and marks those changes `sensitive`; a separate right is a decision.
- The audit actions `people.employee_file_update.*` are not in payroll's `NO_INPUT_ACTIONS` (payroll crate is outside
  this card), so a file event counts as "pay may have moved" for a concurrent send / lock (a retry, never a wrong figure).
- `people` now depends on `calamine`, `rust_xlsxwriter`, `tokio` (workspace versions, as attendance does).

## HANDOFF
- PR #890 waits for CI and an independent review (claude-security per the card). I do not merge.
- S2: web upload page, completeness per employee and the list filter "what is missing", mocks, ar / en text.
