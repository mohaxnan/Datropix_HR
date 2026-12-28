-- 0114 — T-0251 S1: payroll calculation settings the company chooses, with a value per pay group.
--
--   payroll_calculation_settings  one row per scope that states something: the company default (`pay_group_id` NULL)
--                                 or one pay group. A NULL value is not stated there: a pay group then follows the
--                                 company default, and the company the built-in value (the behaviour before this
--                                 migration). One row per scope (UNIQUE NULLS NOT DISTINCT). Never deleted: a scope
--                                 that states nothing again keeps its row with NULLs.
--       day_basis   what the monthly wage is divided by for the wage of a day: DAYS_30 (built-in) or CALENDAR_DAYS
--                   (the days of the month).
--       proration   the pay of a month worked in part (joined or left inside it): CALENDAR_DAYS (built-in: employed
--                   days over the days of the month) or DAY_BASIS (employed days at the wage of a day above).
--   payroll_runs + day_basis, proration
--                                 what the run is calculated with, taken once when the run is opened (trigger
--                                 `payroll_runs_take_settings`: the group's value, else the company's, else the
--                                 built-in one) and never changed after (trigger `payroll_runs_keep_settings`; no
--                                 runtime role may write the columns). So a change of the settings reaches the runs
--                                 opened after it: an open month and a closed month keep their values. Every existing
--                                 run gets the built-in values, which is what it was calculated with.
--
-- Expand only: one new table, two new columns with a constant default (no table rewrite, no trigger fires), two new
-- triggers. The release before this one keeps working: it names none of the new columns and its runs take the settings
-- through the trigger.
--
-- Written by claude-backend (card T-0251 S1, with the claude-db part; 0114 given by claude-orch, 0111-0113 are open
-- PRs, the gapless test stays red until they merge), claude-db sign-off pending.

-- (1) The settings --------------------------------------------------------------------------------------------------

CREATE TABLE payroll_calculation_settings (
    id           uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id    uuid        NOT NULL REFERENCES tenants (id),
    -- NULL = the company default.
    pay_group_id uuid,
    day_basis    text        CONSTRAINT payroll_calculation_settings_day_basis
                                 CHECK (day_basis IN ('DAYS_30', 'CALENDAR_DAYS')),
    proration    text        CONSTRAINT payroll_calculation_settings_proration
                                 CHECK (proration IN ('CALENDAR_DAYS', 'DAY_BASIS')),
    created_at   timestamptz NOT NULL DEFAULT now(),
    updated_at   timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT payroll_calculation_settings_scope UNIQUE NULLS NOT DISTINCT (tenant_id, pay_group_id),
    CONSTRAINT payroll_calculation_settings_pay_group_fk FOREIGN KEY (tenant_id, pay_group_id)
        REFERENCES payroll_pay_groups (tenant_id, id)
);
CREATE TRIGGER payroll_calculation_settings_updated_at BEFORE UPDATE ON payroll_calculation_settings
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE payroll_calculation_settings IS
    'Tenant-owned. Payroll calculation choices of the company (pay_group_id NULL) and of one pay group; NULL value = '
    'not stated at that scope (T-0251).';

ALTER TABLE payroll_calculation_settings ENABLE ROW LEVEL SECURITY;
ALTER TABLE payroll_calculation_settings FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON payroll_calculation_settings
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- Both runtime roles read (a run opened by the API or by the worker takes the settings through the trigger below,
-- invoker rights). Only the API writes; the worker has the same INSERT as the other payroll tables. The scope of a row
-- never changes and no row is deleted.
GRANT SELECT ON payroll_calculation_settings TO app_user, app_worker;
GRANT INSERT (tenant_id, pay_group_id, day_basis, proration) ON payroll_calculation_settings TO app_user, app_worker;
GRANT UPDATE (day_basis, proration) ON payroll_calculation_settings TO app_user;

-- (2) The run keeps what it was opened with ---------------------------------------------------------------------------

ALTER TABLE payroll_runs
    ADD COLUMN day_basis text NOT NULL DEFAULT 'DAYS_30'
        CONSTRAINT payroll_runs_day_basis CHECK (day_basis IN ('DAYS_30', 'CALENDAR_DAYS')),
    ADD COLUMN proration text NOT NULL DEFAULT 'CALENDAR_DAYS'
        CONSTRAINT payroll_runs_proration CHECK (proration IN ('CALENDAR_DAYS', 'DAY_BASIS'));
COMMENT ON COLUMN payroll_runs.day_basis IS
    'What the wage of a day divides the monthly wage by in this run (T-0251): taken from the settings when the run '
    'was opened. Never changes.';
COMMENT ON COLUMN payroll_runs.proration IS
    'How a month worked in part is paid in this run (T-0251): taken from the settings when the run was opened. '
    'Never changes.';

-- Fires after `payroll_runs_attach_group` (name order), so the group is known. Whatever the INSERT says is replaced:
-- the settings are the only source. The settings of another tenant are not visible here (RLS, and the tenant is named).
CREATE FUNCTION payroll_runs_take_settings() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
DECLARE
    group_day_basis   text;
    group_proration   text;
    company_day_basis text;
    company_proration text;
BEGIN
    SELECT s.day_basis, s.proration INTO group_day_basis, group_proration
    FROM payroll_calculation_settings AS s
    WHERE s.tenant_id = NEW.tenant_id AND s.pay_group_id = NEW.pay_group_id;
    SELECT s.day_basis, s.proration INTO company_day_basis, company_proration
    FROM payroll_calculation_settings AS s
    WHERE s.tenant_id = NEW.tenant_id AND s.pay_group_id IS NULL;
    NEW.day_basis := COALESCE(group_day_basis, company_day_basis, 'DAYS_30');
    NEW.proration := COALESCE(group_proration, company_proration, 'CALENDAR_DAYS');
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION payroll_runs_take_settings() FROM PUBLIC;
CREATE TRIGGER payroll_runs_take_settings BEFORE INSERT ON payroll_runs
    FOR EACH ROW EXECUTE FUNCTION payroll_runs_take_settings();

CREATE FUNCTION payroll_runs_keep_settings() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    RAISE EXCEPTION 'a payroll run keeps the calculation settings it was opened with' USING ERRCODE = '23514';
END
$fn$;
REVOKE ALL ON FUNCTION payroll_runs_keep_settings() FROM PUBLIC;
CREATE TRIGGER payroll_runs_keep_settings BEFORE UPDATE ON payroll_runs
    FOR EACH ROW WHEN (NEW.day_basis IS DISTINCT FROM OLD.day_basis OR NEW.proration IS DISTINCT FROM OLD.proration)
    EXECUTE FUNCTION payroll_runs_keep_settings();
