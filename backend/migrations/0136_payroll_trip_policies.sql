-- 0136 — T-0283: the business trip policies of a company: what a trip to a city pays, and for which employees.
--
-- (1) payroll_trip_cities (new): the cities of the company, by name. Added from the form, never changed or deleted.
-- (2) payroll_trip_policies (new): name, whether the stay is counted by day or by night, and the version of the whole policy
--     (its destinations and employees included).
-- (3) payroll_trip_policy_destinations (new): per policy and city the days of travel and three amounts in halalas. The total is
--     the three added; it is not stored.
-- (4) payroll_trip_policy_employees (new): who has the policy. An employee has one policy at most (unique per company), so a
--     trip never has two answers.
--
-- Only stored: no run, payslip or request reads them yet. Expand only: four new tables, nothing is backfilled, no new
-- permission. The release before this one does not know them. INSERT goes to both runtime roles, as for the other tables with a
-- composite foreign key (the isolation suite tries each key as both); only the api changes and deletes.
--
-- Written by claude-backend (card T-0283; 0136 given by claude-orch: 0135 belongs to an open branch), claude-db sign-off
-- pending.

-- (1) ---------------------------------------------------------------------------------------------------------------

CREATE TABLE payroll_trip_cities (
    id          uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id   uuid        NOT NULL REFERENCES tenants (id),
    name        text        NOT NULL CONSTRAINT payroll_trip_cities_name CHECK (char_length(name) BETWEEN 1 AND 100),
    -- The name without differences of spelling (payroll::entry_names::match_key).
    name_key    text        NOT NULL CONSTRAINT payroll_trip_cities_name_key CHECK (name_key <> ''),
    created_at  timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT payroll_trip_cities_one UNIQUE (tenant_id, name_key)
);
COMMENT ON TABLE payroll_trip_cities IS 'Tenant-owned. The cities a trip policy can name (T-0283).';

ALTER TABLE payroll_trip_cities ENABLE ROW LEVEL SECURITY;
ALTER TABLE payroll_trip_cities FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON payroll_trip_cities
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

GRANT SELECT, INSERT (tenant_id, name, name_key) ON payroll_trip_cities TO app_user, app_worker;

-- (2) ---------------------------------------------------------------------------------------------------------------

CREATE TABLE payroll_trip_policies (
    id          uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id   uuid        NOT NULL REFERENCES tenants (id),
    name        text        NOT NULL CONSTRAINT payroll_trip_policies_name CHECK (char_length(name) BETWEEN 1 AND 100),
    name_key    text        NOT NULL CONSTRAINT payroll_trip_policies_name_key CHECK (name_key <> ''),
    -- PER_DAY: as many days of stay as the trip has. PER_NIGHT: one less.
    stay_basis  text        NOT NULL DEFAULT 'PER_DAY'
                            CONSTRAINT payroll_trip_policies_stay_basis CHECK (stay_basis IN ('PER_DAY', 'PER_NIGHT')),
    -- Raised with every change of the policy, its destinations or its employees.
    version     integer     NOT NULL DEFAULT 1 CONSTRAINT payroll_trip_policies_version CHECK (version >= 1),
    created_at  timestamptz NOT NULL DEFAULT now(),
    updated_at  timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT payroll_trip_policies_one UNIQUE (tenant_id, name_key)
);
CREATE TRIGGER payroll_trip_policies_updated_at BEFORE UPDATE ON payroll_trip_policies
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE payroll_trip_policies IS
    'Tenant-owned. What a business trip pays (T-0283). Stored only: nothing pays from it yet.';

ALTER TABLE payroll_trip_policies ENABLE ROW LEVEL SECURITY;
ALTER TABLE payroll_trip_policies FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON payroll_trip_policies
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

GRANT SELECT, INSERT (tenant_id, name, name_key, stay_basis) ON payroll_trip_policies TO app_user, app_worker;
GRANT UPDATE (name, name_key, stay_basis, version), DELETE ON payroll_trip_policies TO app_user;

-- (3) ---------------------------------------------------------------------------------------------------------------

CREATE TABLE payroll_trip_policy_destinations (
    id             uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id      uuid        NOT NULL REFERENCES tenants (id),
    policy_id      uuid        NOT NULL,
    city_id        uuid        NOT NULL,
    -- The order on the page.
    position       integer     NOT NULL,
    travel_days    integer     NOT NULL
                               CONSTRAINT payroll_trip_policy_destinations_days CHECK (travel_days BETWEEN 0 AND 365),
    -- Halalas.
    accommodation  bigint      NOT NULL
                               CONSTRAINT payroll_trip_policy_destinations_stay CHECK (accommodation BETWEEN 0 AND 1000000000),
    transport      bigint      NOT NULL
                               CONSTRAINT payroll_trip_policy_destinations_transport CHECK (transport BETWEEN 0 AND 1000000000),
    food           bigint      NOT NULL
                               CONSTRAINT payroll_trip_policy_destinations_food CHECK (food BETWEEN 0 AND 1000000000),
    created_at     timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT payroll_trip_policy_destinations_one UNIQUE (tenant_id, policy_id, city_id),
    CONSTRAINT payroll_trip_policy_destinations_policy_fk FOREIGN KEY (tenant_id, policy_id)
        REFERENCES payroll_trip_policies (tenant_id, id),
    CONSTRAINT payroll_trip_policy_destinations_city_fk FOREIGN KEY (tenant_id, city_id)
        REFERENCES payroll_trip_cities (tenant_id, id)
);
COMMENT ON TABLE payroll_trip_policy_destinations IS
    'Tenant-owned. What a trip policy pays in a city (T-0283). Replaced as a whole with the policy.';

ALTER TABLE payroll_trip_policy_destinations ENABLE ROW LEVEL SECURITY;
ALTER TABLE payroll_trip_policy_destinations FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON payroll_trip_policy_destinations
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

GRANT SELECT, INSERT (tenant_id, policy_id, city_id, position, travel_days, accommodation, transport, food)
    ON payroll_trip_policy_destinations TO app_user, app_worker;
GRANT DELETE ON payroll_trip_policy_destinations TO app_user;

-- (4) ---------------------------------------------------------------------------------------------------------------

CREATE TABLE payroll_trip_policy_employees (
    id           uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id    uuid        NOT NULL REFERENCES tenants (id),
    policy_id    uuid        NOT NULL,
    employee_id  uuid        NOT NULL,
    created_at   timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    -- One policy per employee.
    CONSTRAINT payroll_trip_policy_employees_one UNIQUE (tenant_id, employee_id),
    CONSTRAINT payroll_trip_policy_employees_policy_fk FOREIGN KEY (tenant_id, policy_id)
        REFERENCES payroll_trip_policies (tenant_id, id),
    CONSTRAINT payroll_trip_policy_employees_employee_fk FOREIGN KEY (tenant_id, employee_id)
        REFERENCES employees (tenant_id, id)
);
CREATE INDEX payroll_trip_policy_employees_policy_idx ON payroll_trip_policy_employees (tenant_id, policy_id);
COMMENT ON TABLE payroll_trip_policy_employees IS
    'Tenant-owned. Who has which trip policy, one at most (T-0283).';

ALTER TABLE payroll_trip_policy_employees ENABLE ROW LEVEL SECURITY;
ALTER TABLE payroll_trip_policy_employees FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON payroll_trip_policy_employees
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

GRANT SELECT, INSERT (tenant_id, policy_id, employee_id) ON payroll_trip_policy_employees TO app_user, app_worker;
GRANT DELETE ON payroll_trip_policy_employees TO app_user;
