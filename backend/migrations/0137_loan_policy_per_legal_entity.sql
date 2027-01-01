-- 0137 — T-0280 S4c: the loan policy and the types of loan, with a value per legal entity.
--
-- (1) loan_entity_policies (new): what one legal entity states of the loan policy: the largest loan as a number of wages (1 to
--     25), the wage that number counts, one active loan or several. NULL = not stated: the entity follows the company
--     (`loans.max_wage_multiple`, `loans.wage_basis`, `loans.one_active` in tenant_settings, where 0 wages = no limit).
-- (2) loan_type_entities (new): what one legal entity states of a type of loan (loan_types, 0130): on or off, and the ways of
--     payout with their default (all three or none). NULL = not stated: the entity follows the type.
--
-- No row = the company's values, so nothing changes until somebody edits an entity. A new loan reads them when it is asked for;
-- no loan is touched here or by a later change. One `version` per row, raised by the trigger function of 0130. No row is
-- deleted by the api: an entity that states nothing again keeps its row with NULLs; a deleted type takes its rows along.
--
-- Expand only: two new empty tables. The release before names neither: beside this one it would read the company's values for
-- an entity, so an entity is edited only after the api runs this release everywhere.
-- Rollback: drop both tables; lost are the values of the entities, no loan.
--
-- Written by claude-backend (card T-0280 S4c; 0137 given by claude-orch: 0134 to 0136 belong to open branches, so the gapless
-- test stays red until they merge), claude-db sign-off pending.

-- (1) ---------------------------------------------------------------------------------------------------------------

CREATE TABLE loan_entity_policies (
    id                uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id         uuid        NOT NULL REFERENCES tenants (id),
    legal_entity_id   uuid        NOT NULL,
    max_wage_multiple integer     CHECK (max_wage_multiple BETWEEN 1 AND 25),
    wage_basis        text        CHECK (wage_basis IN ('FULL_WAGE', 'BASIC_WAGE')),
    one_active        boolean,
    version           integer     NOT NULL DEFAULT 1 CHECK (version >= 1),
    created_at        timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT loan_entity_policies_scope UNIQUE (tenant_id, legal_entity_id),
    CONSTRAINT loan_entity_policies_entity_fk FOREIGN KEY (tenant_id, legal_entity_id)
        REFERENCES legal_entities (tenant_id, id)
);
COMMENT ON TABLE loan_entity_policies IS
    'Tenant-owned. What a legal entity states of the loan policy; NULL = as the company (T-0280 S4c).';
CREATE TRIGGER loan_entity_policies_raise_version BEFORE UPDATE ON loan_entity_policies
    FOR EACH ROW EXECUTE FUNCTION loan_types_raise_version();

ALTER TABLE loan_entity_policies ENABLE ROW LEVEL SECURITY;
ALTER TABLE loan_entity_policies FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON loan_entity_policies
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
GRANT SELECT ON loan_entity_policies TO app_user, app_worker;
GRANT INSERT (tenant_id, legal_entity_id, max_wage_multiple, wage_basis, one_active) ON loan_entity_policies TO app_user;
GRANT UPDATE (max_wage_multiple, wage_basis, one_active) ON loan_entity_policies TO app_user;

-- (2) ---------------------------------------------------------------------------------------------------------------

CREATE TABLE loan_type_entities (
    id              uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       uuid        NOT NULL REFERENCES tenants (id),
    loan_type_id    uuid        NOT NULL,
    legal_entity_id uuid        NOT NULL,
    stopped         boolean,
    -- Since when it is off in this entity.
    stopped_at      timestamptz,
    pays_in_run     boolean,
    pays_outside    boolean,
    default_payout  text        CHECK (default_payout IN ('IN_RUN', 'OUTSIDE')),
    version         integer     NOT NULL DEFAULT 1 CHECK (version >= 1),
    created_at      timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT loan_type_entities_scope UNIQUE (tenant_id, loan_type_id, legal_entity_id),
    CONSTRAINT loan_type_entities_stopped_since CHECK ((stopped IS TRUE) = (stopped_at IS NOT NULL)),
    CONSTRAINT loan_type_entities_ways_together CHECK (num_nonnulls(pays_in_run, pays_outside, default_payout) IN (0, 3)),
    CONSTRAINT loan_type_entities_default_allowed CHECK (default_payout IS NULL
        OR (default_payout = 'IN_RUN' AND pays_in_run) OR (default_payout = 'OUTSIDE' AND pays_outside)),
    CONSTRAINT loan_type_entities_type_fk FOREIGN KEY (tenant_id, loan_type_id)
        REFERENCES loan_types (tenant_id, id) ON DELETE CASCADE,
    CONSTRAINT loan_type_entities_entity_fk FOREIGN KEY (tenant_id, legal_entity_id)
        REFERENCES legal_entities (tenant_id, id)
);
CREATE INDEX loan_type_entities_entity ON loan_type_entities (tenant_id, legal_entity_id);
COMMENT ON TABLE loan_type_entities IS
    'Tenant-owned. What a legal entity states of a type of loan: on or off, ways of payout; NULL = as the type (T-0280 S4c).';
CREATE TRIGGER loan_type_entities_raise_version BEFORE UPDATE ON loan_type_entities
    FOR EACH ROW EXECUTE FUNCTION loan_types_raise_version();

ALTER TABLE loan_type_entities ENABLE ROW LEVEL SECURITY;
ALTER TABLE loan_type_entities FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON loan_type_entities
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
GRANT SELECT ON loan_type_entities TO app_user, app_worker;
GRANT INSERT (tenant_id, loan_type_id, legal_entity_id, stopped, stopped_at, pays_in_run, pays_outside, default_payout)
    ON loan_type_entities TO app_user;
GRANT UPDATE (stopped, stopped_at, pays_in_run, pays_outside, default_payout) ON loan_type_entities TO app_user;
