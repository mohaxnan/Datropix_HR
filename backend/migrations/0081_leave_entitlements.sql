-- 0081 — T-0252 S1: the annual leave entitlement per employee.
--
-- (1) leave_entitlements           the company's list of annual entitlements (for example 21, 26, 30 days a year), at
--                                  most one default. Each may carry an upgrade by service: from the N-th anniversary of
--                                  the hire date on, M days a year, for every holder or for those an audience admits
--                                  (the `approvals` audience: legal entities, org units, roles, employee groups,
--                                  include / exclude; ids and codes only). Never below the law (Art. 109): at least 21
--                                  days, and an upgrade that starts at 5 years or later gives at least 30. Changed in
--                                  place (names, terms, default, active): a change reaches an employee only when HR
--                                  assigns or recalculates (2). Never deleted: an entitlement no longer offered is
--                                  switched off (`active` false).
-- (2) leave_employee_entitlements  the entitlement an employee holds from a date on, with its terms COPIED at the time it
--                                  was written (days a year; the upgrade only when it applies to him), so a later change
--                                  of the list never rewrites a past balance. One row per employee and date; writing
--                                  the same date again replaces the terms (the audit log keeps the old ones). Source
--                                  ASSIGNED (HR chose it) or RECALCULATED (the recalculate action). Never deleted.
--
-- An employee without a row earns as before this migration (the annual type version); the leave crate raises every day
-- of a row to the law's 21 / 30 days for the service on that day. Works with the code of the release before it: two new
-- tables, no row written, nothing else changes; the old code never reads them. Ids, codes and day counts only, no
-- personal data. No new permission: `leave.type.manage` changes both tables, `leave.request.read` reads an employee's
-- rows. The api and the worker get the same rights, as on every leave table (0017; the worker computes balances).
--
-- Written by claude-backend (card T-0252 S1; 0081 = the next free number given by claude-orch); claude-db sign-off
-- pending.

-- (1) -------------------------------------------------------------------------------------------

CREATE TABLE leave_entitlements (
    id                   uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id            uuid        NOT NULL REFERENCES tenants (id),
    name_ar              text        NOT NULL CHECK (char_length(btrim(name_ar)) BETWEEN 1 AND 100),
    name_en              text        NOT NULL CHECK (char_length(btrim(name_en)) BETWEEN 1 AND 100),
    days_per_year        integer     NOT NULL CHECK (days_per_year BETWEEN 21 AND 366),
    upgrade_after_years  integer     CHECK (upgrade_after_years BETWEEN 1 AND 50),
    upgrade_days         integer     CHECK (upgrade_days BETWEEN 21 AND 366),
    upgrade_audience     jsonb,
    is_default           boolean     NOT NULL DEFAULT false,
    active               boolean     NOT NULL DEFAULT true,
    created_at           timestamptz NOT NULL DEFAULT now(),
    updated_at           timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT leave_entitlements_upgrade_pair CHECK ((upgrade_after_years IS NULL) = (upgrade_days IS NULL)),
    CONSTRAINT leave_entitlements_upgrade_more CHECK (upgrade_days IS NULL OR upgrade_days > days_per_year),
    -- Art. 109: 30 days from the fifth year of service on.
    CONSTRAINT leave_entitlements_upgrade_floor CHECK (upgrade_after_years IS NULL OR upgrade_after_years < 5
                                                       OR upgrade_days >= 30),
    CONSTRAINT leave_entitlements_audience_check CHECK (upgrade_audience IS NULL
                                                        OR (jsonb_typeof(upgrade_audience) = 'object'
                                                            AND upgrade_days IS NOT NULL)),
    CONSTRAINT leave_entitlements_default_active CHECK (NOT is_default OR active)
);
-- At most one default per company.
CREATE UNIQUE INDEX leave_entitlements_default ON leave_entitlements (tenant_id) WHERE is_default;
CREATE TRIGGER leave_entitlements_updated_at BEFORE UPDATE ON leave_entitlements
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE leave_entitlements IS
    'Tenant-owned. The company''s annual leave entitlements (days a year, optional upgrade by service), at most one default (T-0252).';
