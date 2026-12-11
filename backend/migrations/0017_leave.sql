-- T-0118 · Leave v1 (domain-model §3 + §8): tables of the `leave` crate, and the employee ↔ user link.
--   employees.membership_id  the employee's own user in this company (self-service, manager chain of approvals)
--   leave_types              labour-law parameters AS DATA, versioned: a law change = a new row (effective_from)
--   leave_holidays           public holidays that are not working days (seeded with the Saudi official holidays)
--   leave_balances           per employee + type: manual adjustments (opening balance) and the days used
--   leave_requests           one leave request; approval runs in the approvals engine (approval_request_id)
-- Every table is tenant-owned and follows the 0015 pattern: tenant_id NOT NULL + FK, UNIQUE (tenant_id, id),
-- composite FKs, ENABLE + FORCE RLS, policy tenant_isolation, column grants. app_user and app_worker get the
-- same rights (the worker applies approval decisions).
-- No GLOBAL table (a global table needs an ADR): the law defaults ship in the crate and are copied into each
-- tenant's rows on first use (card T-0118 D1). Quantities: whole days on requests, hundredths of a day
-- (`*_x100`, integers) on balances (D2). Pay ratios in basis points (10000 = full pay).

-- employees.membership_id -----------------------------------------------------------------------

ALTER TABLE employees ADD COLUMN membership_id uuid;
ALTER TABLE employees ADD CONSTRAINT employees_membership_fk FOREIGN KEY (tenant_id, membership_id)
    REFERENCES user_memberships (tenant_id, id);
CREATE UNIQUE INDEX employees_membership ON employees (tenant_id, membership_id) WHERE membership_id IS NOT NULL;
GRANT INSERT (membership_id), UPDATE (membership_id) ON employees TO app_user, app_worker;

-- leave_types -----------------------------------------------------------------------------------

CREATE TABLE leave_types (
    id                   uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id            uuid        NOT NULL REFERENCES tenants (id),
    code                 text        NOT NULL CHECK (code ~ '^[a-z][a-z0-9_]{0,30}$'),
    -- The version is valid from this civil date until the next version of the same code.
    effective_from       date        NOT NULL,
    name_ar              text        NOT NULL CHECK (char_length(name_ar) BETWEEN 1 AND 100),
    name_en              text        NOT NULL CHECK (char_length(name_en) BETWEEN 1 AND 100),
    enabled              boolean     NOT NULL DEFAULT true,
    -- ACCRUAL: earned per day of service (annual); SICK_TIERS: pay tiers over a rolling year; NONE: per request.
    balance_rule         text        NOT NULL CHECK (balance_rule IN ('ACCRUAL', 'SICK_TIERS', 'NONE')),
    day_count            text        NOT NULL CHECK (day_count IN ('CALENDAR', 'WORKING')),
    -- ACCRUAL: days per year of service, and from `threshold_years` of service on.
    annual_days          integer     CHECK (annual_days BETWEEN 0 AND 366),
    annual_days_after    integer     CHECK (annual_days_after BETWEEN 0 AND 366),
    threshold_years      integer     CHECK (threshold_years BETWEEN 1 AND 50),
    -- [{days, pay_bp}] in order (SICK_TIERS), or NULL; pay_bp = the pay of every other type.
    pay_tiers            jsonb       CHECK (pay_tiers IS NULL OR (jsonb_typeof(pay_tiers) = 'array'
                                            AND jsonb_array_length(pay_tiers) BETWEEN 1 AND 10)),
    pay_bp               integer     NOT NULL DEFAULT 10000 CHECK (pay_bp BETWEEN 0 AND 10000),
    min_days             integer     CHECK (min_days BETWEEN 1 AND 366),
    max_days             integer     CHECK (max_days BETWEEN 1 AND 366),
    once_per_employment  boolean     NOT NULL DEFAULT false,
    min_service_days     integer     NOT NULL DEFAULT 0 CHECK (min_service_days BETWEEN 0 AND 36600),
    gender               text        CHECK (gender IN ('MALE', 'FEMALE')),
    created_at           timestamptz NOT NULL DEFAULT now(),
    updated_at           timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, code, effective_from),
    CHECK (min_days IS NULL OR max_days IS NULL OR min_days <= max_days),
    CHECK ((balance_rule = 'ACCRUAL') = (annual_days IS NOT NULL AND annual_days_after IS NOT NULL
                                         AND threshold_years IS NOT NULL)),
    CHECK ((balance_rule = 'SICK_TIERS') = (pay_tiers IS NOT NULL))
);
CREATE TRIGGER leave_types_updated_at BEFORE UPDATE ON leave_types
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE leave_types IS
    'Tenant-owned. Leave types: labour-law parameters as data, versioned by effective_from (T-0118).';

