-- 0131 — T-0280 S3a (ADR-0018 with amendment 1): what the company, or one pay group, sets for a pay item, and the formulas a
-- run was calculated with.
--
-- (1) payroll_item_settings (new): one row per item and scope that states something: the company (`pay_group_id` NULL) or one
--     pay group, which wins. Switch, payment way, way of working out and formula are one setting with one version. A NULL
--     value is not stated there: the group follows the company, the company the built-in value (the behaviour before this
--     migration). No row is written here, so nothing changes for a company that exists.
--       formula      the list of parts of `payroll::formula`, checked by the server before it is stored. Allowances only.
--       enabled      the switch of a pay group. The switch of the COMPANY stays on the item itself (`stopped_at`, 0129), so
--                    there is one truth; `switched_at` of the company's row moves with it (trigger), which raises the version.
--     An item is named by (kind, code), like everywhere in payroll; the code never changes. It is not a foreign key: the items
--     of a kind stand in three tables and in the code. A trigger takes the settings of a deleted item away.
-- (2) payroll_allowances: an allowance that a formula of another item names is neither deleted nor switched off (trigger, under
--     the lock that gives out the codes; the service says it in words before).
-- (3) payroll_runs.item_rules (new, NULL): the formulas the run was last calculated with, code -> parts. NULL = none. A run that
--     was sent, or was ever locked, is read with these; any other run takes the formulas in force when it is calculated.
--
-- Expand only: one new table, one new column without a default, triggers. The release before reads none of it and states no
-- formula; what it switches off or deletes goes through the triggers.
--
-- Written by claude-backend (card T-0280 S3a; 0131 given by claude-orch, 0130 is another branch and merges before this one),
-- claude-db sign-off pending.

-- (1) ---------------------------------------------------------------------------------------------------------------

CREATE TABLE payroll_item_settings (
    id            uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id     uuid        NOT NULL REFERENCES tenants (id),
    -- NULL = the company.
    pay_group_id  uuid,
    item_kind     text        NOT NULL CONSTRAINT payroll_item_settings_kind
                                  CHECK (item_kind IN ('ALLOWANCE', 'ADDITION', 'DEDUCTION')),
    item_code     text        NOT NULL CONSTRAINT payroll_item_settings_code CHECK (item_code ~ '^[A-Z][A-Z0-9_]{0,30}$'),
    enabled       boolean,
    payment_way   text        CONSTRAINT payroll_item_settings_payment_way
                                  CHECK (payment_way IN ('IN_RUN', 'OUTSIDE_RUN', 'BOTH')),
    calculation   text        CONSTRAINT payroll_item_settings_calculation
                                  CHECK (calculation IN ('FIXED_AMOUNT', 'FORMULA')),
    formula       jsonb,
    switched_at   timestamptz,
    version       integer     NOT NULL DEFAULT 1 CHECK (version >= 1),
    created_at    timestamptz NOT NULL DEFAULT now(),
    updated_at    timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT payroll_item_settings_scope UNIQUE NULLS NOT DISTINCT (tenant_id, pay_group_id, item_kind, item_code),
    CONSTRAINT payroll_item_settings_pay_group_fk FOREIGN KEY (tenant_id, pay_group_id)
        REFERENCES payroll_pay_groups (tenant_id, id),
    CONSTRAINT payroll_item_settings_formula_stated
        CHECK ((calculation IS NOT DISTINCT FROM 'FORMULA') = (formula IS NOT NULL)),
    -- 400: the most parts of a whole formula (ADR-0018, amendment 1).
    CONSTRAINT payroll_item_settings_formula_list
        CHECK (CASE WHEN formula IS NULL THEN true
                    WHEN jsonb_typeof(formula) <> 'array' THEN false
                    ELSE jsonb_array_length(formula) BETWEEN 1 AND 400 END),
    CONSTRAINT payroll_item_settings_formula_kind CHECK (formula IS NULL OR item_kind = 'ALLOWANCE'),
    CONSTRAINT payroll_item_settings_company_switch CHECK (pay_group_id IS NOT NULL OR enabled IS NULL),
    CONSTRAINT payroll_item_settings_group_switch CHECK (pay_group_id IS NULL OR switched_at IS NULL)
);
COMMENT ON TABLE payroll_item_settings IS
    'Tenant-owned. Switch, payment way, way of working out and formula of a pay item, for the company (pay_group_id NULL) or one pay group; NULL value = not stated there (T-0280).';
COMMENT ON COLUMN payroll_item_settings.switched_at IS
    'Company row only: when the item itself was last switched off or on (stopped_at of the item is the switch).';

CREATE TRIGGER payroll_item_settings_updated_at BEFORE UPDATE ON payroll_item_settings
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
-- Before the trigger above by name, so `updated_at` alone raises nothing.
CREATE TRIGGER payroll_item_settings_raise_version BEFORE UPDATE ON payroll_item_settings
    FOR EACH ROW EXECUTE FUNCTION payroll_pay_items_raise_version();

ALTER TABLE payroll_item_settings ENABLE ROW LEVEL SECURITY;
ALTER TABLE payroll_item_settings FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON payroll_item_settings
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- Both roles calculate a run, so both read. The worker changes no setting: its INSERT is the one of the other payroll tables,
-- and its UPDATE is what the trigger on the items needs when it writes one that is off.
GRANT SELECT ON payroll_item_settings TO app_user, app_worker;
GRANT INSERT (tenant_id, pay_group_id, item_kind, item_code, enabled, payment_way, calculation, formula, switched_at)
    ON payroll_item_settings TO app_user, app_worker;
