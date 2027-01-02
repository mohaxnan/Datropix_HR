-- 0160 — T-0290: a version of the end-of-service rules can be corrected on its own day.
--
-- eos_rules holds one version per start day and never changes (0021). A version with a wrong value, or one saved before the legal
-- limits were checked, therefore could not be put right for a last working day that is its start day.
--
-- eos_rule_corrections (new): the whole rules again, for the day of the version they correct, with the reason and who wrote them.
-- The correction with the highest `seq` is the one in force on that day; the version and the corrections before it stay as they
-- were saved, and a settlement keeps the one it was calculated with. Append-only: SELECT and INSERT, nothing else.
--
-- A table of its own and not a second row per day in eos_rules: the release before inserts there ON CONFLICT (tenant_id,
-- effective_from), which needs that unique key.
--
-- Expand only: one new empty table. The release before does not read it: while it runs it still calculates with the corrected
-- version, so the first correction is saved after api and worker both run this release. Rollback: drop it; lost are the
-- corrections, no settlement changes.
--
-- Written by claude-backend (card T-0290; 0160 given by claude-orch: the numbers before it belong to open branches, so the gapless
-- test stays red until they merge), sign-off pending.

CREATE TABLE eos_rule_corrections (
    id                       uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                uuid        NOT NULL REFERENCES tenants (id),
    rules_id                 uuid        NOT NULL,
    -- 1 = the first correction of that version. Two people who correct it at once get the same number: one is refused.
    seq                      integer     NOT NULL CHECK (seq >= 1),
    -- As eos_rules.rules; validated by the eos crate before every write.
    rules                    jsonb       NOT NULL CHECK (jsonb_typeof(rules) = 'object')
                                                  CHECK (octet_length(rules::text) <= 8192),
    needs_verification       boolean     NOT NULL DEFAULT false,
    -- Free text: stays under RLS, never logged or put in the audit log.
    reason                   text        NOT NULL CHECK (char_length(reason) BETWEEN 10 AND 500),
    created_by_membership_id uuid        NOT NULL,
    created_at               timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, rules_id, seq),
    CONSTRAINT eos_rule_corrections_rules_fk FOREIGN KEY (tenant_id, rules_id)
        REFERENCES eos_rules (tenant_id, id),
    CONSTRAINT eos_rule_corrections_created_by_fk FOREIGN KEY (tenant_id, created_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
COMMENT ON TABLE eos_rule_corrections IS
    'Tenant-owned. Corrections of a version of the end-of-service rules, for the same start day, append-only (T-0290).';

ALTER TABLE eos_rule_corrections ENABLE ROW LEVEL SECURITY;
ALTER TABLE eos_rule_corrections FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON eos_rule_corrections
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
GRANT SELECT ON eos_rule_corrections TO app_user, app_worker;
GRANT INSERT (tenant_id, rules_id, seq, rules, needs_verification, reason, created_by_membership_id)
    ON eos_rule_corrections TO app_user;