-- leave_holidays --------------------------------------------------------------------------------

CREATE TABLE leave_holidays (
    id            uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id     uuid        NOT NULL REFERENCES tenants (id),
    holiday_date  date        NOT NULL,
    code          text        NOT NULL CHECK (code ~ '^[A-Z][A-Z0-9_]{0,40}$'),
    name_ar       text        NOT NULL CHECK (char_length(name_ar) BETWEEN 1 AND 100),
    name_en       text        NOT NULL CHECK (char_length(name_en) BETWEEN 1 AND 100),
    created_at    timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, holiday_date)
);
COMMENT ON TABLE leave_holidays IS
    'Tenant-owned. Public holidays (not working days for leave counting); seeded with the Saudi official holidays.';

-- leave_balances --------------------------------------------------------------------------------

CREATE TABLE leave_balances (
    id               uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id        uuid        NOT NULL REFERENCES tenants (id),
    employee_id      uuid        NOT NULL,
    leave_type_code  text        NOT NULL CHECK (leave_type_code ~ '^[a-z][a-z0-9_]{0,30}$'),
    -- Manual adjustments (opening balance, corrections), hundredths of a day; may be negative.
    adjustment_x100  bigint      NOT NULL DEFAULT 0 CHECK (adjustment_x100 BETWEEN -3660000 AND 3660000),
    -- Days of APPROVED requests, hundredths of a day (written by the decision job).
    used_x100        bigint      NOT NULL DEFAULT 0 CHECK (used_x100 BETWEEN 0 AND 36600000),
    created_at       timestamptz NOT NULL DEFAULT now(),
    updated_at       timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, employee_id, leave_type_code),
    CONSTRAINT leave_balances_employee_fk FOREIGN KEY (tenant_id, employee_id) REFERENCES employees (tenant_id, id)
);
CREATE TRIGGER leave_balances_updated_at BEFORE UPDATE ON leave_balances
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE leave_balances IS 'Tenant-owned. Leave balance adjustments and used days per employee and type.';

-- leave_requests --------------------------------------------------------------------------------

