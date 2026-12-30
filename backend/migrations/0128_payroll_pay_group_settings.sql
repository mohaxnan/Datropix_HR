-- 0128 — T-0280 S1: what a pay group chooses for itself: pay day, attendance source, sharing of the payslips.
--
-- (1) payroll_runs + attendance_source, pay_date, payslips_shared_from
--       attendance_source     where the run takes attendance from, when its pay group had chosen that as the run was opened
--                             (trigger, never changed after). NULL (every row from before) = the company's setting, as today.
--       pay_date              the pay day of the group in the run's month, written when the run is locked. Shown and
--                             proposed only: no amount follows it.
--       payslips_shared_from  the first day the employees see the payslips of the run, written when it is locked. NULL (every
--                             row from before) = from the lock on, as today.
-- (2) payroll_pay_groups + pay_day, attendance_source, payslip_sharing, payslip_share_after_days, payslip_email,
--     settings_version. The defaults are the behaviour before: no pay day, the company's attendance source, payslips shown
--     and told as soon as the run is locked, by e-mail as the company and the person chose.
-- (3) notifications + in_app_only: the notice is shown in the app and never goes by e-mail (instant or digest). false = as
--     before.
-- (4) payroll_pay_group_managers (review of 0127) + position: the order the managers were saved in (rows from before: 0, then
--     by time). A pre-hire membership (0090) is no manager, as it holds no role: trigger.
--
-- Expand only: constant defaults, no row rewritten, no new table, no new permission. The release before this one opens runs
-- through the replaced trigger function and names none of the columns; it would show a payslip before its day and calculate
-- a run from the company's attendance source, so a group chooses only once api and worker both run this release.
-- payroll_runs is locked first, as opening a run does.
--
-- Written by claude-backend (card T-0280 S1; 0128 given by claude-orch), claude-db sign-off pending.

-- (1) ---------------------------------------------------------------------------------------------------------------

ALTER TABLE payroll_runs
    ADD COLUMN attendance_source text CONSTRAINT payroll_runs_attendance_source
        CHECK (attendance_source IN ('CONFIRMED_SHEET', 'LIVE', 'NONE')),
    ADD COLUMN pay_date date,
    ADD COLUMN payslips_shared_from date;
COMMENT ON COLUMN payroll_runs.attendance_source IS
    'Where this run takes attendance from, as its pay group had chosen when the run was opened (T-0280); NULL = the '
    'company''s setting. Never changes.';
COMMENT ON COLUMN payroll_runs.payslips_shared_from IS
    'The first day the employees see the payslips of this run (T-0280), written at the lock; NULL = from the lock on.';
GRANT UPDATE (pay_date, payslips_shared_from) ON payroll_runs TO app_user, app_worker;

-- (2) ---------------------------------------------------------------------------------------------------------------

ALTER TABLE payroll_pay_groups
    ADD COLUMN pay_day                  smallint CONSTRAINT payroll_pay_groups_pay_day CHECK (pay_day BETWEEN 1 AND 31),
    ADD COLUMN attendance_source        text CONSTRAINT payroll_pay_groups_attendance_source
        CHECK (attendance_source IN ('CONFIRMED_SHEET', 'LIVE', 'NONE')),
    ADD COLUMN payslip_sharing          boolean  NOT NULL DEFAULT true,
    ADD COLUMN payslip_share_after_days smallint CONSTRAINT payroll_pay_groups_share_after_days
        CHECK (payslip_share_after_days BETWEEN 0 AND 31),
    ADD COLUMN payslip_email            boolean  NOT NULL DEFAULT true,
    ADD COLUMN settings_version         integer  NOT NULL DEFAULT 1
        CONSTRAINT payroll_pay_groups_settings_version CHECK (settings_version >= 1);
COMMENT ON COLUMN payroll_pay_groups.pay_day IS
    'The day of the month the salary is paid, the last day in a shorter month (T-0280); NULL = not stated.';
COMMENT ON COLUMN payroll_pay_groups.payslip_share_after_days IS
    'Days after the pay day (without one: after the lock) from which employees see their payslips; NULL = from the lock on.';
GRANT UPDATE (pay_day, attendance_source, payslip_sharing, payslip_share_after_days, payslip_email, settings_version)
    ON payroll_pay_groups TO app_user, app_worker;

-- The function of 0126 with the attendance source of the group. The group is known: `payroll_runs_attach_group` fires first.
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
    NEW.attendance_source := (SELECT g.attendance_source FROM payroll_pay_groups AS g
                              WHERE g.tenant_id = NEW.tenant_id AND g.id = NEW.pay_group_id);
    RETURN NEW;
END
$fn$;

DROP TRIGGER payroll_runs_keep_settings ON payroll_runs;
CREATE TRIGGER payroll_runs_keep_settings BEFORE UPDATE ON payroll_runs
    FOR EACH ROW WHEN (NEW.day_basis IS DISTINCT FROM OLD.day_basis OR NEW.proration IS DISTINCT FROM OLD.proration
                       OR NEW.joiner_difference IS DISTINCT FROM OLD.joiner_difference
                       OR NEW.attendance_source IS DISTINCT FROM OLD.attendance_source)
    EXECUTE FUNCTION payroll_runs_keep_settings();

-- (3) ---------------------------------------------------------------------------------------------------------------

ALTER TABLE notifications ADD COLUMN in_app_only boolean NOT NULL DEFAULT false;
COMMENT ON COLUMN notifications.in_app_only IS
    'Shown in the app only: never collected for an e-mail or a digest (T-0280).';
GRANT INSERT (in_app_only) ON notifications TO app_user, app_worker;

-- (4) ---------------------------------------------------------------------------------------------------------------

ALTER TABLE payroll_pay_group_managers
    ADD COLUMN position smallint NOT NULL DEFAULT 0
        CONSTRAINT payroll_pay_group_managers_position CHECK (position >= 0);
COMMENT ON COLUMN payroll_pay_group_managers.position IS
    'The place in the list as it was saved, from 1 on; 0 = a row from before 0128. Shown only: it gives no right.';
GRANT INSERT (position), UPDATE (position) ON payroll_pay_group_managers TO app_user, app_worker;

CREATE FUNCTION payroll_pay_group_managers_not_prehire() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF EXISTS (SELECT 1 FROM public.user_memberships AS m
               WHERE m.tenant_id = NEW.tenant_id AND m.id = NEW.membership_id AND m.kind = 'prehire') THEN
        RAISE EXCEPTION 'payroll_pay_group_managers: a pre-hire membership holds no role' USING ERRCODE = '42501';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION payroll_pay_group_managers_not_prehire() FROM PUBLIC;
CREATE TRIGGER payroll_pay_group_managers_not_prehire BEFORE INSERT OR UPDATE OF membership_id ON payroll_pay_group_managers
    FOR EACH ROW EXECUTE FUNCTION payroll_pay_group_managers_not_prehire();
