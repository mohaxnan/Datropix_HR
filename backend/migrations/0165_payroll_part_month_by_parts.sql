-- 0165 — T-0287: the worked days of a part month are counted by the calendar or by a fixed number, apart from the wage of a day.
--
-- (1) proration of payroll_calculation_settings and payroll_runs: + BY_PARTS, and worked_days (new, 24, 26, 30 or NULL = the days of the
--     calendar), which is only there with BY_PARTS.
-- (2) payroll_runs_take_settings (of 0151) and payroll_runs_keep_settings (of 0164) know worked_days. It comes from the scope that
--     states the proration, never from another one, and follows a change while the run is open as day_basis and proration do.
--
-- No amount changes on the day this arrives: nobody states BY_PARTS. Expand only: two CHECKs wider, two nullable columns. The release
-- before does not know BY_PARTS and could not read such a row: it is chosen only after its last api and worker are gone. No new table,
-- no new permission. ROLLBACK: no row with BY_PARTS, then the CHECKs, the trigger and the function of 0164 and the one of 0151 back, and
-- drop the two columns.
--
-- Written by claude-backend (card T-0287; 0165 given by claude-orch), claude-db sign-off pending.

-- (1) ---------------------------------------------------------------------------------------------------------------

ALTER TABLE payroll_calculation_settings
    ADD COLUMN worked_days integer
        CONSTRAINT payroll_calculation_settings_worked_days CHECK (worked_days IN (24, 26, 30)),
    ADD CONSTRAINT payroll_calculation_settings_worked_days_by_parts
        CHECK (worked_days IS NULL OR proration IS NOT DISTINCT FROM 'BY_PARTS'),
    DROP CONSTRAINT payroll_calculation_settings_proration,
    ADD CONSTRAINT payroll_calculation_settings_proration
        CHECK (proration IN ('CALENDAR_DAYS', 'DAY_BASIS', 'DAYS_BEFORE_JOINING', 'BY_PARTS'));
COMMENT ON COLUMN payroll_calculation_settings.worked_days IS
    'With proration BY_PARTS: the fixed number the worked days of a part month are counted by; NULL = the days of the calendar (T-0287).';
GRANT INSERT (worked_days) ON payroll_calculation_settings TO app_user, app_worker;
GRANT UPDATE (worked_days) ON payroll_calculation_settings TO app_user;

ALTER TABLE payroll_runs
    ADD COLUMN worked_days integer
        CONSTRAINT payroll_runs_worked_days CHECK (worked_days IN (24, 26, 30)),
    ADD CONSTRAINT payroll_runs_worked_days_by_parts CHECK (worked_days IS NULL OR proration = 'BY_PARTS'),
    DROP CONSTRAINT payroll_runs_proration,
    ADD CONSTRAINT payroll_runs_proration
        CHECK (proration IN ('CALENDAR_DAYS', 'DAY_BASIS', 'DAYS_BEFORE_JOINING', 'BY_PARTS'));
COMMENT ON COLUMN payroll_runs.worked_days IS
    'The worked_days of the settings (T-0287), taken and kept with the proration of this run.';
GRANT UPDATE (worked_days) ON payroll_runs TO app_user, app_worker;

-- (2) ---------------------------------------------------------------------------------------------------------------

-- The function of 0151 with worked_days.
CREATE OR REPLACE FUNCTION payroll_runs_take_settings() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
DECLARE
    of_group   payroll_calculation_settings%ROWTYPE;
    of_company payroll_calculation_settings%ROWTYPE;
BEGIN
    SELECT s.* INTO of_group
    FROM payroll_calculation_settings AS s
    WHERE s.tenant_id = NEW.tenant_id AND s.pay_group_id = NEW.pay_group_id;
    SELECT s.* INTO of_company
    FROM payroll_calculation_settings AS s
    WHERE s.tenant_id = NEW.tenant_id AND s.pay_group_id IS NULL;
    NEW.day_basis := COALESCE(of_group.day_basis, of_company.day_basis, 'DAYS_30');
    NEW.proration := COALESCE(of_group.proration, of_company.proration, 'CALENDAR_DAYS');
    NEW.worked_days := CASE WHEN of_group.proration IS NULL THEN of_company.worked_days ELSE of_group.worked_days END;
    NEW.joiner_difference := COALESCE(of_group.joiner_difference, of_company.joiner_difference, 'IN_PAY');
    NEW.paid_leave_difference := COALESCE(of_group.paid_leave_difference, of_company.paid_leave_difference, 'IN_PAY');
    NEW.salary_change_in_month := COALESCE(of_group.salary_change_in_month, of_company.salary_change_in_month, 'WHOLE_MONTH');
    NEW.attendance_source := (SELECT g.attendance_source FROM payroll_pay_groups AS g
                              WHERE g.tenant_id = NEW.tenant_id AND g.id = NEW.pay_group_id);
    RETURN NEW;
END
$fn$;

-- The function of 0164 compares only what stays; worked_days may change where day_basis and proration may. Only its trigger has to
-- look at the new column.
DROP TRIGGER payroll_runs_keep_settings ON payroll_runs;
CREATE TRIGGER payroll_runs_keep_settings BEFORE UPDATE ON payroll_runs
    FOR EACH ROW WHEN (NEW.day_basis IS DISTINCT FROM OLD.day_basis OR NEW.proration IS DISTINCT FROM OLD.proration
                       OR NEW.worked_days IS DISTINCT FROM OLD.worked_days
                       OR NEW.joiner_difference IS DISTINCT FROM OLD.joiner_difference
                       OR NEW.paid_leave_difference IS DISTINCT FROM OLD.paid_leave_difference
                       OR NEW.salary_change_in_month IS DISTINCT FROM OLD.salary_change_in_month
                       OR NEW.attendance_source IS DISTINCT FROM OLD.attendance_source)
    EXECUTE FUNCTION payroll_runs_keep_settings();
