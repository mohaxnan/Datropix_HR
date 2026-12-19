-- 0067 — T-0237 slice 1: named attendance policies (overtime, excuse, punch correction), ordered per kind.
--
-- (1) time_policies         one named policy of one kind. `position` orders the policies of a kind: when an employee is
--                           covered by several, the lowest position wins. `rules` holds the kind's settings; the api checks
--                           their shape. SQL checks only what must never be stored: an overtime multiplier below the legal
--                           minimum (Labor Law Art. 107: the hourly wage plus 50 % of the hourly basic wage = 1.5).
-- (2) time_policy_targets   whom a policy covers when it does not cover everybody: an org unit (with its sub-units) or an
--                           employee.
--
-- Works with the code of the release before it: two new tables, no row is written, nothing else changes. A kind without
-- any row behaves as before (the api's built-in default), so no tenant row has to be written here. Names are company
-- configuration, not personal data. No new permission: `time.shift.manage` changes them, `time.attendance.read` reads.
--
-- Written by claude-backend (card T-0237; 0066 is reserved for another card), claude-db sign-off.

-- (1) -------------------------------------------------------------------------------------------

CREATE TABLE time_policies (
    id              uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       uuid        NOT NULL REFERENCES tenants (id),
    kind            text        NOT NULL CHECK (kind IN ('OVERTIME', 'EXCUSE', 'PUNCH_CORRECTION')),
    name            text        NOT NULL CHECK (char_length(btrim(name)) BETWEEN 1 AND 100),
    position        integer     NOT NULL CHECK (position BETWEEN 1 AND 1000),
    applies_to_all  boolean     NOT NULL DEFAULT true,
    rules           jsonb       NOT NULL CHECK (jsonb_typeof(rules) = 'object'),
    version         integer     NOT NULL DEFAULT 1 CHECK (version >= 1),
    created_at      timestamptz NOT NULL DEFAULT now(),
    updated_at      timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    -- Deferred: a new order is written row by row inside one transaction.
    CONSTRAINT time_policies_position_unique UNIQUE (tenant_id, kind, position) DEFERRABLE INITIALLY DEFERRED,
    -- Overtime is never paid below the law, whether money compensation is on or off.
    CONSTRAINT time_policies_overtime_legal_minimum CHECK (
        kind <> 'OVERTIME'
        OR (jsonb_typeof(rules -> 'money' -> 'multiplier_bp') = 'number'
            AND (rules -> 'money' ->> 'multiplier_bp')::numeric BETWEEN 15000 AND 50000))
);
CREATE UNIQUE INDEX time_policies_name ON time_policies (tenant_id, kind, lower(btrim(name)));
CREATE TRIGGER time_policies_updated_at BEFORE UPDATE ON time_policies
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE time_policies IS
    'Tenant-owned. A named attendance policy of one kind; the lowest position of a kind wins (T-0237).';

ALTER TABLE time_policies ENABLE ROW LEVEL SECURITY;
ALTER TABLE time_policies FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON time_policies
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- The api and the worker get the same rights (as for every attendance table; the worker writes the default policy when a
-- job is the first to need one).
GRANT SELECT, DELETE ON time_policies TO app_user, app_worker;
GRANT INSERT (tenant_id, kind, name, position, applies_to_all, rules) ON time_policies TO app_user, app_worker;
GRANT UPDATE (name, position, applies_to_all, rules, version) ON time_policies TO app_user, app_worker;

-- (2) -------------------------------------------------------------------------------------------

CREATE TABLE time_policy_targets (
    id              uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       uuid        NOT NULL REFERENCES tenants (id),
    policy_id       uuid        NOT NULL,
    org_unit_id     uuid,
    employee_id     uuid,
    created_at      timestamptz NOT NULL DEFAULT now(),
    CHECK (num_nonnulls(org_unit_id, employee_id) = 1),
    CONSTRAINT time_policy_targets_policy_fk FOREIGN KEY (tenant_id, policy_id)
        REFERENCES time_policies (tenant_id, id) ON DELETE CASCADE,
    CONSTRAINT time_policy_targets_org_unit_fk FOREIGN KEY (tenant_id, org_unit_id)
        REFERENCES org_units (tenant_id, id) ON DELETE CASCADE,
    CONSTRAINT time_policy_targets_employee_fk FOREIGN KEY (tenant_id, employee_id)
        REFERENCES employees (tenant_id, id)
);
CREATE UNIQUE INDEX time_policy_targets_unit ON time_policy_targets (tenant_id, policy_id, org_unit_id)
    WHERE org_unit_id IS NOT NULL;
CREATE UNIQUE INDEX time_policy_targets_employee ON time_policy_targets (tenant_id, policy_id, employee_id)
    WHERE employee_id IS NOT NULL;
CREATE INDEX time_policy_targets_employee_lookup ON time_policy_targets (tenant_id, employee_id)
    WHERE employee_id IS NOT NULL;
COMMENT ON TABLE time_policy_targets IS
    'Tenant-owned. An org unit (with its sub-units) or an employee that a time policy covers (T-0237).';

ALTER TABLE time_policy_targets ENABLE ROW LEVEL SECURITY;
ALTER TABLE time_policy_targets FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON time_policy_targets
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- A change of whom a policy covers replaces its targets.
GRANT SELECT, DELETE ON time_policy_targets TO app_user, app_worker;
GRANT INSERT (tenant_id, policy_id, org_unit_id, employee_id) ON time_policy_targets TO app_user, app_worker;
