-- T-0120 · Attendance v1 (module `time`, crate `attendance`): shifts, shift assignments, punches and
-- attendance corrections (through the approvals engine).
--   time_shifts             a company's work shifts: start / end (local Saudi time), grace minutes, work days
--   time_shift_assignments  a shift for one employee OR one org unit (and its sub-units) over a date range
--   time_punches            check-in / check-out records: manual (HR), CSV import (biometric export), correction
--   time_corrections        an employee's request to correct one day's check-in / check-out (approvals)
-- Daily attendance and the monthly summary are COMPUTED on read from these rows (card T-0120 D3); no table.
-- Every table is tenant-owned and follows the 0015 pattern: tenant_id NOT NULL + FK, UNIQUE (tenant_id, id),
-- composite FKs, ENABLE + FORCE RLS, policy tenant_isolation, column grants. app_user and app_worker get the
-- same rights (the worker applies approval decisions).

-- time_shifts -----------------------------------------------------------------------------------

CREATE TABLE time_shifts (
    id             uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id      uuid        NOT NULL REFERENCES tenants (id),
    code           text        NOT NULL CHECK (code ~ '^[A-Z][A-Z0-9_]{0,30}$'),
    name_ar        text        NOT NULL CHECK (char_length(name_ar) BETWEEN 1 AND 100),
    name_en        text        NOT NULL CHECK (char_length(name_en) BETWEEN 1 AND 100),
    -- Local Saudi time. end_time <= start_time = the shift ends the next day (overnight).
    start_time     time        NOT NULL,
    end_time       time        NOT NULL,
    -- Late arrival / early leave within the grace is not counted; beyond it the full minutes are.
    grace_minutes  integer     NOT NULL DEFAULT 0 CHECK (grace_minutes BETWEEN 0 AND 240),
    -- ISO weekdays (1 = Monday … 7 = Sunday) the shift works; the other days are the weekend.
    -- Two separate checks: a nested AND deparses differently after pg_dump/restore (restore-drill fingerprint).
    work_days      smallint[]  NOT NULL CHECK (cardinality(work_days) BETWEEN 1 AND 7)
                                        CHECK (work_days <@ ARRAY[1, 2, 3, 4, 5, 6, 7]::smallint[]),
    -- The shift of every employee without an assignment (at most one per company).
    is_default     boolean     NOT NULL DEFAULT false,
    active         boolean     NOT NULL DEFAULT true,
    created_at     timestamptz NOT NULL DEFAULT now(),
    updated_at     timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, code),
    CHECK (start_time <> end_time),
    CHECK (NOT is_default OR active)
);
CREATE UNIQUE INDEX time_shifts_default ON time_shifts (tenant_id) WHERE is_default;
CREATE TRIGGER time_shifts_updated_at BEFORE UPDATE ON time_shifts
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE time_shifts IS 'Tenant-owned. Work shifts: hours, grace minutes, work days (T-0120).';

-- time_shift_assignments ------------------------------------------------------------------------

CREATE TABLE time_shift_assignments (
    id              uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       uuid        NOT NULL REFERENCES tenants (id),
    shift_id        uuid        NOT NULL,
    -- Exactly one of the two: an employee wins over his org unit, a unit over its parent units.
    employee_id     uuid,
    org_unit_id     uuid,
    effective_from  date        NOT NULL,
    -- Inclusive; NULL = open-ended.
    effective_to    date,
    created_at      timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CHECK ((employee_id IS NULL) <> (org_unit_id IS NULL)),
    CHECK (effective_to IS NULL OR effective_to >= effective_from),
    CONSTRAINT time_shift_assignments_shift_fk FOREIGN KEY (tenant_id, shift_id) REFERENCES time_shifts (tenant_id, id),
    CONSTRAINT time_shift_assignments_employee_fk FOREIGN KEY (tenant_id, employee_id)
        REFERENCES employees (tenant_id, id),
    CONSTRAINT time_shift_assignments_org_unit_fk FOREIGN KEY (tenant_id, org_unit_id)
        REFERENCES org_units (tenant_id, id)
);
CREATE INDEX time_shift_assignments_employee ON time_shift_assignments (tenant_id, employee_id, effective_from)
    WHERE employee_id IS NOT NULL;
CREATE INDEX time_shift_assignments_org_unit ON time_shift_assignments (tenant_id, org_unit_id, effective_from)
    WHERE org_unit_id IS NOT NULL;
COMMENT ON TABLE time_shift_assignments IS 'Tenant-owned. Shift per employee or org unit over a date range (T-0120).';

-- time_punches ----------------------------------------------------------------------------------

