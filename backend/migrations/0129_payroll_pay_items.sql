-- 0129 — T-0280 S2: the pay items of the company are data: allowances get a list of their own, additions and deductions a
-- description, and the ready types a switch.
--
-- (1) payroll_allowances (new): one row per allowance code of a company, its two names, a description, whether it is still
--     offered. Until now the "list" was whatever codes the employees' rows (payroll_pay_components, 0020) carried. Those rows
--     keep their amounts, dates and own names; each belongs to its item by (tenant_id, code). How an item is worked out is
--     a fixed amount per employee; a formula (T-0251 S5, ADR-0018) refers to the item by its id.
--     Backfill: every code in use becomes an item with the name the run table shows for it today, the newest one. TRANSPORT is
--     printed with the name of the system, so its item gets that name.
--     payroll_pay_components_item (trigger): a row written with a code that has no item makes the item. This is how the
--     release before this one, which does not know the list, keeps working beside it. payroll_allowances_keep_used (trigger)
--     refuses to delete an item while a row has its code. Both take the lock under which both releases give out codes, so
--     every row always has its item. Not a foreign key: a row can never miss its parent, it makes it.
-- (2) payroll_ready_entry_types (new): what a company changed about a type every company has (BONUS, TRAFFIC_FINE, …): no
--     longer offered, its own description. No row = as delivered. The types and their names stay in the code.
-- (3) payroll_entry_names (0041) + description, version. A name that nothing uses can be deleted: DELETE for the api, and a
--     trigger that refuses it while an entry or a joined name has the code.
-- (4) `version` of the three tables is raised by a trigger, also for a change the release before this one writes.
--
-- No payslip, run, entry or employee's allowance is read by the backfill to be changed, and none is written: amounts stay as
-- they are. Expand only: the release before reads none of this. While both run, it still offers an item that was switched off.
-- payroll_pay_components is locked against writes for the backfill and the index (one row per allowance of an employee: short).
--
-- Written by claude-backend (card T-0280 S2; 0129 given by claude-orch), claude-db sign-off pending.

-- (4) first: the function the tables below use ------------------------------------------------------------------------

CREATE FUNCTION payroll_pay_items_raise_version() RETURNS trigger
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
REVOKE ALL ON FUNCTION payroll_pay_items_raise_version() FROM PUBLIC;

-- (1) ---------------------------------------------------------------------------------------------------------------

