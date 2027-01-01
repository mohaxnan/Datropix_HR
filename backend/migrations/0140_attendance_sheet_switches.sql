-- 0140 — T-0280 S3i: the attendance sheet knows what each person's pay group states about lateness, early leave, short hours and a
-- missing punch.
--
-- time_sheet_versions.switches (new, NULL): employee id -> what his pay group stated when the sheet was confirmed, kept beside the
-- policy. {} = no group stated anything; NULL = confirmed before this column, or by the release before. No row is written here:
-- such a version is read as before (the company's policy, and payroll's own rows), so no payslip and no run changes.
-- Insert-only like the rest of a version.
--
-- Adds one nullable column without a default: no scan. The release before runs on it and leaves it NULL; while it still runs, a
-- pay group is not switched ON for minutes the company does not take (it refuses that itself, and a sheet it confirms would not
-- know it).
--
-- Written by claude-backend (card T-0280 S3i; 0140 given by claude-orch), claude-db sign-off pending.

ALTER TABLE time_sheet_versions
    ADD COLUMN switches jsonb CONSTRAINT time_sheet_versions_switches CHECK (jsonb_typeof(switches) = 'object');
COMMENT ON COLUMN time_sheet_versions.switches IS
    'Employee id -> what his pay group stated about minutes and missing punches at the confirmation (T-0280); NULL = not known, confirmed before 0140.';
GRANT INSERT (switches) ON time_sheet_versions TO app_user, app_worker;