CREATE TABLE time_punches (
    id                        uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                 uuid        NOT NULL REFERENCES tenants (id),
    employee_id               uuid        NOT NULL,
    punched_at                timestamptz NOT NULL,
    direction                 text        NOT NULL CHECK (direction IN ('IN', 'OUT')),
    source                    text        NOT NULL CHECK (source IN ('MANUAL', 'IMPORT')),
    -- Who recorded it (manual entry or import); NULL for seeded data.
    recorded_by_membership_id uuid,
    created_at                timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    -- A re-imported file adds nothing (ON CONFLICT DO NOTHING).
    UNIQUE (tenant_id, employee_id, punched_at, direction),
    CONSTRAINT time_punches_employee_fk FOREIGN KEY (tenant_id, employee_id) REFERENCES employees (tenant_id, id),
    CONSTRAINT time_punches_recorded_by_fk FOREIGN KEY (tenant_id, recorded_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
COMMENT ON TABLE time_punches IS 'Tenant-owned. Check-in / check-out records (manual or imported), append-only (T-0120).';

-- time_corrections ------------------------------------------------------------------------------

CREATE TABLE time_corrections (
    id                          uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                   uuid        NOT NULL REFERENCES tenants (id),
    employee_id                 uuid        NOT NULL,
    work_date                   date        NOT NULL,
    -- The corrected times (at least one); an APPROVED correction replaces that side of the day's punches.
    check_in_at                 timestamptz,
    check_out_at                timestamptz,
    -- Free text by the requester: stays under RLS, never logged or published.
    reason                      text        NOT NULL CHECK (char_length(reason) BETWEEN 1 AND 500),
    status                      text        NOT NULL DEFAULT 'PENDING'
                                            CHECK (status IN ('PENDING', 'APPROVED', 'REJECTED', 'CANCELLED')),
    approval_request_id         uuid,
    requested_by_membership_id  uuid,
    decided_at                  timestamptz,
    created_at                  timestamptz NOT NULL DEFAULT now(),
    updated_at                  timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CHECK (check_in_at IS NOT NULL OR check_out_at IS NOT NULL),
    CHECK (check_in_at IS NULL OR check_out_at IS NULL OR check_out_at > check_in_at),
    CHECK ((status = 'PENDING') = (decided_at IS NULL)),
    CONSTRAINT time_corrections_employee_fk FOREIGN KEY (tenant_id, employee_id) REFERENCES employees (tenant_id, id),
    CONSTRAINT time_corrections_approval_fk FOREIGN KEY (tenant_id, approval_request_id)
        REFERENCES approval_requests (tenant_id, id),
    CONSTRAINT time_corrections_requested_by_fk FOREIGN KEY (tenant_id, requested_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
-- One open correction per employee and day.
CREATE UNIQUE INDEX time_corrections_pending ON time_corrections (tenant_id, employee_id, work_date)
    WHERE status = 'PENDING';
CREATE UNIQUE INDEX time_corrections_approval ON time_corrections (tenant_id, approval_request_id)
    WHERE approval_request_id IS NOT NULL;
CREATE INDEX time_corrections_employee ON time_corrections (tenant_id, employee_id, work_date);
CREATE TRIGGER time_corrections_updated_at BEFORE UPDATE ON time_corrections
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE time_corrections IS 'Tenant-owned. Attendance corrections; approval through approval_requests (T-0120).';

-- A decided correction never changes again (the decision job is idempotent on top of this).
CREATE FUNCTION time_corrections_check_status() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF OLD.status <> 'PENDING' AND NEW.status IS DISTINCT FROM OLD.status THEN
        RAISE EXCEPTION 'attendance correction status cannot move from %', OLD.status USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION time_corrections_check_status() FROM PUBLIC;
CREATE TRIGGER time_corrections_check_status BEFORE UPDATE ON time_corrections
    FOR EACH ROW EXECUTE FUNCTION time_corrections_check_status();

-- RLS -------------------------------------------------------------------------------------------

ALTER TABLE time_shifts ENABLE ROW LEVEL SECURITY;
ALTER TABLE time_shifts FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON time_shifts
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE time_shift_assignments ENABLE ROW LEVEL SECURITY;
ALTER TABLE time_shift_assignments FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON time_shift_assignments
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE time_punches ENABLE ROW LEVEL SECURITY;
ALTER TABLE time_punches FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON time_punches
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE time_corrections ENABLE ROW LEVEL SECURITY;
ALTER TABLE time_corrections FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON time_corrections
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- Grants ----------------------------------------------------------------------------------------
-- Shifts are edited in place and never deleted (deactivate instead). Assignments may be deleted.
-- Punches are append-only (a wrong punch is fixed by a correction). Corrections are never deleted.

GRANT SELECT ON time_shifts, time_shift_assignments, time_punches, time_corrections TO app_user, app_worker;

GRANT INSERT (tenant_id, code, name_ar, name_en, start_time, end_time, grace_minutes, work_days, is_default, active)
    ON time_shifts TO app_user, app_worker;
GRANT UPDATE (name_ar, name_en, start_time, end_time, grace_minutes, work_days, is_default, active)
    ON time_shifts TO app_user, app_worker;

GRANT INSERT (tenant_id, shift_id, employee_id, org_unit_id, effective_from, effective_to)
    ON time_shift_assignments TO app_user, app_worker;
GRANT DELETE ON time_shift_assignments TO app_user, app_worker;

GRANT INSERT (tenant_id, employee_id, punched_at, direction, source, recorded_by_membership_id)
    ON time_punches TO app_user, app_worker;

GRANT INSERT (tenant_id, employee_id, work_date, check_in_at, check_out_at, reason, status, approval_request_id,
              requested_by_membership_id, decided_at)
    ON time_corrections TO app_user, app_worker;
GRANT UPDATE (status, approval_request_id, decided_at) ON time_corrections TO app_user, app_worker;

-- Permission catalog (global, no runtime grant): the codes the attendance crate checks.
INSERT INTO permissions (code, module, description)
VALUES ('time.attendance.read', 'time', 'View shifts, punches, attendance and corrections of people in scope'),
       ('time.punch.manage', 'time', 'Record punches by hand and import punch files for people in scope'),
       ('time.shift.manage', 'time', 'Manage shifts and shift assignments'),
       ('time.correction.submit', 'time', 'Request an attendance correction for oneself'),
       ('time.correction.submit_on_behalf', 'time', 'Request an attendance correction for another employee in scope')
ON CONFLICT (code) DO NOTHING;