COMMENT ON COLUMN leave_entitlements.upgrade_audience IS
    'Who of the holders gets the upgrade (approvals audience JSON object); NULL = every holder (T-0252).';

ALTER TABLE leave_entitlements ENABLE ROW LEVEL SECURITY;
ALTER TABLE leave_entitlements FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON leave_entitlements
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

GRANT SELECT ON leave_entitlements TO app_user, app_worker;
GRANT INSERT (tenant_id, name_ar, name_en, days_per_year, upgrade_after_years, upgrade_days, upgrade_audience,
              is_default, active)
    ON leave_entitlements TO app_user, app_worker;
GRANT UPDATE (name_ar, name_en, days_per_year, upgrade_after_years, upgrade_days, upgrade_audience, is_default, active)
    ON leave_entitlements TO app_user, app_worker;

-- (2) -------------------------------------------------------------------------------------------

CREATE TABLE leave_employee_entitlements (
    id                   uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id            uuid        NOT NULL REFERENCES tenants (id),
    employee_id          uuid        NOT NULL,
    entitlement_id       uuid        NOT NULL,
    effective_from       date        NOT NULL,
    days_per_year        integer     NOT NULL CHECK (days_per_year BETWEEN 21 AND 366),
    upgrade_after_years  integer     CHECK (upgrade_after_years BETWEEN 1 AND 50),
    upgrade_days         integer     CHECK (upgrade_days BETWEEN 21 AND 366),
    source               text        NOT NULL CHECK (source IN ('ASSIGNED', 'RECALCULATED')),
    created_at           timestamptz NOT NULL DEFAULT now(),
    updated_at           timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT leave_employee_entitlements_date_key UNIQUE (tenant_id, employee_id, effective_from),
    CONSTRAINT leave_employee_entitlements_upgrade_pair CHECK ((upgrade_after_years IS NULL) = (upgrade_days IS NULL)),
    CONSTRAINT leave_employee_entitlements_upgrade_more CHECK (upgrade_days IS NULL OR upgrade_days > days_per_year),
    CONSTRAINT leave_employee_entitlements_upgrade_floor CHECK (upgrade_after_years IS NULL OR upgrade_after_years < 5
                                                                OR upgrade_days >= 30),
    CONSTRAINT leave_employee_entitlements_employee_fk FOREIGN KEY (tenant_id, employee_id)
        REFERENCES employees (tenant_id, id),
    CONSTRAINT leave_employee_entitlements_entitlement_fk FOREIGN KEY (tenant_id, entitlement_id)
        REFERENCES leave_entitlements (tenant_id, id)
);
-- "Who holds this entitlement" (the recalculate action reads it).
CREATE INDEX leave_employee_entitlements_entitlement ON leave_employee_entitlements (tenant_id, entitlement_id);
CREATE TRIGGER leave_employee_entitlements_updated_at BEFORE UPDATE ON leave_employee_entitlements
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE leave_employee_entitlements IS
    'Tenant-owned. The annual entitlement an employee holds from a date on, terms copied when written (T-0252).';

ALTER TABLE leave_employee_entitlements ENABLE ROW LEVEL SECURITY;
ALTER TABLE leave_employee_entitlements FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON leave_employee_entitlements
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

GRANT SELECT ON leave_employee_entitlements TO app_user, app_worker;
GRANT INSERT (tenant_id, employee_id, entitlement_id, effective_from, days_per_year, upgrade_after_years, upgrade_days,
              source)
    ON leave_employee_entitlements TO app_user, app_worker;
GRANT UPDATE (entitlement_id, days_per_year, upgrade_after_years, upgrade_days, source)
    ON leave_employee_entitlements TO app_user, app_worker;
