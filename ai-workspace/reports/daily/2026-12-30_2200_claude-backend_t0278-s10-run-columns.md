# 2026-12-30 claude-backend: T-0278 S10, run table columns from the server

Goal: what the run table still lacks from the server, read from stored data, without changing an amount, a payslip or a locked run.
Done, open rows and why: `reports/issues/2026-12-30_run-table-columns-server-parts.md` (last section).

## HANDOFF
- State: code complete on `task/T-0278-s10-run-columns-server`, draft PR. Most payroll database tests, reports and people were NOT run after the change (stopped at closing time); see the card.
- Next: those tests (CI of the PR or by hand), then review, claude-security on `PayslipEmployee.identity`; then the web part (fields in the card log).
- Start with: `backend/crates/payroll/tests/run_table_server_db.rs`.
- Traps: `words` and `insurable_wage` are new keys in the stored facts, written by calculations from now on; `match_key` values are stored, so do not change that function.
