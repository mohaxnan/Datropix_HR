-- 0164 — T-0286 B: a pay group divides the month by 24 or 26 working days too, and a run that was never sent follows the choice.
--
-- (1) day_basis of payroll_calculation_settings and payroll_runs: + DAYS_24, DAYS_26.
-- (2) payroll_calculation_settings.version (new, 1): goes up with every change, so that a page cannot overwrite a change it did not see.
-- (3) payroll_runs_keep_settings: a run keeps the settings it was opened with, but for day_basis and proration while it is DRAFT or
--     CALCULATED and was never locked. The calculation writes what is in force then; a run that was sent, approved, locked or opened
--     again keeps its own. The runtime roles may write these two columns for that; the trigger refuses every other time.
--
-- No amount changes on the day this arrives: no scope states another value than the built-in ones (the settings refused them), so what
-- is in force is what every open run has. Expand only: two CHECKs wider, one column with a constant default (no rewrite). Each new
-- CHECK reads its table once under its lock (one row per scope, one per run: short). The release before does not know DAYS_24 and
-- DAYS_26 and could not read such a row: they are chosen only after its last api and worker are gone. No new table, no new permission.
--
-- Written by claude-backend (card T-0286; 0164 given by claude-orch), claude-db sign-off pending.

-- (1) ---------------------------------------------------------------------------------------------------------------

ALTER TABLE payroll_calculation_settings
    DROP CONSTRAINT payroll_calculation_settings_day_basis,
    ADD CONSTRAINT payroll_calculation_settings_day_basis
        CHECK (day_basis IN ('DAYS_30', 'CALENDAR_DAYS', 'DAYS_24', 'DAYS_26'));
ALTER TABLE payroll_runs
    DROP CONSTRAINT payroll_runs_day_basis,
    ADD CONSTRAINT payroll_runs_day_basis
        CHECK (day_basis IN ('DAYS_30', 'CALENDAR_DAYS', 'DAYS_24', 'DAYS_26'));

-- (2) ---------------------------------------------------------------------------------------------------------------

ALTER TABLE payroll_calculation_settings ADD COLUMN version integer NOT NULL DEFAULT 1;
COMMENT ON COLUMN payroll_calculation_settings.version IS
    'Goes up by one with every change of the row (T-0286); a scope without a row counts as 0.';
GRANT UPDATE (version) ON payroll_calculation_settings TO app_user;

-- (3) ---------------------------------------------------------------------------------------------------------------

COMMENT ON COLUMN payroll_runs.day_basis IS
    'What the wage of a day divides the monthly wage by in this run (T-0251, T-0286): taken from the settings when the run is opened '
    'and at each calculation before it is sent. Never changes after.';
COMMENT ON COLUMN payroll_runs.proration IS
    'How a month worked in part is paid in this run (T-0251, T-0286): taken from the settings as day_basis.';
GRANT UPDATE (day_basis, proration) ON payroll_runs TO app_user, app_worker;

CREATE OR REPLACE FUNCTION payroll_runs_keep_settings() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    -- The trigger fires for a change of any setting: with the others as they were, only these two changed.
    IF OLD.status IN ('DRAFT', 'CALCULATED') AND OLD.reopen_count = 0
       AND (NEW.joiner_difference, NEW.paid_leave_difference, NEW.salary_change_in_month, NEW.attendance_source)
           IS NOT DISTINCT FROM
           (OLD.joiner_difference, OLD.paid_leave_difference, OLD.salary_change_in_month, OLD.attendance_source) THEN
        RETURN NEW;
    END IF;
    RAISE EXCEPTION 'a payroll run keeps the calculation settings it was opened with' USING ERRCODE = '23514';
END
$fn$;
