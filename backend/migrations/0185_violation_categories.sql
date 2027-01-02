-- 0185 — T-0299: the categories of a company's violation table have names in Arabic and English.
--
-- (1) discipline_categories: one row per category of a company. Until now a rule only held a code, so people saw the code of a
--     category the company had added. Every row is the company's own: it renames it, adds others and deletes one no rule is in.
--     `discipline_violation_types.category` holds the code. No foreign key: the release before this one seeds the rules of a new
--     company, and saves rules, without a row here. The service answers for it: a rule takes only a category that is here and
--     holds its row (KEY SHARE) until its commit, and whoever deletes one locks it first and then looks for rules in it.
-- (2) discipline_counters (0182) + UNIQUE (tenant_id, id), which every tenant table has (ADR-0002 A1.5). Nothing writes its `id`.
--
-- No row is written here: a company gets its rows the first time the module runs (`discipline::ensure_setup`): the three
-- categories of the ready rules and one for every other code its rules hold, named by that code until somebody names it.
-- Expand only. The release before this one reads and writes nothing here.
-- ROLLBACK: DROP TABLE discipline_categories;
--           ALTER TABLE discipline_counters DROP CONSTRAINT discipline_counters_tenant_id_id_key;
--
-- Written by claude-backend (card T-0299; 0185 given by claude-orch), after 0182.

-- (1) ---------------------------------------------------------------------------------------------------------------

CREATE TABLE discipline_categories (
    id         uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id  uuid        NOT NULL REFERENCES tenants (id),
    -- The same form as discipline_violation_types.category (0022). It never changes.
    code       text        NOT NULL CHECK (code ~ '^[A-Z][A-Z0-9_]{1,39}$'),
    -- BETWEEN stands last: in front, a dump writes the three conditions flat, and a restored database would differ in text.
    name_ar    text        NOT NULL CHECK (btrim(name_ar) <> '' AND char_length(name_ar) BETWEEN 1 AND 100),
    name_en    text        NOT NULL CHECK (btrim(name_en) <> '' AND char_length(name_en) BETWEEN 1 AND 100),
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, code)
);
CREATE TRIGGER discipline_categories_updated_at BEFORE UPDATE ON discipline_categories
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE discipline_categories IS
    'Tenant-owned. The categories of the violation table with their names, the company''s own to change (T-0299).';

ALTER TABLE discipline_categories ENABLE ROW LEVEL SECURITY;
ALTER TABLE discipline_categories FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON discipline_categories
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- The worker runs the same setup, so it may add rows; people change and delete them through the api only.
GRANT SELECT ON discipline_categories TO app_user, app_worker;
GRANT INSERT (tenant_id, code, name_ar, name_en) ON discipline_categories TO app_user, app_worker;
GRANT UPDATE (name_ar, name_en) ON discipline_categories TO app_user;
GRANT DELETE ON discipline_categories TO app_user;

-- (2) ---------------------------------------------------------------------------------------------------------------

ALTER TABLE discipline_counters ADD CONSTRAINT discipline_counters_tenant_id_id_key UNIQUE (tenant_id, id);