CREATE TABLE leave_requests (
    id                       uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                uuid        NOT NULL REFERENCES tenants (id),
    employee_id              uuid        NOT NULL,
    -- The type VERSION the request was counted with.
    leave_type_id            uuid        NOT NULL,
    leave_type_code          text        NOT NULL CHECK (leave_type_code ~ '^[a-z][a-z0-9_]{0,30}$'),
    start_date               date        NOT NULL,
    end_date                 date        NOT NULL,
    -- Counted days (CALENDAR or WORKING per the type).
    days                     integer     NOT NULL CHECK (days BETWEEN 1 AND 366),
    -- [{days, pay_bp}]: how the days are paid (sick tiers); one entry for other types.
    pay_breakdown            jsonb       NOT NULL CHECK (jsonb_typeof(pay_breakdown) = 'array'),
    status                   text        NOT NULL DEFAULT 'PENDING'
                                         CHECK (status IN ('PENDING', 'APPROVED', 'REJECTED', 'CANCELLED')),
    -- NULL only for imported / demo history (no approval run in this system).
    approval_request_id      uuid,
    requested_by_membership_id uuid,
    -- Free text by the requester: stays under RLS, never logged or published.
    note                     text        CHECK (char_length(note) <= 500),
    decided_at               timestamptz,
    created_at               timestamptz NOT NULL DEFAULT now(),
    updated_at               timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CHECK (end_date >= start_date AND end_date - start_date <= 365),
    CHECK ((status = 'PENDING') = (decided_at IS NULL)),
    CONSTRAINT leave_requests_employee_fk FOREIGN KEY (tenant_id, employee_id) REFERENCES employees (tenant_id, id),
    CONSTRAINT leave_requests_type_fk FOREIGN KEY (tenant_id, leave_type_id) REFERENCES leave_types (tenant_id, id),
    CONSTRAINT leave_requests_approval_fk FOREIGN KEY (tenant_id, approval_request_id)
        REFERENCES approval_requests (tenant_id, id),
    CONSTRAINT leave_requests_requested_by_fk FOREIGN KEY (tenant_id, requested_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
CREATE INDEX leave_requests_employee ON leave_requests (tenant_id, employee_id, start_date);
CREATE UNIQUE INDEX leave_requests_approval ON leave_requests (tenant_id, approval_request_id)
    WHERE approval_request_id IS NOT NULL;
CREATE INDEX leave_requests_status ON leave_requests (tenant_id, status, start_date);
CREATE TRIGGER leave_requests_updated_at BEFORE UPDATE ON leave_requests
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE leave_requests IS 'Tenant-owned. Leave requests; approval through approval_requests (T-0118).';

-- A decided request never changes again (the decision job is idempotent on top of this).
CREATE FUNCTION leave_requests_check_status() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF OLD.status <> 'PENDING' AND NEW.status IS DISTINCT FROM OLD.status THEN
        RAISE EXCEPTION 'leave request status cannot move from %', OLD.status USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION leave_requests_check_status() FROM PUBLIC;
CREATE TRIGGER leave_requests_check_status BEFORE UPDATE ON leave_requests
    FOR EACH ROW EXECUTE FUNCTION leave_requests_check_status();

-- RLS -------------------------------------------------------------------------------------------

ALTER TABLE leave_types ENABLE ROW LEVEL SECURITY;
ALTER TABLE leave_types FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON leave_types
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE leave_holidays ENABLE ROW LEVEL SECURITY;
ALTER TABLE leave_holidays FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON leave_holidays
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE leave_balances ENABLE ROW LEVEL SECURITY;
ALTER TABLE leave_balances FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON leave_balances
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE leave_requests ENABLE ROW LEVEL SECURITY;
ALTER TABLE leave_requests FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON leave_requests
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- Grants ----------------------------------------------------------------------------------------
-- Types are versioned (new row), never deleted; `enabled` and the names may change in place.
-- Holidays may be added and deleted. Balances and requests are never deleted.

GRANT SELECT ON leave_types, leave_holidays, leave_balances, leave_requests TO app_user, app_worker;

GRANT INSERT (tenant_id, code, effective_from, name_ar, name_en, enabled, balance_rule, day_count, annual_days,
              annual_days_after, threshold_years, pay_tiers, pay_bp, min_days, max_days, once_per_employment,
              min_service_days, gender)
    ON leave_types TO app_user, app_worker;
GRANT UPDATE (name_ar, name_en, enabled) ON leave_types TO app_user, app_worker;

GRANT INSERT (tenant_id, holiday_date, code, name_ar, name_en) ON leave_holidays TO app_user, app_worker;
GRANT DELETE ON leave_holidays TO app_user, app_worker;

GRANT INSERT (tenant_id, employee_id, leave_type_code, adjustment_x100, used_x100)
    ON leave_balances TO app_user, app_worker;
GRANT UPDATE (adjustment_x100, used_x100) ON leave_balances TO app_user, app_worker;

GRANT INSERT (tenant_id, employee_id, leave_type_id, leave_type_code, start_date, end_date, days, pay_breakdown,
              status, approval_request_id, requested_by_membership_id, note, decided_at)
    ON leave_requests TO app_user, app_worker;
GRANT UPDATE (status, approval_request_id, decided_at) ON leave_requests TO app_user, app_worker;

-- Permission catalog (global, no runtime grant): the codes the leave crate checks.
INSERT INTO permissions (code, module, description)
VALUES ('leave.request.read', 'leave', 'View leave types, holidays, balances and leave requests of people in scope'),
       ('leave.request.submit', 'leave', 'Request leave for oneself'),
       ('leave.request.submit_on_behalf', 'leave', 'Request leave for another employee in scope'),
       ('leave.type.manage', 'leave', 'Manage leave types, public holidays and balance adjustments')
ON CONFLICT (code) DO NOTHING;
