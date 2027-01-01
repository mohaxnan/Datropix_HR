-- 0133 — T-0282: the annual ticket policy of a company, and what a ticket costs per nationality.
--
-- (1) payroll_ticket_policies (new): one row per company: who gets a ticket (the employee alone, or family members too and
--     how many at most), when it is paid (every year or by the contract) and the version of policy and costs together.
--     `pays` is NULL until somebody chose it: a cost can be written first. No row = nothing was ever saved.
-- (2) payroll_ticket_costs (new): one row per nationality (ISO 3166-1 alpha-3) with a cost. No row = no cost was written,
--     which is not a cost of 0.
--
-- Only stored: no run, payslip or settlement reads them yet. Expand only: two new tables, nothing is backfilled, no new
-- permission. The release before this one does not know them.
--
-- Written by claude-web (card T-0282; 0133 given by claude-orch: 0131 and 0132 belong to open branches), claude-db sign-off
-- pending.

-- (1) ---------------------------------------------------------------------------------------------------------------

CREATE TABLE payroll_ticket_policies (
    id                  uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id           uuid        NOT NULL REFERENCES tenants (id),
    pays                text        CONSTRAINT payroll_ticket_policies_pays CHECK (pays IN ('YEARLY', 'BY_CONTRACT')),
    includes_family     boolean     NOT NULL DEFAULT false,
    max_family_members  smallint    NOT NULL DEFAULT 0,
    -- Raised with every change of the policy or of a cost.
    version             integer     NOT NULL DEFAULT 0 CONSTRAINT payroll_ticket_policies_version CHECK (version >= 0),
    created_at          timestamptz NOT NULL DEFAULT now(),
    updated_at          timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT payroll_ticket_policies_one UNIQUE (tenant_id),
    -- Without family the number is 0; with family it is 1 to 10.
    CONSTRAINT payroll_ticket_policies_family CHECK (
        CASE WHEN includes_family THEN max_family_members BETWEEN 1 AND 10 ELSE max_family_members = 0 END)
);
CREATE TRIGGER payroll_ticket_policies_updated_at BEFORE UPDATE ON payroll_ticket_policies
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE payroll_ticket_policies IS
    'Tenant-owned. The annual ticket policy of the company, one row (T-0282). Stored only: no run reads it yet.';

ALTER TABLE payroll_ticket_policies ENABLE ROW LEVEL SECURITY;
ALTER TABLE payroll_ticket_policies FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON payroll_ticket_policies
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

GRANT SELECT ON payroll_ticket_policies TO app_user, app_worker;
GRANT INSERT (tenant_id, pays, includes_family, max_family_members, version),
      UPDATE (pays, includes_family, max_family_members, version) ON payroll_ticket_policies TO app_user;

-- (2) ---------------------------------------------------------------------------------------------------------------

CREATE TABLE payroll_ticket_costs (
    id           uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id    uuid        NOT NULL REFERENCES tenants (id),
    nationality  text        NOT NULL CONSTRAINT payroll_ticket_costs_nationality CHECK (nationality ~ '^[A-Z]{3}$'),
    -- Halalas.
    amount       bigint      NOT NULL CONSTRAINT payroll_ticket_costs_amount CHECK (amount BETWEEN 0 AND 1000000000),
    created_at   timestamptz NOT NULL DEFAULT now(),
    updated_at   timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT payroll_ticket_costs_one UNIQUE (tenant_id, nationality)
);
CREATE TRIGGER payroll_ticket_costs_updated_at BEFORE UPDATE ON payroll_ticket_costs
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE payroll_ticket_costs IS
    'Tenant-owned. What a ticket costs for an employee of a nationality, in halalas (T-0282); no row = no cost was written.';

ALTER TABLE payroll_ticket_costs ENABLE ROW LEVEL SECURITY;
ALTER TABLE payroll_ticket_costs FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON payroll_ticket_costs
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

GRANT SELECT ON payroll_ticket_costs TO app_user, app_worker;
GRANT INSERT (tenant_id, nationality, amount), UPDATE (amount) ON payroll_ticket_costs TO app_user;
