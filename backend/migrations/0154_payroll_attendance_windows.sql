-- 0154 — T-0288 S1: the cut-off day of a pay group: its run counts attendance from one cut-off day to the next.
--
-- (1) payroll_pay_groups.cutoff_day (new, NULL): 1 to 31, the last day in a shorter month; NULL = the calendar month, as before. Only
--     with an attendance source of the group's own that is LIVE or NONE: the confirmed sheet is for whole months until S2.
-- (2) payroll_pay_group_windows (new): the last day counted in one month, set by hand for this month only.
-- (3) payroll_runs.window_from, window_to (new, NULL): the days whose attendance and leave the run counts, both or none; NULL = its
--     calendar month. Written when the run is opened and by (2) while it was never sent; never after it was sent or locked once.
--     payroll_runs.counted_from (new, NULL): the earliest day its last calculation counted for anybody, when that is before the
--     first day of the run (somebody who came from a group with a cut-off). The locks of past days read it.
--
-- No amount changes on the day this arrives: no group has a cut-off day, and NULL everywhere means what it meant before. Expand only:
-- one table and nullable columns without a default (no backfill), no new permission. The release before runs on it and does not know
-- the windows: a cut-off day is set only after its last api and worker are gone, or they would calculate the calendar month.
-- INSERT on (2) goes to both runtime roles, as for the other tables with a composite foreign key; only the api changes and deletes.
--
-- Written by claude-backend (card T-0288; 0154 given by claude-orch), claude-db sign-off pending.

-- (1) ---------------------------------------------------------------------------------------------------------------

ALTER TABLE payroll_pay_groups
    ADD COLUMN cutoff_day smallint CONSTRAINT payroll_pay_groups_cutoff_day CHECK (cutoff_day BETWEEN 1 AND 31),
    ADD CONSTRAINT payroll_pay_groups_cutoff_source
        CHECK (cutoff_day IS NULL OR COALESCE(attendance_source IN ('LIVE', 'NONE'), false));
COMMENT ON COLUMN payroll_pay_groups.cutoff_day IS
    'The last day of the month whose attendance the run of that month counts, the last day in a shorter month (T-0288); NULL = the '
    'calendar month.';
GRANT UPDATE (cutoff_day) ON payroll_pay_groups TO app_user;

-- (2) ---------------------------------------------------------------------------------------------------------------

CREATE TABLE payroll_pay_group_windows (
    id            uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id     uuid        NOT NULL REFERENCES tenants (id),
    pay_group_id  uuid        NOT NULL,
    month         date        NOT NULL CONSTRAINT payroll_pay_group_windows_month CHECK (extract(day FROM month) = 1),
    ends_on       date        NOT NULL,
    created_at    timestamptz NOT NULL DEFAULT now(),
    updated_at    timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT payroll_pay_group_windows_one UNIQUE (tenant_id, pay_group_id, month),
    CONSTRAINT payroll_pay_group_windows_ends_on CHECK (ends_on >= month AND ends_on < (month + interval '1 month')),
    CONSTRAINT payroll_pay_group_windows_group_fk FOREIGN KEY (tenant_id, pay_group_id)
        REFERENCES payroll_pay_groups (tenant_id, id)
);
CREATE TRIGGER payroll_pay_group_windows_updated_at BEFORE UPDATE ON payroll_pay_group_windows
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE payroll_pay_group_windows IS
    'Tenant-owned. The last day counted in one month of a pay group, set by hand for that month only (T-0288). No row = the cut-off day.';

ALTER TABLE payroll_pay_group_windows ENABLE ROW LEVEL SECURITY;
ALTER TABLE payroll_pay_group_windows FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON payroll_pay_group_windows
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

GRANT SELECT, INSERT (tenant_id, pay_group_id, month, ends_on) ON payroll_pay_group_windows TO app_user, app_worker;
GRANT UPDATE (ends_on), DELETE ON payroll_pay_group_windows TO app_user;

-- (3) ---------------------------------------------------------------------------------------------------------------

ALTER TABLE payroll_runs
    ADD COLUMN window_from  date,
    ADD COLUMN window_to    date,
    ADD COLUMN counted_from date,
    ADD CONSTRAINT payroll_runs_window CHECK (
        (window_from IS NULL) = (window_to IS NULL)
        AND window_from <= period_start AND window_to BETWEEN period_start AND period_end),
    ADD CONSTRAINT payroll_runs_counted_from CHECK (counted_from < period_start);
COMMENT ON COLUMN payroll_runs.window_from IS
    'The first day whose attendance and leave this run counts (T-0288), with window_to; NULL = its calendar month.';
COMMENT ON COLUMN payroll_runs.window_to IS
    'The last day whose attendance and leave this run counts (T-0288); NULL = its calendar month.';
COMMENT ON COLUMN payroll_runs.counted_from IS
    'The earliest day the last calculation counted for anybody, when it is before the first day of the run (T-0288).';
GRANT UPDATE (window_from, window_to, counted_from) ON payroll_runs TO app_user, app_worker;

CREATE FUNCTION payroll_runs_keep_window() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF OLD.status NOT IN ('DRAFT', 'CALCULATED') OR OLD.reopen_count > 0 THEN
        RAISE EXCEPTION 'payroll_runs: the days a run counts stay once it was sent or locked' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION payroll_runs_keep_window() FROM PUBLIC;
CREATE TRIGGER payroll_runs_keep_window BEFORE UPDATE ON payroll_runs
    FOR EACH ROW WHEN (NEW.window_from IS DISTINCT FROM OLD.window_from OR NEW.window_to IS DISTINCT FROM OLD.window_to)
    EXECUTE FUNCTION payroll_runs_keep_window();
