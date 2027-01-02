-- 0178 — T-0294: an unpaid leave that was approved, or taken back, after the run of its month was locked, and that no attendance sheet
-- settles. HR corrects the payslip, or leaves it as it was paid, with a reason.
--
-- payroll_late_leave_left (new): one row = a locked payslip that HR left. It holds for exactly the days and the amount HR saw
--     (`facts_digest`): when one of them moves, the row no longer fits and the payslip is asked about again. Taking it back, or leaving the
--     payslip again after such a change, ends the row (`ended_at`, `ended_by_membership_id`) and keeps it. At most one row per payslip
--     stands. An ended row never changes again.
--
-- No key to the payslip: a run that is opened again writes its payslips anew. A run that was ever locked is never deleted, so the keys to
-- the run and the employee are enough.
--
-- No amount, payslip or run is read or written. Expand only: the release before runs on it and does not know the table.
-- Rollback: drop the table and its trigger function; lost is which payslips were left and why, and they are asked about again.
--
-- Written by claude-backend (card T-0294; 0178 given by claude-orch); the claude-db sign-off and the hash are in AREA.md.

CREATE TABLE payroll_late_leave_left (
    id                     uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id              uuid        NOT NULL REFERENCES tenants (id),
    -- The locked run with the payslip.
    run_id                 uuid        NOT NULL,
    employee_id            uuid        NOT NULL,
    -- Hundredths of a day that the salary took too little; below zero = too much. 0 is possible: two days that differ in both directions.
    days_x100              integer     NOT NULL CHECK (days_x100 BETWEEN -10000 AND 10000),
    -- Halalas, below zero = it was not taken from him; NULL = the wage of that month is not known.
    amount                 bigint,
    -- sha256 of the days and the amount HR saw.
    facts_digest           text        NOT NULL CHECK (facts_digest ~ '^[0-9a-f]{64}$'),
    -- Free text: stays under RLS, never logged or audited.
    reason                 text        NOT NULL CHECK (char_length(reason) BETWEEN 10 AND 300),
    left_by_membership_id  uuid        NOT NULL,
    -- The time of the row, not of its transaction, which may have waited for the run.
    left_at                timestamptz NOT NULL DEFAULT clock_timestamp(),
    ended_by_membership_id uuid,
    ended_at               timestamptz,
    UNIQUE (tenant_id, id),
    CONSTRAINT payroll_late_leave_left_ended CHECK (num_nonnulls(ended_by_membership_id, ended_at) IN (0, 2)),
    CONSTRAINT payroll_late_leave_left_run_fk FOREIGN KEY (tenant_id, run_id)
        REFERENCES payroll_runs (tenant_id, id),
    CONSTRAINT payroll_late_leave_left_employee_fk FOREIGN KEY (tenant_id, employee_id)
        REFERENCES employees (tenant_id, id),
    CONSTRAINT payroll_late_leave_left_left_by_fk FOREIGN KEY (tenant_id, left_by_membership_id)
        REFERENCES user_memberships (tenant_id, id),
    CONSTRAINT payroll_late_leave_left_ended_by_fk FOREIGN KEY (tenant_id, ended_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
CREATE UNIQUE INDEX payroll_late_leave_left_standing
    ON payroll_late_leave_left (tenant_id, run_id, employee_id) WHERE ended_at IS NULL;
COMMENT ON TABLE payroll_late_leave_left IS
    'Tenant-owned. A locked payslip that took another unpaid leave than is right and that HR left as it was paid, with a reason (T-0294).';

CREATE FUNCTION payroll_late_leave_left_ended_once() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    RAISE EXCEPTION 'an ended answer about a late unpaid leave cannot change' USING ERRCODE = '23514';
END
$fn$;
REVOKE ALL ON FUNCTION payroll_late_leave_left_ended_once() FROM PUBLIC;
CREATE TRIGGER payroll_late_leave_left_ended_once BEFORE UPDATE ON payroll_late_leave_left
    FOR EACH ROW WHEN (OLD.ended_at IS NOT NULL)
    EXECUTE FUNCTION payroll_late_leave_left_ended_once();

ALTER TABLE payroll_late_leave_left ENABLE ROW LEVEL SECURITY;
ALTER TABLE payroll_late_leave_left FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON payroll_late_leave_left
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
-- The worker reads settlements, which name what is open.
GRANT SELECT ON payroll_late_leave_left TO app_user, app_worker;
GRANT INSERT (tenant_id, run_id, employee_id, days_x100, amount, facts_digest, reason, left_by_membership_id)
    ON payroll_late_leave_left TO app_user;
GRANT UPDATE (ended_by_membership_id, ended_at) ON payroll_late_leave_left TO app_user;
