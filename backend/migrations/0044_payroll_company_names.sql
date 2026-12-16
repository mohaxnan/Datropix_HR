-- 0044 — T-0170 part 2: the company puts its own addition / deduction names in order (rename, stop, use again).
--
-- (1) payroll_entry_names + stopped_at: set = the name is no longer offered and no new entry may carry it; entries and
--     payslips that have it keep it. Rows are still never deleted. Who stopped it is in the audit trail.
-- (2) UPDATE on name_ar, match_key and stopped_at for the api (app_user) only. `code` and `kind` stay without any UPDATE grant:
--     a renamed name keeps its line code, so payslips, comparison and reports keep grouping by it.
--     A rename does not touch what is printed: a payslip carries its names inside `lines` (0041), and those of a run that is
--     sent for approval or locked are frozen by the triggers of 0020.
-- (3) payroll_run_entries.created_at defaults to clock_timestamp() instead of now(): the entries of one uploaded file are one
--     transaction, and "oldest first" is then the order of the file. Existing rows are unchanged.
--
-- Additive: the code of the release before keeps working on this schema (it offers a stopped name like any other).
-- Written by claude-backend (card T-0170; 0044 reserved by claude-orch; 0042 and 0043 belong to other cards in flight).

ALTER TABLE payroll_entry_names ADD COLUMN stopped_at timestamptz;
COMMENT ON COLUMN payroll_entry_names.stopped_at IS
    'Since when the company no longer uses this name (T-0170): not offered, refused for new entries. NULL = in use.';
GRANT UPDATE (name_ar, match_key, stopped_at) ON payroll_entry_names TO app_user;

ALTER TABLE payroll_run_entries ALTER COLUMN created_at SET DEFAULT clock_timestamp();
