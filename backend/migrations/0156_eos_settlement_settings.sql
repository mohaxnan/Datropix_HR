-- 0156 — T-0290 S-C: what a company states about settlements. Stored only: nothing reads it yet.
--
-- eos_settlement_settings (new): at most one row per company; no row = everything off.
--   final_needs_sheet, leave_needs_sheet: a confirmed attendance sheet is a condition of the final / the leave settlement.
--   advance_min_days: from how many days of leave on an employee may ask for his leave pay in advance; NULL = no minimum. It governs
--   that request only, never what is paid at the end of service (Art. 109, 111).
-- eos_group_leave_pay (new): what the pay of a leave is counted on in one pay group; no row = FULL, the full wage.
--   BASIC_PLUS = the basic salary and the allowances named; the basic salary alone is refused here too.
--
-- Expand only: two new empty tables, no row written, no permission (read with eos.settlement.read, changed with eos.rule.manage).
-- The release before neither reads nor writes them. Rollback: drop both; lost is what was stated.
--
-- Written by claude-backend (card T-0290 S-C; 0156 given by claude-orch: 0148 to 0155 belong to open branches, so the gapless test
-- stays red until they merge), claude-db sign-off pending.

CREATE TABLE eos_settlement_settings (
    id                       uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                uuid        NOT NULL REFERENCES tenants (id),
    final_needs_sheet        boolean     NOT NULL DEFAULT false,
    leave_needs_sheet        boolean     NOT NULL DEFAULT false,
    advance_min_days         integer     CHECK (advance_min_days BETWEEN 1 AND 31),
    version                  integer     NOT NULL DEFAULT 1 CHECK (version >= 1),
    updated_by_membership_id uuid        NOT NULL,
    updated_at               timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT eos_settlement_settings_one_per_company UNIQUE (tenant_id),
    CONSTRAINT eos_settlement_settings_updated_by_fk FOREIGN KEY (tenant_id, updated_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
COMMENT ON TABLE eos_settlement_settings IS
    'Tenant-owned. What the company states about settlements; one row at most, none = everything off (T-0290).';

CREATE TABLE eos_group_leave_pay (
    id                       uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                uuid        NOT NULL REFERENCES tenants (id),
    pay_group_id             uuid        NOT NULL,
    basis                    text        NOT NULL CHECK (basis IN ('FULL', 'BASIC_PLUS')),
    -- Codes of allowances, HOUSING and OTHER of the contract among them. They have no common table, so no foreign key: a code the
    -- company no longer has counts nothing.
    allowance_codes          text[]      NOT NULL DEFAULT '{}',
    version                  integer     NOT NULL DEFAULT 1 CHECK (version >= 1),
    updated_by_membership_id uuid        NOT NULL,
    updated_at               timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT eos_group_leave_pay_one_per_group UNIQUE (tenant_id, pay_group_id),
    CONSTRAINT eos_group_leave_pay_codes CHECK (
        CASE basis WHEN 'FULL' THEN cardinality(allowance_codes) = 0
                   ELSE cardinality(allowance_codes) BETWEEN 1 AND 200 END),
    CONSTRAINT eos_group_leave_pay_group_fk FOREIGN KEY (tenant_id, pay_group_id)
        REFERENCES payroll_pay_groups (tenant_id, id),
    CONSTRAINT eos_group_leave_pay_updated_by_fk FOREIGN KEY (tenant_id, updated_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
COMMENT ON TABLE eos_group_leave_pay IS
    'Tenant-owned. What leave pay is counted on in a pay group; no row = the full wage (T-0290).';

ALTER TABLE eos_settlement_settings ENABLE ROW LEVEL SECURITY;
ALTER TABLE eos_settlement_settings FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON eos_settlement_settings
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
ALTER TABLE eos_group_leave_pay ENABLE ROW LEVEL SECURITY;
ALTER TABLE eos_group_leave_pay FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON eos_group_leave_pay
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

GRANT SELECT ON eos_settlement_settings, eos_group_leave_pay TO app_user, app_worker;
GRANT INSERT (tenant_id, final_needs_sheet, leave_needs_sheet, advance_min_days, updated_by_membership_id)
    ON eos_settlement_settings TO app_user;
GRANT UPDATE (final_needs_sheet, leave_needs_sheet, advance_min_days, version, updated_by_membership_id, updated_at)
    ON eos_settlement_settings TO app_user;
GRANT INSERT (tenant_id, pay_group_id, basis, allowance_codes, updated_by_membership_id) ON eos_group_leave_pay TO app_user;
GRANT UPDATE (basis, allowance_codes, version, updated_by_membership_id, updated_at) ON eos_group_leave_pay TO app_user;
