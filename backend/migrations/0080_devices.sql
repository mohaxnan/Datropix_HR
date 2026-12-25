-- 0080 — T-0242 slice 3: device binding of the phone channel (one phone per employee).
--
-- (1) time_devices                one row per phone an employee used or asked for: the SHA-256 of
--                                  (tenant id || the app's 32-byte random key), never the key itself; platform and
--                                  label (both optional: a phone bound on its first request sends neither); status
--                                  PENDING (a binding request waits in approval) -> ACTIVE -> REPLACED / RELEASED, or
--                                  PENDING -> REJECTED / CANCELLED / FAILED. Partial unique indexes: one ACTIVE phone per
--                                  employee, one ACTIVE key hash per company, one PENDING request per employee. A
--                                  trigger allows only those status moves and freezes an ended row. No IMEI, serial,
--                                  advertising id or phone number; `last_seen_on` is a date (no movement history).
-- (2) time_punches.device_id      composite FK (tenant_id, device_id, employee_id) -> time_devices: a punch names a
--                                  phone of the same company AND of the same employee (the column exists since 0072).
-- (3) permission                  `time.device.manage` (an employee's phones: list, release; the binding mode setting).
--
-- The request type `time.device_binding` is created by the module (`attendance::ensure_setup`), never here: no
-- tenant row is written. Expand only: works with the code of the release before it (nothing wrote device_id). The FK
-- is added NOT VALID and validated after.
--
-- Written by claude-backend (card T-0242 slice 3; 0080 given by claude-orch, merges after 0079);
-- claude-db sign-off pending.

-- (1) -------------------------------------------------------------------------------------------

CREATE TABLE time_devices (
    id                         uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                  uuid        NOT NULL REFERENCES tenants (id),
    employee_id                uuid        NOT NULL,
    -- SHA-256 of (tenant id bytes || device key bytes): the same phone in two companies is two unrelated values.
    key_hash                   bytea       NOT NULL CHECK (octet_length(key_hash) = 32),
    platform                   text        CHECK (platform IN ('IOS', 'ANDROID')),
    label                      text        CHECK (char_length(btrim(label)) BETWEEN 1 AND 60),
    status                     text        NOT NULL DEFAULT 'PENDING'
                                           CHECK (status IN ('PENDING', 'ACTIVE', 'REPLACED', 'RELEASED',
                                                             'REJECTED', 'CANCELLED', 'FAILED')),
    -- FIRST_BIND: bound by itself on the first phone request (no active phone); REQUEST: through an approval (its
    -- approval request is set right after the row is written, in the same transaction; a FIRST_BIND row never has one).
    origin                     text        NOT NULL CHECK (origin IN ('FIRST_BIND', 'REQUEST')),
    approval_request_id        uuid,
    requested_at               timestamptz NOT NULL DEFAULT now(),
    bound_at                   timestamptz,
    last_seen_on               date,
    ended_at                   timestamptz,
    released_by_membership_id  uuid,
    -- Free text, under RLS, never logged or audited.
    release_reason             text        CHECK (char_length(btrim(release_reason)) BETWEEN 1 AND 300),
    UNIQUE (tenant_id, id),
    CONSTRAINT time_devices_employee_key UNIQUE (tenant_id, id, employee_id),
    CHECK (origin = 'REQUEST' OR approval_request_id IS NULL),
    CHECK ((status IN ('ACTIVE', 'REPLACED', 'RELEASED')) = (bound_at IS NOT NULL)),
    CHECK ((status IN ('PENDING', 'ACTIVE')) = (ended_at IS NULL)),
    CHECK ((status = 'RELEASED') = (released_by_membership_id IS NOT NULL)),
    CHECK ((status = 'RELEASED') = (release_reason IS NOT NULL)),
    CHECK (origin = 'REQUEST' OR status <> 'PENDING'),
    CONSTRAINT time_devices_employee_fk FOREIGN KEY (tenant_id, employee_id)
        REFERENCES employees (tenant_id, id),
    CONSTRAINT time_devices_approval_fk FOREIGN KEY (tenant_id, approval_request_id)
        REFERENCES approval_requests (tenant_id, id),
    CONSTRAINT time_devices_released_by_fk FOREIGN KEY (tenant_id, released_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
CREATE UNIQUE INDEX time_devices_one_active_per_employee ON time_devices (tenant_id, employee_id)
    WHERE status = 'ACTIVE';
CREATE UNIQUE INDEX time_devices_one_active_per_key ON time_devices (tenant_id, key_hash)
    WHERE status = 'ACTIVE';
CREATE UNIQUE INDEX time_devices_one_pending_per_employee ON time_devices (tenant_id, employee_id)
    WHERE status = 'PENDING';
CREATE UNIQUE INDEX time_devices_approval ON time_devices (tenant_id, approval_request_id)
    WHERE approval_request_id IS NOT NULL;
-- HR's list of one employee's phones.
CREATE INDEX time_devices_employee ON time_devices (tenant_id, employee_id, requested_at);
COMMENT ON TABLE time_devices IS
    'Tenant-owned. PII: the phones an employee punches from (T-0242 slice 3). Key hash only, never the key.';
COMMENT ON COLUMN time_devices.key_hash IS
    'SHA-256(tenant id || 32-byte device key). SECURITY: never in logs, audit, approval payloads or answers.';
COMMENT ON COLUMN time_devices.last_seen_on IS 'Saudi date of the last phone request, at most one write a day.';

-- Status moves: PENDING -> ACTIVE / REJECTED / CANCELLED / FAILED; ACTIVE -> REPLACED / RELEASED. An ended row (any
-- other status) never changes again; while a row stays PENDING or ACTIVE only `last_seen_on` may change, and a
-- PENDING row without an approval request may get one (once). A status move never changes the approval request.
CREATE FUNCTION time_devices_check() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF NEW.status IS NOT DISTINCT FROM OLD.status THEN
        IF OLD.status NOT IN ('PENDING', 'ACTIVE')
           AND (NEW.last_seen_on IS DISTINCT FROM OLD.last_seen_on OR NEW.ended_at IS DISTINCT FROM OLD.ended_at
                OR NEW.bound_at IS DISTINCT FROM OLD.bound_at
                OR NEW.approval_request_id IS DISTINCT FROM OLD.approval_request_id
                OR NEW.released_by_membership_id IS DISTINCT FROM OLD.released_by_membership_id
                OR NEW.release_reason IS DISTINCT FROM OLD.release_reason) THEN
            RAISE EXCEPTION 'an ended device row cannot change' USING ERRCODE = '23514';
        END IF;
        IF OLD.status IN ('PENDING', 'ACTIVE')
           AND (NEW.ended_at IS DISTINCT FROM OLD.ended_at OR NEW.bound_at IS DISTINCT FROM OLD.bound_at
                OR NEW.released_by_membership_id IS DISTINCT FROM OLD.released_by_membership_id
                OR NEW.release_reason IS DISTINCT FROM OLD.release_reason
                OR (NEW.approval_request_id IS DISTINCT FROM OLD.approval_request_id
                    AND NOT (OLD.status = 'PENDING' AND OLD.approval_request_id IS NULL))) THEN
            RAISE EXCEPTION 'only last_seen_on changes without a status move' USING ERRCODE = '23514';
        END IF;
        RETURN NEW;
    END IF;
    IF NEW.approval_request_id IS DISTINCT FROM OLD.approval_request_id THEN
        RAISE EXCEPTION 'a status move keeps the approval request' USING ERRCODE = '23514';
    END IF;
    IF NOT ((OLD.status = 'PENDING' AND NEW.status IN ('ACTIVE', 'REJECTED', 'CANCELLED', 'FAILED'))
            OR (OLD.status = 'ACTIVE' AND NEW.status IN ('REPLACED', 'RELEASED'))) THEN
        RAISE EXCEPTION 'device status cannot move from % to %', OLD.status, NEW.status USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION time_devices_check() FROM PUBLIC;
CREATE TRIGGER time_devices_check BEFORE UPDATE ON time_devices
    FOR EACH ROW EXECUTE FUNCTION time_devices_check();

ALTER TABLE time_devices ENABLE ROW LEVEL SECURITY;
ALTER TABLE time_devices FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON time_devices
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- No DELETE: a device row is history (who punched from which phone) and ends by a status.
GRANT SELECT ON time_devices TO app_user, app_worker;
GRANT INSERT (tenant_id, employee_id, key_hash, platform, label, status, origin, approval_request_id, bound_at,
              last_seen_on)
    ON time_devices TO app_user, app_worker;
-- `approval_request_id`: a binding request row is written first, then its approval request names it (entity_ref) and
-- the row gets the request's id (the short-absence pattern, 0051); the trigger allows that once, on a PENDING row.
GRANT UPDATE (status, bound_at, last_seen_on, ended_at, approval_request_id, released_by_membership_id, release_reason)
    ON time_devices TO app_user, app_worker;

-- (2) -------------------------------------------------------------------------------------------

ALTER TABLE time_punches ADD CONSTRAINT time_punches_device_fk
    FOREIGN KEY (tenant_id, device_id, employee_id) REFERENCES time_devices (tenant_id, id, employee_id) NOT VALID;
ALTER TABLE time_punches VALIDATE CONSTRAINT time_punches_device_fk;

-- A phone is named only on a phone punch.
ALTER TABLE time_punches ADD CONSTRAINT time_punches_device_source
    CHECK (device_id IS NULL OR source = 'SELF_MOBILE') NOT VALID;
ALTER TABLE time_punches VALIDATE CONSTRAINT time_punches_device_source;

CREATE INDEX time_punches_device ON time_punches (tenant_id, device_id) WHERE device_id IS NOT NULL;

-- (3) -------------------------------------------------------------------------------------------

INSERT INTO permissions (code, module, description)
VALUES ('time.device.manage', 'time', 'Manage the bound phones of employees in scope and the device binding mode')
ON CONFLICT (code) DO NOTHING;