GRANT UPDATE (enabled, payment_way, calculation, formula, switched_at) ON payroll_item_settings TO app_user;
GRANT UPDATE (switched_at) ON payroll_item_settings TO app_worker;
GRANT DELETE ON payroll_item_settings TO app_user;

-- `stopped_at` of an item is the company's switch: a change of it is a change of the company's setting.
CREATE FUNCTION payroll_item_settings_switched() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF TG_OP = 'UPDATE' AND (NEW.stopped_at IS NULL) = (OLD.stopped_at IS NULL) THEN
        RETURN NULL;
    END IF;
    INSERT INTO payroll_item_settings AS s (tenant_id, item_kind, item_code, switched_at)
    VALUES (NEW.tenant_id, COALESCE(to_jsonb(NEW)->>'kind', 'ALLOWANCE'), NEW.code, clock_timestamp())
    ON CONFLICT ON CONSTRAINT payroll_item_settings_scope DO UPDATE SET switched_at = EXCLUDED.switched_at;
    RETURN NULL;
END
$fn$;
REVOKE ALL ON FUNCTION payroll_item_settings_switched() FROM PUBLIC;

CREATE FUNCTION payroll_item_settings_forget() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    DELETE FROM payroll_item_settings AS s
    WHERE s.tenant_id = OLD.tenant_id AND s.item_kind = COALESCE(to_jsonb(OLD)->>'kind', 'ALLOWANCE')
      AND s.item_code = OLD.code;
    RETURN NULL;
END
$fn$;
REVOKE ALL ON FUNCTION payroll_item_settings_forget() FROM PUBLIC;

CREATE TRIGGER payroll_allowances_switched_new AFTER INSERT ON payroll_allowances
    FOR EACH ROW WHEN (NEW.stopped_at IS NOT NULL) EXECUTE FUNCTION payroll_item_settings_switched();
CREATE TRIGGER payroll_allowances_switched AFTER UPDATE OF stopped_at ON payroll_allowances
    FOR EACH ROW EXECUTE FUNCTION payroll_item_settings_switched();
CREATE TRIGGER payroll_allowances_forget AFTER DELETE ON payroll_allowances
    FOR EACH ROW EXECUTE FUNCTION payroll_item_settings_forget();
CREATE TRIGGER payroll_ready_entry_types_switched_new AFTER INSERT ON payroll_ready_entry_types
    FOR EACH ROW WHEN (NEW.stopped_at IS NOT NULL) EXECUTE FUNCTION payroll_item_settings_switched();
CREATE TRIGGER payroll_ready_entry_types_switched AFTER UPDATE OF stopped_at ON payroll_ready_entry_types
    FOR EACH ROW EXECUTE FUNCTION payroll_item_settings_switched();
CREATE TRIGGER payroll_entry_names_switched AFTER UPDATE OF stopped_at ON payroll_entry_names
    FOR EACH ROW EXECUTE FUNCTION payroll_item_settings_switched();
CREATE TRIGGER payroll_entry_names_forget AFTER DELETE ON payroll_entry_names
    FOR EACH ROW EXECUTE FUNCTION payroll_item_settings_forget();

-- (2) ---------------------------------------------------------------------------------------------------------------

CREATE FUNCTION payroll_allowances_keep_in_formulas() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
DECLARE
    item payroll_allowances;
BEGIN
    IF TG_OP = 'DELETE' THEN
        item := OLD;
    ELSE
        item := NEW;
    END IF;
    -- The lock of `components::hold_allowance_codes`, which a save of a formula holds too.
    PERFORM pg_advisory_xact_lock(hashtextextended('pay_components:' || item.tenant_id::text, 0));
    IF EXISTS (SELECT 1 FROM payroll_item_settings AS s
               WHERE s.tenant_id = item.tenant_id AND NOT (s.item_kind = 'ALLOWANCE' AND s.item_code = item.code)
                 AND s.formula @> jsonb_build_array(jsonb_build_object('type', 'ITEM', 'code', item.code))) THEN
        RAISE EXCEPTION 'a formula in force uses this allowance' USING ERRCODE = '23503';
    END IF;
    RETURN item;
END
$fn$;
REVOKE ALL ON FUNCTION payroll_allowances_keep_in_formulas() FROM PUBLIC;
CREATE TRIGGER payroll_allowances_keep_in_formulas_gone BEFORE DELETE ON payroll_allowances
    FOR EACH ROW EXECUTE FUNCTION payroll_allowances_keep_in_formulas();
CREATE TRIGGER payroll_allowances_keep_in_formulas_new BEFORE INSERT ON payroll_allowances
    FOR EACH ROW WHEN (NEW.stopped_at IS NOT NULL) EXECUTE FUNCTION payroll_allowances_keep_in_formulas();
CREATE TRIGGER payroll_allowances_keep_in_formulas_off BEFORE UPDATE OF stopped_at ON payroll_allowances
    FOR EACH ROW WHEN (OLD.stopped_at IS NULL AND NEW.stopped_at IS NOT NULL)
    EXECUTE FUNCTION payroll_allowances_keep_in_formulas();

-- (3) ---------------------------------------------------------------------------------------------------------------

ALTER TABLE payroll_runs
    ADD COLUMN item_rules jsonb CONSTRAINT payroll_runs_item_rules CHECK (jsonb_typeof(item_rules) = 'object');
COMMENT ON COLUMN payroll_runs.item_rules IS
    'The formulas this run was last calculated with, allowance code -> parts (T-0280); NULL = none. Kept from sending on.';
GRANT UPDATE (item_rules) ON payroll_runs TO app_user, app_worker;
