-- 0149 — T-0280 S7 (b): the pay of annual leave on lines of its own.
--
-- payroll_calculation_settings + paid_leave_difference, payroll_runs + paid_leave_difference:
--   how the payslips show what somebody is paid for the days of his approved annual leave. IN_PAY (built-in, the behaviour
--   before this migration: it is inside each component) or OWN_LINES (each component without those days, and a line for them
--   beside it). It moves money between lines only: no gross, no deduction, no net changes. Stated and inherited as
--   joiner_difference of 0126; the run takes it when it is opened and keeps it. NULL in the settings = not stated.
--
-- Expand only: no row changes its meaning. The constant default of payroll_runs fills existing rows without a rewrite; each
-- new CHECK reads its table once under its lock (one row per scope, one per run: short). The release before this one names
-- neither column: it calculates and shows a run as IN_PAY, whose net is the same. It would put the leave lines of a run
-- calculated by this release into "other earnings" of the bank file, so OWN_LINES is chosen only after every service runs this
-- release. No new table, no new permission.
--
-- Written by claude-backend (card T-0280 S7; 0149 given by claude-orch); the claude-db sign-off and the hash are in AREA.md.

ALTER TABLE payroll_calculation_settings
    ADD COLUMN paid_leave_difference text CONSTRAINT payroll_calculation_settings_paid_leave_difference
        CHECK (paid_leave_difference IN ('IN_PAY', 'OWN_LINES'));
GRANT INSERT (paid_leave_difference) ON payroll_calculation_settings TO app_user, app_worker;
GRANT UPDATE (paid_leave_difference) ON payroll_calculation_settings TO app_user;

ALTER TABLE payroll_runs
    ADD COLUMN paid_leave_difference text NOT NULL DEFAULT 'IN_PAY'
        CONSTRAINT payroll_runs_paid_leave_difference CHECK (paid_leave_difference IN ('IN_PAY', 'OWN_LINES'));
COMMENT ON COLUMN payroll_runs.paid_leave_difference IS
    'How the payslips of this run show the pay of annual leave (T-0280): taken from the settings when the run was opened. '
    'Never changes.';

-- The function of 0128 with the fifth value.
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
                       OR NEW.attendance_source IS DISTINCT FROM OLD.attendance_source)
    EXECUTE FUNCTION payroll_runs_keep_settings();
