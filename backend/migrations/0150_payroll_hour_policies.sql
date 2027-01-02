-- 0150 — T-0285: hour rate policies: how many hours the day of a group of employees has when an hour of theirs is priced.
--
-- (1) payroll_hour_policies (new): names, whole hours (3 to 12, each number once per company), whether it holds for everybody
--     who was not placed in another one (one per company at most), and its version. No default = as in the contract.
-- (2) payroll_hour_policy_employees (new): who was placed in which policy, in one at most (unique per company).
-- (3) payroll_runs.hour_policies (new, NULL): what the run was last calculated with, employee id -> hours, only those with a
--     policy. NULL = nobody had one, or calculated before this file. A run that was sent, or was ever locked, reads it again.
--
-- No amount changes on the day this arrives: no policy is written here, and without one every hour is priced from the contract
-- as before. Expand only: two new tables and one nullable column without a default (no scan, no backfill), no new permission.
-- The release before runs on it and leaves the column NULL: a policy is added only after its last api and worker are gone, or
-- they would price a run without it. INSERT goes to both runtime roles, as for the other tables with a composite foreign key
-- (the isolation suite tries each key as both); only the api changes and deletes.
--
-- Written by claude-backend (card T-0285; 0150 given by claude-orch), claude-db sign-off pending.

-- (1) ---------------------------------------------------------------------------------------------------------------

CREATE TABLE payroll_hour_policies (
    id           uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id    uuid        NOT NULL REFERENCES tenants (id),
    name_ar      text        NOT NULL CONSTRAINT payroll_hour_policies_name_ar CHECK (char_length(name_ar) BETWEEN 1 AND 100),
    name_en      text        CONSTRAINT payroll_hour_policies_name_en CHECK (char_length(name_en) BETWEEN 1 AND 100),
    -- The names without differences of spelling (payroll::entry_names::match_key).
    name_ar_key  text        NOT NULL CONSTRAINT payroll_hour_policies_name_ar_key CHECK (name_ar_key <> ''),
    name_en_key  text        CONSTRAINT payroll_hour_policies_name_en_key CHECK (name_en_key <> ''),
    hours        integer     NOT NULL CONSTRAINT payroll_hour_policies_hours CHECK (hours BETWEEN 3 AND 12),
    is_default   boolean     NOT NULL DEFAULT false,
    version      integer     NOT NULL DEFAULT 1 CONSTRAINT payroll_hour_policies_version CHECK (version >= 1),
    created_at   timestamptz NOT NULL DEFAULT now(),
    updated_at   timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT payroll_hour_policies_one_hours UNIQUE (tenant_id, hours),
    CONSTRAINT payroll_hour_policies_one_ar UNIQUE (tenant_id, name_ar_key),
    CONSTRAINT payroll_hour_policies_one_en UNIQUE (tenant_id, name_en_key),
    CONSTRAINT payroll_hour_policies_english CHECK ((name_en IS NULL) = (name_en_key IS NULL))
);
CREATE UNIQUE INDEX payroll_hour_policies_one_default ON payroll_hour_policies (tenant_id) WHERE is_default;
CREATE TRIGGER payroll_hour_policies_updated_at BEFORE UPDATE ON payroll_hour_policies
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE payroll_hour_policies IS
    'Tenant-owned. Hours of a day that an hour of overtime or lateness is priced from (T-0285). No default row = as in the contract.';

ALTER TABLE payroll_hour_policies ENABLE ROW LEVEL SECURITY;
ALTER TABLE payroll_hour_policies FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON payroll_hour_policies
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

GRANT SELECT, INSERT (tenant_id, name_ar, name_en, name_ar_key, name_en_key, hours, is_default)
    ON payroll_hour_policies TO app_user, app_worker;
GRANT UPDATE (name_ar, name_en, name_ar_key, name_en_key, hours, is_default, version), DELETE
    ON payroll_hour_policies TO app_user;

-- (2) ---------------------------------------------------------------------------------------------------------------

CREATE TABLE payroll_hour_policy_employees (
    id           uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id    uuid        NOT NULL REFERENCES tenants (id),
    policy_id    uuid        NOT NULL,
    employee_id  uuid        NOT NULL,
    created_at   timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    -- One policy per employee.
    CONSTRAINT payroll_hour_policy_employees_one UNIQUE (tenant_id, employee_id),
    CONSTRAINT payroll_hour_policy_employees_policy_fk FOREIGN KEY (tenant_id, policy_id)
        REFERENCES payroll_hour_policies (tenant_id, id),
    CONSTRAINT payroll_hour_policy_employees_employee_fk FOREIGN KEY (tenant_id, employee_id)
        REFERENCES employees (tenant_id, id)
);
CREATE INDEX payroll_hour_policy_employees_policy_idx ON payroll_hour_policy_employees (tenant_id, policy_id);
COMMENT ON TABLE payroll_hour_policy_employees IS
    'Tenant-owned. Who was placed in which hour policy, one at most; nobody here = the default policy, else the contract (T-0285).';

ALTER TABLE payroll_hour_policy_employees ENABLE ROW LEVEL SECURITY;
ALTER TABLE payroll_hour_policy_employees FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON payroll_hour_policy_employees
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

GRANT SELECT, INSERT (tenant_id, policy_id, employee_id) ON payroll_hour_policy_employees TO app_user, app_worker;
GRANT DELETE ON payroll_hour_policy_employees TO app_user;

-- (3) ---------------------------------------------------------------------------------------------------------------

ALTER TABLE payroll_runs
    ADD COLUMN hour_policies jsonb CONSTRAINT payroll_runs_hour_policies CHECK (jsonb_typeof(hour_policies) = 'object');
COMMENT ON COLUMN payroll_runs.hour_policies IS
    'Employee id -> hours of a day of his hour policy when the run was last calculated (T-0285); NULL = nobody had one.';
GRANT UPDATE (hour_policies) ON payroll_runs TO app_user, app_worker;
