-- 0130 — T-0279 S4: the kinds of loan are data of the company, each with the ways it is paid out.
--
-- (1) loan_types (new): one row per type: two names, a description, on or off, `kind` and the payout ways. `kind` is the rule
--     the type follows (LOAN or ADVANCE, 0021): which payslip line its installments get and whether the policy key
--     `loans.advance_enabled` holds it back. It is chosen when the type is made and never changes: no role may UPDATE it, and the
--     foreign key of (2) has it in it. So a rename never changes a rule.
--     Every company has two ready types, one per kind, with today's names and today's way of payout: by hand, outside the
--     system. They are written here for every company; a company that comes later gets them from the api or from the trigger of (2).
-- (2) loans.loan_type_id (new): the type of the loan. Backfill: the ready type of the loan's kind. Only this column is written:
--     the triggers of `loans` are off meanwhile, so `updated_at` stays too. loans_give_type (trigger): a loan written without a
--     type gets the ready type of its kind. This is how the release before this one, which knows no types, works beside it.
--     A type with a loan cannot be deleted (foreign key, 23503).
-- (3) The payout ways are only stored: nothing reads them yet (T-0279 S5). Every loan still waits for its recorded payment.
--
-- No amount, installment, status or date of a loan changes. `loans` is locked for the backfill (one row per loan: short).
-- The wage basis of the cap is the setting `loans.wage_basis` (tenant_settings): no row = the full wage, as before.
--
-- Written by claude-backend (card T-0279 S4; 0130 given by claude-orch), claude-db sign-off pending.

-- (1) ---------------------------------------------------------------------------------------------------------------

