-- 0151 — T-0280 S7: what a salary that changes inside the month pays for the days before the change.
--
-- payroll_calculation_settings + salary_change_in_month, payroll_runs + salary_change_in_month:
--   WHOLE_MONTH (built-in, the behaviour before this migration: the month is paid by what is in force on his last paid day) or
--   FROM_ITS_DAY (the days before the change are paid at the pay of those days, on lines of their own). Stated and inherited as
--   joiner_difference of 0126; the run takes it when it is opened and keeps it. NULL in the settings = not stated.
--
-- Expand only: no row changes its meaning. The constant default of payroll_runs fills existing rows without a rewrite; each
-- new CHECK reads its table once under its lock (one row per scope, one per run: short). The release before this one names
-- neither column and would calculate every run as WHOLE_MONTH, so FROM_ITS_DAY is chosen only after every service runs this
-- release. No new table, no new permission.
--
-- Written by claude-backend (card T-0280 S7; 0151 given by claude-orch); the claude-db sign-off and the hash are in AREA.md.

ALTER TABLE payroll_calculation_settings
    ADD COLUMN salary_change_in_month text CONSTRAINT payroll_calculation_settings_salary_change_in_month
        CHECK (salary_change_in_month IN ('WHOLE_MONTH', 'FROM_ITS_DAY'));
GRANT INSERT (salary_change_in_month) ON payroll_calculation_settings TO app_user, app_worker;
GRANT UPDATE (salary_change_in_month) ON payroll_calculation_settings TO app_user;

ALTER TABLE payroll_runs
    ADD COLUMN salary_change_in_month text NOT NULL DEFAULT 'WHOLE_MONTH'
        CONSTRAINT payroll_runs_salary_change_in_month CHECK (salary_change_in_month IN ('WHOLE_MONTH', 'FROM_ITS_DAY'));
COMMENT ON COLUMN payroll_runs.salary_change_in_month IS
    'What this run pays for the days before a salary change inside its month (T-0280): taken from the settings when the run was '
    'opened. Never changes.';

-- The function of 0149 with the sixth value.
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
    NEW.joiner_difference := COALESCE(of_group.joiner_difference, of_company.joiner_difference, 'IN_PAY');
    NEW.paid_leave_difference := COALESCE(of_group.paid_leave_difference, of_company.paid_leave_difference, 'IN_PAY');
    NEW.salary_change_in_month := COALESCE(of_group.salary_change_in_month, of_company.salary_change_in_month, 'WHOLE_MONTH');
    NEW.attendance_source := (SELECT g.attendance_source FROM payroll_pay_groups AS g
                              WHERE g.tenant_id = NEW.tenant_id AND g.id = NEW.pay_group_id);
    RETURN NEW;
END
$fn$;

DROP TRIGGER payroll_runs_keep_settings ON payroll_runs;
CREATE TRIGGER payroll_runs_keep_settings BEFORE UPDATE ON payroll_runs
    FOR EACH ROW WHEN (NEW.day_basis IS DISTINCT FROM OLD.day_basis OR NEW.proration IS DISTINCT FROM OLD.proration
                       OR NEW.joiner_difference IS DISTINCT FROM OLD.joiner_difference
                       OR NEW.paid_leave_difference IS DISTINCT FROM OLD.paid_leave_difference
                       OR NEW.salary_change_in_month IS DISTINCT FROM OLD.salary_change_in_month
                       OR NEW.attendance_source IS DISTINCT FROM OLD.attendance_source)
    EXECUTE FUNCTION payroll_runs_keep_settings();