CREATE TABLE payroll_allowances (
    id                        uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                 uuid        NOT NULL REFERENCES tenants (id),
    -- The line code, as in payroll_pay_components. Never changes, also when the name does.
    code                      text        NOT NULL CHECK (code ~ '^[A-Z][A-Z0-9_]{0,30}$')
                                          CHECK (code NOT IN ('BASIC', 'HOUSING', 'OTHER')),
    name_ar                   text        NOT NULL CHECK (char_length(name_ar) BETWEEN 1 AND 100),
    -- NULL: no English name, the Arabic one is shown everywhere.
    name_en                   text        CHECK (char_length(name_en) BETWEEN 1 AND 100),
    description               text        CHECK (char_length(description) BETWEEN 1 AND 500),
    -- Since when it is no longer given to anybody new; who has it keeps it. NULL = in use.
    stopped_at                timestamptz,
    version                   integer     NOT NULL DEFAULT 1 CHECK (version >= 1),
    created_by_membership_id  uuid,
    created_at                timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT payroll_allowances_code UNIQUE (tenant_id, code),
    CONSTRAINT payroll_allowances_created_by_fk FOREIGN KEY (tenant_id, created_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
COMMENT ON TABLE payroll_allowances IS
    'Tenant-owned. The allowances of a company beyond the contract''s own: names, description, on or off (T-0280). The amounts are in payroll_pay_components.';

LOCK TABLE payroll_pay_components IN SHARE ROW EXCLUSIVE MODE;

-- The 0033 pattern: FORCE RLS would hide every row from the migrator; restored in this transaction.
ALTER TABLE payroll_pay_components NO FORCE ROW LEVEL SECURITY;
INSERT INTO payroll_allowances (tenant_id, code, name_ar, name_en, created_at)
SELECT DISTINCT ON (c.tenant_id, c.code)
       c.tenant_id, c.code,
       CASE c.code WHEN 'TRANSPORT' THEN 'بدل النقل' ELSE c.name_ar END,
       CASE c.code WHEN 'TRANSPORT' THEN 'Transport allowance' ELSE NULLIF(c.name_en, c.name_ar) END,
       min(c.created_at) OVER (PARTITION BY c.tenant_id, c.code)
FROM payroll_pay_components AS c
ORDER BY c.tenant_id, c.code, c.effective_from DESC, c.created_at DESC, c.id DESC;

CREATE FUNCTION payroll_pay_components_item() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    -- The lock of `components::hold_allowance_codes`: no item is deleted meanwhile.
    PERFORM pg_advisory_xact_lock(hashtextextended('pay_components:' || NEW.tenant_id::text, 0));
    INSERT INTO payroll_allowances (tenant_id, code, name_ar, name_en)
    VALUES (NEW.tenant_id, NEW.code,
            CASE NEW.code WHEN 'TRANSPORT' THEN 'بدل النقل' ELSE NEW.name_ar END,
            CASE NEW.code WHEN 'TRANSPORT' THEN 'Transport allowance' ELSE NULLIF(NEW.name_en, NEW.name_ar) END)
    ON CONFLICT (tenant_id, code) DO NOTHING;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION payroll_pay_components_item() FROM PUBLIC;
CREATE TRIGGER payroll_pay_components_item BEFORE INSERT ON payroll_pay_components
    FOR EACH ROW EXECUTE FUNCTION payroll_pay_components_item();

CREATE FUNCTION payroll_allowances_keep_used() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    PERFORM pg_advisory_xact_lock(hashtextextended('pay_components:' || OLD.tenant_id::text, 0));
    IF EXISTS (SELECT 1 FROM payroll_pay_components AS c
               WHERE c.tenant_id = OLD.tenant_id AND c.code = OLD.code) THEN
        RAISE EXCEPTION 'an allowance that was used is stopped, not deleted' USING ERRCODE = '23503';
    END IF;
    RETURN OLD;
END
$fn$;
REVOKE ALL ON FUNCTION payroll_allowances_keep_used() FROM PUBLIC;
CREATE TRIGGER payroll_allowances_keep_used BEFORE DELETE ON payroll_allowances
    FOR EACH ROW EXECUTE FUNCTION payroll_allowances_keep_used();

-- For that check, and for the use of an item.
CREATE INDEX payroll_pay_components_code ON payroll_pay_components (tenant_id, code);
ALTER TABLE payroll_pay_components FORCE ROW LEVEL SECURITY;

ALTER TABLE payroll_allowances ENABLE ROW LEVEL SECURITY;
ALTER TABLE payroll_allowances FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON payroll_allowances
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
CREATE TRIGGER payroll_allowances_raise_version BEFORE UPDATE ON payroll_allowances
    FOR EACH ROW EXECUTE FUNCTION payroll_pay_items_raise_version();

-- Both roles insert: the trigger above runs with the rights of whoever writes the employee's row (0020: both).
GRANT SELECT ON payroll_allowances TO app_user, app_worker;
GRANT INSERT (tenant_id, code, name_ar, name_en, description, stopped_at, created_by_membership_id)
    ON payroll_allowances TO app_user, app_worker;
GRANT UPDATE (name_ar, name_en, description, stopped_at) ON payroll_allowances TO app_user;
GRANT DELETE ON payroll_allowances TO app_user;

-- (2) ---------------------------------------------------------------------------------------------------------------

CREATE TABLE payroll_ready_entry_types (
    id                        uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                 uuid        NOT NULL REFERENCES tenants (id),
    kind                      text        NOT NULL CHECK (kind IN ('ADDITION', 'DEDUCTION')),
    code                      text        NOT NULL CHECK (code ~ '^[A-Z][A-Z0-9_]{0,30}$'),
    description               text        CHECK (char_length(description) BETWEEN 1 AND 500),
    stopped_at                timestamptz,
    version                   integer     NOT NULL DEFAULT 1 CHECK (version >= 1),
    created_by_membership_id  uuid,
    created_at                timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT payroll_ready_entry_types_code UNIQUE (tenant_id, kind, code),
    CONSTRAINT payroll_ready_entry_types_created_by_fk FOREIGN KEY (tenant_id, created_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
COMMENT ON TABLE payroll_ready_entry_types IS
    'Tenant-owned. What a company changed about a ready type of addition or deduction: off, own description (T-0280). No row = as delivered.';

ALTER TABLE payroll_ready_entry_types ENABLE ROW LEVEL SECURITY;
ALTER TABLE payroll_ready_entry_types FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON payroll_ready_entry_types
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
CREATE TRIGGER payroll_ready_entry_types_raise_version BEFORE UPDATE ON payroll_ready_entry_types
    FOR EACH ROW EXECUTE FUNCTION payroll_pay_items_raise_version();

-- The worker writes none of it; its INSERT columns are those of the isolation suite's foreign-key probe (as in 0041).
GRANT SELECT ON payroll_ready_entry_types TO app_user, app_worker;
GRANT INSERT (tenant_id, kind, code, description, stopped_at, created_by_membership_id)
    ON payroll_ready_entry_types TO app_user, app_worker;
GRANT UPDATE (description, stopped_at) ON payroll_ready_entry_types TO app_user;

-- (3) ---------------------------------------------------------------------------------------------------------------

ALTER TABLE payroll_entry_names
    ADD COLUMN description text CONSTRAINT payroll_entry_names_description CHECK (char_length(description) BETWEEN 1 AND 500),
    ADD COLUMN version integer NOT NULL DEFAULT 1 CONSTRAINT payroll_entry_names_version CHECK (version >= 1);
COMMENT ON COLUMN payroll_entry_names.description IS
    'What the item is for, in the company''s words (T-0280): shown in the settings, never on a payslip.';
GRANT UPDATE (description) ON payroll_entry_names TO app_user;
GRANT DELETE ON payroll_entry_names TO app_user;
CREATE TRIGGER payroll_entry_names_raise_version BEFORE UPDATE ON payroll_entry_names
    FOR EACH ROW EXECUTE FUNCTION payroll_pay_items_raise_version();

CREATE FUNCTION payroll_entry_names_keep_used() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF OLD.joined_into IS NOT NULL
       OR EXISTS (SELECT 1 FROM payroll_run_entries AS e
                  WHERE e.tenant_id = OLD.tenant_id AND e.code = OLD.code)
       OR EXISTS (SELECT 1 FROM payroll_entry_names AS n
                  WHERE n.tenant_id = OLD.tenant_id AND n.joined_into = OLD.code) THEN
        RAISE EXCEPTION 'a name that was used is stopped, not deleted' USING ERRCODE = '23503';
    END IF;
    RETURN OLD;
END
$fn$;
REVOKE ALL ON FUNCTION payroll_entry_names_keep_used() FROM PUBLIC;
CREATE TRIGGER payroll_entry_names_keep_used BEFORE DELETE ON payroll_entry_names
    FOR EACH ROW EXECUTE FUNCTION payroll_entry_names_keep_used();