CREATE TABLE loan_types (
    id                        uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                 uuid        NOT NULL REFERENCES tenants (id),
    kind                      text        NOT NULL CHECK (kind IN ('LOAN', 'ADVANCE')),
    -- Every company has it, one per kind: never deleted by the api.
    is_ready                  boolean     NOT NULL DEFAULT false,
    name_ar                   text        NOT NULL CHECK (char_length(name_ar) BETWEEN 1 AND 100),
    name_en                   text        NOT NULL CHECK (char_length(name_en) BETWEEN 1 AND 100),
    description               text        CHECK (char_length(description) BETWEEN 1 AND 500),
    -- Since when nobody can ask for it; loans of it go on. NULL = in use.
    stopped_at                timestamptz,
    pays_in_run               boolean     NOT NULL DEFAULT true,
    pays_outside              boolean     NOT NULL DEFAULT false,
    default_payout            text        NOT NULL DEFAULT 'IN_RUN' CHECK (default_payout IN ('IN_RUN', 'OUTSIDE')),
    version                   integer     NOT NULL DEFAULT 1 CHECK (version >= 1),
    created_by_membership_id  uuid,
    created_at                timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT loan_types_id_kind UNIQUE (tenant_id, id, kind),
    -- The default is one of the allowed ways; so there is always one.
    CONSTRAINT loan_types_default_allowed CHECK (
        (default_payout = 'IN_RUN' AND pays_in_run) OR (default_payout = 'OUTSIDE' AND pays_outside)),
    CONSTRAINT loan_types_created_by_fk FOREIGN KEY (tenant_id, created_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
CREATE UNIQUE INDEX loan_types_ready ON loan_types (tenant_id, kind) WHERE is_ready;
COMMENT ON TABLE loan_types IS
    'Tenant-owned. The company''s own types of loan: names, description, on or off, ways of payout (T-0279 S4). kind = the rule it follows.';

CREATE FUNCTION loan_types_raise_version() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF NEW IS DISTINCT FROM OLD THEN
        NEW.version := OLD.version + 1;
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION loan_types_raise_version() FROM PUBLIC;
CREATE TRIGGER loan_types_raise_version BEFORE UPDATE ON loan_types
    FOR EACH ROW EXECUTE FUNCTION loan_types_raise_version();

-- Before RLS is forced: the migrator writes for every company. The same rows as in `loans::types::ensure_ready` and below.
INSERT INTO loan_types (tenant_id, kind, is_ready, name_ar, name_en, pays_in_run, pays_outside, default_payout)
SELECT t.id, k.kind, true, k.name_ar, k.name_en, false, true, 'OUTSIDE'
FROM tenants AS t
CROSS JOIN (VALUES ('LOAN', 'سلفة', 'Loan'), ('ADVANCE', 'سلفة على الراتب', 'Salary advance')) AS k (kind, name_ar, name_en);

ALTER TABLE loan_types ENABLE ROW LEVEL SECURITY;
ALTER TABLE loan_types FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON loan_types
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- Both roles insert: the trigger of (2) runs with the rights of whoever writes the loan (0021: both).
GRANT SELECT ON loan_types TO app_user, app_worker;
GRANT INSERT (tenant_id, kind, is_ready, name_ar, name_en, description, stopped_at, pays_in_run, pays_outside, default_payout,
              created_by_membership_id)
    ON loan_types TO app_user, app_worker;
GRANT UPDATE (name_ar, name_en, description, stopped_at, pays_in_run, pays_outside, default_payout) ON loan_types TO app_user;
GRANT DELETE ON loan_types TO app_user;

-- (2) ---------------------------------------------------------------------------------------------------------------

ALTER TABLE loans ADD COLUMN loan_type_id uuid;
COMMENT ON COLUMN loans.loan_type_id IS
    'The company''s type of the loan (loan_types, T-0279 S4); its kind is the loan''s. Written once.';

-- The 0033 pattern: FORCE RLS would hide every row from the migrator; restored in this transaction.
ALTER TABLE loans NO FORCE ROW LEVEL SECURITY;
ALTER TABLE loan_types NO FORCE ROW LEVEL SECURITY;
ALTER TABLE loans DISABLE TRIGGER USER;
UPDATE loans AS l SET loan_type_id = t.id
FROM loan_types AS t
WHERE t.tenant_id = l.tenant_id AND t.kind = l.kind AND t.is_ready;
ALTER TABLE loans ENABLE TRIGGER USER;
ALTER TABLE loans ALTER COLUMN loan_type_id SET NOT NULL;
ALTER TABLE loans ADD CONSTRAINT loans_loan_type_fk FOREIGN KEY (tenant_id, loan_type_id, kind)
    REFERENCES loan_types (tenant_id, id, kind);
ALTER TABLE loan_types FORCE ROW LEVEL SECURITY;
ALTER TABLE loans FORCE ROW LEVEL SECURITY;
-- For that key, the count of a type's loans and the list by type.
CREATE INDEX loans_loan_type ON loans (tenant_id, loan_type_id);

CREATE FUNCTION loans_give_type() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF NEW.loan_type_id IS NULL THEN
        INSERT INTO loan_types (tenant_id, kind, is_ready, name_ar, name_en, pays_in_run, pays_outside, default_payout)
        VALUES (NEW.tenant_id, NEW.kind, true,
                CASE NEW.kind WHEN 'ADVANCE' THEN 'سلفة على الراتب' ELSE 'سلفة' END,
                CASE NEW.kind WHEN 'ADVANCE' THEN 'Salary advance' ELSE 'Loan' END,
                false, true, 'OUTSIDE')
        ON CONFLICT (tenant_id, kind) WHERE is_ready DO NOTHING;
        SELECT t.id INTO NEW.loan_type_id FROM loan_types AS t
        WHERE t.tenant_id = NEW.tenant_id AND t.kind = NEW.kind AND t.is_ready;
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION loans_give_type() FROM PUBLIC;
CREATE TRIGGER loans_give_type BEFORE INSERT ON loans FOR EACH ROW EXECUTE FUNCTION loans_give_type();
GRANT INSERT (loan_type_id) ON loans TO app_user, app_worker;
