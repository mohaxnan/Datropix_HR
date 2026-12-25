-- 0079 — T-0242 slice 2: the employee's own check-in / check-out (self-punch) and the place of a shift.
--
-- (1) time_shift_assignments      + work_location_id: the place of an employee's shift (roadmap row A7, in part). A
--                                  SCHEDULE location policy checks the fence of the place of today's published
--                                  assignment, else the work location on the employee's record. Composite FK to
--                                  work_locations of the same company; INSERT grant only (a change is a new draft).
-- (2) time_punches                + idempotency_key (uuid) and request_hash (32 bytes, SHA-256 of the request's
--                                  direction, channel, capture instant, accuracy and mocked flag; never of the
--                                  coordinates): one self-punch per employee and key (security F3). The unique index
--                                  is (tenant_id, employee_id, idempotency_key): scoped to the employee, never per
--                                  tenant, so one employee can never get another's answer. Both set or both null, and
--                                  only on SELF_WEB / SELF_MOBILE rows. INSERT grant on the two columns.
-- (3) permissions                 `time.punch.self` (check in and out oneself) and `time.punch_position.read` (the
--                                  kept coordinates of a punch, HR admin only).
--
-- Expand only: works with the code of the release before it (no code before slice 2 writes a self-punch, and HR
-- entry and imports never set the new columns). Constraints are added NOT VALID and validated after. No tenant row is
-- written.
--
-- Written by claude-backend (card T-0242 slice 2; 0079 given by claude-orch, merges after 0078);
-- claude-db sign-off pending.

-- (1) -------------------------------------------------------------------------------------------

ALTER TABLE time_shift_assignments ADD COLUMN work_location_id uuid;

ALTER TABLE time_shift_assignments ADD CONSTRAINT time_shift_assignments_work_location_fk
    FOREIGN KEY (tenant_id, work_location_id) REFERENCES work_locations (tenant_id, id) NOT VALID;
ALTER TABLE time_shift_assignments VALIDATE CONSTRAINT time_shift_assignments_work_location_fk;

-- The place belongs to one employee's own assignment; an org-unit assignment has none.
ALTER TABLE time_shift_assignments ADD CONSTRAINT time_shift_assignments_work_location_employee
    CHECK (work_location_id IS NULL OR employee_id IS NOT NULL) NOT VALID;
ALTER TABLE time_shift_assignments VALIDATE CONSTRAINT time_shift_assignments_work_location_employee;

CREATE INDEX time_shift_assignments_work_location ON time_shift_assignments (tenant_id, work_location_id)
    WHERE work_location_id IS NOT NULL;

COMMENT ON COLUMN time_shift_assignments.work_location_id IS
    'The place of the shift (employee assignments only); a SCHEDULE location policy checks its fence (T-0242).';

GRANT INSERT (work_location_id) ON time_shift_assignments TO app_user, app_worker;

-- (2) -------------------------------------------------------------------------------------------

ALTER TABLE time_punches
    ADD COLUMN idempotency_key uuid,
    ADD COLUMN request_hash    bytea CHECK (octet_length(request_hash) = 32);

ALTER TABLE time_punches ADD CONSTRAINT time_punches_idempotency_check CHECK (
    (idempotency_key IS NULL) = (request_hash IS NULL)
    AND (idempotency_key IS NULL OR source IN ('SELF_WEB', 'SELF_MOBILE'))) NOT VALID;
ALTER TABLE time_punches VALIDATE CONSTRAINT time_punches_idempotency_check;

CREATE UNIQUE INDEX time_punches_idempotency ON time_punches (tenant_id, employee_id, idempotency_key)
    WHERE idempotency_key IS NOT NULL;

COMMENT ON COLUMN time_punches.idempotency_key IS
    'Idempotency-Key of a self-punch request: unique per employee, never per company (T-0242, security F3).';
COMMENT ON COLUMN time_punches.request_hash IS
    'SHA-256 of the self-punch request without its coordinates: tells a replay from a reused key (T-0242).';

GRANT INSERT (idempotency_key, request_hash) ON time_punches TO app_user, app_worker;

-- (3) -------------------------------------------------------------------------------------------

INSERT INTO permissions (code, module, description)
VALUES ('time.punch.self', 'time', 'Check in and out oneself where the location policy allows'),
       ('time.punch_position.read', 'time', 'View the kept coordinates of punches of people in scope')
ON CONFLICT (code) DO NOTHING;
