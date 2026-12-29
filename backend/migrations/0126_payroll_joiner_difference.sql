-- 0126 — T-0278 S7: the days before joining on lines of their own, a third way to pay a month worked in part, and the last
-- day of an allowance that is taken away and given back (q970-14).
--
-- (1) payroll_calculation_settings + joiner_difference, payroll_runs + joiner_difference
--       How the payslips show what a joiner is not paid for the days before he joined: IN_PAY (built-in, the behaviour before
--       this migration: each component is the amount paid) or OWN_LINES (the full month's pay, and lines below zero for the
--       days before). It changes no net. Stated and inherited as the two settings of 0114; the run takes it when it is opened
--       and keeps it (the triggers of 0114, replaced here with the third value). NULL in the settings = not stated.
-- (2) proration: a third value DAYS_BEFORE_JOINING (1 / 30 off for each day before joining, in every month), in both tables.
--     The settings do not offer it (ADR-0018); no row has it.
-- (3) contract_pay_changes + ended_allowances: {allowance code: its own last day or null} of the recurring allowances that
--     the change takes away. NULL = it takes none away, and every row from before. Insert-only as the table.
--
-- Expand only: no row changes its meaning. The constant default of payroll_runs fills existing rows without a rewrite; the
-- new CHECKs read each table once under its lock (one row per scope, one per run: short). The release before this one names
-- none of the new columns: it calculates and shows a run as IN_PAY, whose net is the same. It would put the lines below zero of
-- a run calculated by this release into "other earnings" of the bank file, so OWN_LINES is chosen only after every service
-- runs this release. No new permission.
--
-- Written by claude-backend (card T-0278 S7; 0126 given by claude-orch), claude-db sign-off needed.

-- (1) and (2) --------------------------------------------------------------------------------------------------------

ALTER TABLE payroll_calculation_settings
    ADD COLUMN joiner_difference text CONSTRAINT payroll_calculation_settings_joiner_difference
        CHECK (joiner_difference IN ('IN_PAY', 'OWN_LINES')),
    DROP CONSTRAINT payroll_calculation_settings_proration,
    ADD CONSTRAINT payroll_calculation_settings_proration
        CHECK (proration IN ('CALENDAR_DAYS', 'DAY_BASIS', 'DAYS_BEFORE_JOINING'));
GRANT INSERT (joiner_difference) ON payroll_calculation_settings TO app_user, app_worker;
GRANT UPDATE (joiner_difference) ON payroll_calculation_settings TO app_user;

ALTER TABLE payroll_runs
    ADD COLUMN joiner_difference text NOT NULL DEFAULT 'IN_PAY'
        CONSTRAINT payroll_runs_joiner_difference CHECK (joiner_difference IN ('IN_PAY', 'OWN_LINES')),
    DROP CONSTRAINT payroll_runs_proration,
    ADD CONSTRAINT payroll_runs_proration
        CHECK (proration IN ('CALENDAR_DAYS', 'DAY_BASIS', 'DAYS_BEFORE_JOINING'));
COMMENT ON COLUMN payroll_runs.joiner_difference IS
    'How the payslips of this run show the days before joining (T-0278 S7): taken from the settings when the run was '
    'opened. Never changes.';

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
    RETURN NEW;
END
$fn$;

DROP TRIGGER payroll_runs_keep_settings ON payroll_runs;
CREATE TRIGGER payroll_runs_keep_settings BEFORE UPDATE ON payroll_runs
    FOR EACH ROW WHEN (NEW.day_basis IS DISTINCT FROM OLD.day_basis OR NEW.proration IS DISTINCT FROM OLD.proration
                       OR NEW.joiner_difference IS DISTINCT FROM OLD.joiner_difference)
    EXECUTE FUNCTION payroll_runs_keep_settings();

-- (3) ---------------------------------------------------------------------------------------------------------------

ALTER TABLE contract_pay_changes
    ADD COLUMN ended_allowances jsonb CONSTRAINT contract_pay_changes_ended_allowances
        CHECK (jsonb_typeof(ended_allowances) = 'object');
COMMENT ON COLUMN contract_pay_changes.ended_allowances IS
    'Code of each recurring allowance the change takes away, with the last day of its own it had (null = none): given back '
    'from the same day it ends there again (T-0278, q970-14).';
GRANT INSERT (ended_allowances) ON contract_pay_changes TO app_user, app_worker;
