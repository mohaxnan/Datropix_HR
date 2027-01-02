-- 0172 — T-0288 S2d: a payroll run is sent while an attendance sheet it reads is not confirmed.
--
-- Until now a run that is paid from the confirmed sheet (0039) waited for that confirmation. Whoever prepares it may now say: pay these
-- people without attendance. Nothing of attendance is taken or paid for them. When the sheet is confirmed later, what it says about them
-- becomes differences against "paid in full", which HR settles with a later month as every difference.
--
-- (1) payroll_runs.attendance_accepted_* (new, NULL): who said so and when, for how many people, and the mark of exactly these people and
--     sheets. All four or none. Written by a calculation that was asked for with the mark, emptied by every other calculation, so a run that
--     was sent keeps what it was calculated with: a trigger refuses a change of them on a run that is not DRAFT or CALCULATED. NULL for every row of today: the run waits for the confirmation as before.
-- (2) time_sheet_unpaid_people (new, insert-only): a person whose days on a confirmed version were not in the salary of their month,
--     because his run was sent before the sheet was confirmed. Written when the version takes force: with the confirmation, or with the
--     approval of its review (0084). The stored days of the version stay as HR confirmed them; for him they are not what was paid. A trigger refuses
--     a version that is not in force.
-- (3) time_sheet_differences.cause: PAID_BEFORE, a day of such a person.
--
-- Expand only: no row changes. DEPLOY: this file, then the release on api and worker. The release before does not know (1) and would stop at
-- the lock of a run that was sent this way, and a worker before it approves a review without writing (2). So the first run is sent without a
-- confirmed sheet only once api and worker run the release.
-- ROLLBACK: with no run that has (1) and no row in (2) and (3): drop the triggers of (1) and (2) with their functions, the table and the columns, put the check of 0064 back.

-- (1) ------------------------------------------------------------------------------------------------------------------
ALTER TABLE payroll_runs
    ADD COLUMN attendance_accepted_at timestamptz,
    ADD COLUMN attendance_accepted_by_membership_id uuid,
    ADD COLUMN attendance_accepted_people integer CHECK (attendance_accepted_people > 0),
    ADD COLUMN attendance_accepted_check text CHECK (char_length(attendance_accepted_check) BETWEEN 1 AND 200),
    ADD CONSTRAINT payroll_runs_attendance_accepted CHECK (
        num_nonnulls(attendance_accepted_at, attendance_accepted_by_membership_id, attendance_accepted_people,
                     attendance_accepted_check) IN (0, 4)),
    ADD CONSTRAINT payroll_runs_attendance_accepted_by_fk FOREIGN KEY (tenant_id, attendance_accepted_by_membership_id)
        REFERENCES user_memberships (tenant_id, id);
COMMENT ON COLUMN payroll_runs.attendance_accepted_at IS
    'When somebody chose to pay the people of sheets that are not confirmed without attendance (T-0288 S2d); NULL = the run waits for the confirmation.';
COMMENT ON COLUMN payroll_runs.attendance_accepted_check IS
    'The mark of the people and sheets this was said about: other people or sheets need another yes (T-0288 S2d).';
GRANT UPDATE (attendance_accepted_at, attendance_accepted_by_membership_id, attendance_accepted_people, attendance_accepted_check)
    ON payroll_runs TO app_user, app_worker;

CREATE FUNCTION payroll_runs_keep_attendance_accepted() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF OLD.status NOT IN ('DRAFT', 'CALCULATED') THEN
        RAISE EXCEPTION 'payroll_runs: whom a run pays without attendance stays once it was sent' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION payroll_runs_keep_attendance_accepted() FROM PUBLIC;
CREATE TRIGGER payroll_runs_keep_attendance_accepted BEFORE UPDATE ON payroll_runs
    FOR EACH ROW WHEN (NEW.attendance_accepted_at IS DISTINCT FROM OLD.attendance_accepted_at
                       OR NEW.attendance_accepted_by_membership_id IS DISTINCT FROM OLD.attendance_accepted_by_membership_id
                       OR NEW.attendance_accepted_people IS DISTINCT FROM OLD.attendance_accepted_people
                       OR NEW.attendance_accepted_check IS DISTINCT FROM OLD.attendance_accepted_check)
    EXECUTE FUNCTION payroll_runs_keep_attendance_accepted();

-- (2) ------------------------------------------------------------------------------------------------------------------
CREATE TABLE time_sheet_unpaid_people (
    id           uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id    uuid        NOT NULL REFERENCES tenants (id),
    version_id   uuid        NOT NULL,
    employee_id  uuid        NOT NULL,
    created_at   timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT time_sheet_unpaid_people_one UNIQUE (tenant_id, version_id, employee_id),
    CONSTRAINT time_sheet_unpaid_people_version_fk FOREIGN KEY (tenant_id, version_id) REFERENCES time_sheet_versions (tenant_id, id),
    CONSTRAINT time_sheet_unpaid_people_employee_fk FOREIGN KEY (tenant_id, employee_id) REFERENCES employees (tenant_id, id)
);
COMMENT ON TABLE time_sheet_unpaid_people IS
    'Tenant-owned. A person whose days on a confirmed sheet were not in the salary of their month, because his run was sent before the confirmation; insert-only (T-0288 S2d).';
CREATE INDEX time_sheet_unpaid_people_employee ON time_sheet_unpaid_people (tenant_id, employee_id);

ALTER TABLE time_sheet_unpaid_people ENABLE ROW LEVEL SECURITY;
ALTER TABLE time_sheet_unpaid_people FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON time_sheet_unpaid_people
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
GRANT SELECT, INSERT (tenant_id, version_id, employee_id) ON time_sheet_unpaid_people TO app_user, app_worker;

CREATE FUNCTION time_sheet_unpaid_people_check_version() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
DECLARE
    in_force uuid;
BEGIN
    SELECT s.current_version_id INTO in_force
    FROM time_sheet_versions v JOIN time_sheets s ON s.tenant_id = v.tenant_id AND s.id = v.sheet_id
    WHERE v.tenant_id = NEW.tenant_id AND v.id = NEW.version_id FOR SHARE OF s;
    IF NOT FOUND THEN
        RETURN NEW; -- the foreign key answers
    END IF;
    IF in_force IS DISTINCT FROM NEW.version_id THEN
        RAISE EXCEPTION 'who was paid without a sheet is written beside its version in force' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION time_sheet_unpaid_people_check_version() FROM PUBLIC;
CREATE TRIGGER time_sheet_unpaid_people_check_version BEFORE INSERT ON time_sheet_unpaid_people
    FOR EACH ROW EXECUTE FUNCTION time_sheet_unpaid_people_check_version();

-- (3) ------------------------------------------------------------------------------------------------------------------
ALTER TABLE time_sheet_differences
    DROP CONSTRAINT time_sheet_differences_cause_check,
    ADD CONSTRAINT time_sheet_differences_cause_check CHECK (cause IN ('PUNCH', 'CORRECTION', 'LEAVE', 'HOLIDAY',
        'AFTER_CLOSE', 'EXCLUSION', 'EMPLOYMENT', 'SHORT_ABSENCE', 'OVERTIME_REQUEST', 'PAID_BEFORE'));
