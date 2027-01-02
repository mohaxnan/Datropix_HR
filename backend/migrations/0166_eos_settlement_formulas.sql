-- 0166 — T-0290 S-B: the formulas a pay group states for a settlement.
--
-- eos_settlement_formulas (new): one version of one formula of one pay group, in force from its day on.
--   AWARD, RESIGNATION_AWARD, LEAVE_BALANCE, ART_77: what it works out.
--   parts: the list of parts of `payroll::formula`, checked by the server before it is stored, also against the Labour Law.
--          NULL = from that day on the group states none and the rules of the company pay again.
--   seq:   1, 2, 3 … per group and formula. Of several versions that start on one day the one with the highest seq counts, as with
--          eos_rule_corrections (0160). Two people who save at once get the same number: one is refused.
-- No row = the rules of the company, which is what every group has after this migration.
--
-- Append-only: SELECT and INSERT, nothing else. A settlement keeps the formula and the amount it was calculated with.
--
-- Expand only: one new empty table, no row written, no permission (read with eos.settlement.read, changed with eos.rule.manage).
-- The release before neither reads nor writes it. Rollback: drop it; lost are the formulas, no settlement changes.
--
-- Written by claude-backend (card T-0290 S-B; 0166 given by claude-orch: the numbers before it belong to open branches, so the
-- gapless test stays red until they merge), claude-db sign-off pending.

CREATE TABLE eos_settlement_formulas (
    id                       uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                uuid        NOT NULL REFERENCES tenants (id),
    pay_group_id             uuid        NOT NULL,
    formula                  text        NOT NULL CHECK (formula IN ('AWARD', 'RESIGNATION_AWARD', 'LEAVE_BALANCE', 'ART_77')),
    effective_from           date        NOT NULL,
    seq                      integer     NOT NULL CHECK (seq >= 1),
    -- 400: the most parts of a whole formula (ADR-0018, amendment 1).
    parts                    jsonb       CONSTRAINT eos_settlement_formulas_parts
        CHECK (CASE WHEN parts IS NULL THEN true
                    WHEN jsonb_typeof(parts) <> 'array' THEN false
                    ELSE jsonb_array_length(parts) >= 1 AND jsonb_array_length(parts) <= 400 END),
    created_by_membership_id uuid        NOT NULL,
    created_at               timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT eos_settlement_formulas_one_per_number UNIQUE (tenant_id, pay_group_id, formula, seq),
    CONSTRAINT eos_settlement_formulas_group_fk FOREIGN KEY (tenant_id, pay_group_id)
        REFERENCES payroll_pay_groups (tenant_id, id),
    CONSTRAINT eos_settlement_formulas_created_by_fk FOREIGN KEY (tenant_id, created_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
COMMENT ON TABLE eos_settlement_formulas IS
    'Tenant-owned. Versions of the formulas a pay group states for a settlement, append-only; no row = the rules of the company (T-0290).';

ALTER TABLE eos_settlement_formulas ENABLE ROW LEVEL SECURITY;
ALTER TABLE eos_settlement_formulas FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON eos_settlement_formulas
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
GRANT SELECT ON eos_settlement_formulas TO app_user, app_worker;
GRANT INSERT (tenant_id, pay_group_id, formula, effective_from, seq, parts, created_by_membership_id)
    ON eos_settlement_formulas TO app_user;
