-- 0162 — T-0280 S3q: a ready item nobody used can be taken off the company's list, and housing has a switch.
--
-- (1) payroll_allowances, payroll_ready_entry_types + removed_at: since when the company does not want a ready item in its list
--     at all. Ready items live in the code, so nothing can be deleted; the row says it. Removed = `removed_at` AND `stopped_at`:
--     everything that refuses an item that is off (a new entry, a new amount, a formula) refuses it without knowing the column.
--     The release before reads such an item as one that is off, and by switching it on there it is back in the list: that is why
--     no CHECK ties the two columns. Put back: both NULL. An item of the company itself is deleted as before.
-- (2) payroll_item_settings: the company row of housing may now say `enabled = false`: housing is off. Housing stands in the
--     contract and has no item row with a `stopped_at`. The CHECK that kept `enabled` out of company rows gets this one more
--     exception beside ABSENCE (0135). `true` is never stored: no value is on, as before.
-- (3) contracts, contract_pay_changes: one trigger function that refuses housing while it is off for the company, if the contract
--     still counts today: it did not end, and the person did not leave. It takes the lock `housing_item:<tenant>` shared, until
--     the transaction ends; whoever switches housing takes it alone. So no contract gets housing between the count of those who
--     have it and the switch. The services take the same lock and ask the same before they write, and say it in words (409
--     ITEM_OFF, `people::housing_item`): the trigger is the last guard, and what stops the release before, which does not know
--     the switch.
--
-- No row is written or changed. Housing is on for every company, so (3) refuses nothing until a company switches it off,
-- which it can only while nobody has housing in a contract. The calculation reads none of it: what a contract says is paid.
-- Expand only. A save of the housing settings by the release before writes `enabled` NULL, which switches housing on again: the
-- safe side, and only while both run.
--
-- Written by claude-backend (card T-0280 S3q; 0162 given by claude-orch), claude-db sign-off pending.

-- (1) ---------------------------------------------------------------------------------------------------------------

ALTER TABLE payroll_allowances ADD COLUMN removed_at timestamptz;
COMMENT ON COLUMN payroll_allowances.removed_at IS
    'A ready allowance the company took off its list (with stopped_at; alone it means nothing). Its names stay for what was printed (T-0280).';
GRANT INSERT (removed_at), UPDATE (removed_at) ON payroll_allowances TO app_user;

ALTER TABLE payroll_ready_entry_types ADD COLUMN removed_at timestamptz;
COMMENT ON COLUMN payroll_ready_entry_types.removed_at IS
    'A ready type the company took off its list (with stopped_at; alone it means nothing) (T-0280).';
GRANT INSERT (removed_at), UPDATE (removed_at) ON payroll_ready_entry_types TO app_user;

-- (2) ---------------------------------------------------------------------------------------------------------------

ALTER TABLE payroll_item_settings
    DROP CONSTRAINT payroll_item_settings_company_switch,
    ADD CONSTRAINT payroll_item_settings_company_switch CHECK (
        pay_group_id IS NOT NULL OR enabled IS NULL
        OR (item_kind = 'DEDUCTION' AND item_code = 'ABSENCE')
        OR (item_kind = 'ALLOWANCE' AND item_code = 'HOUSING' AND NOT enabled));

-- (3) ---------------------------------------------------------------------------------------------------------------

-- Runs with the rights of the caller: both roles read the tables below, and row-level security stays in force.
CREATE FUNCTION contracts_housing_item_on() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
DECLARE
    v_today     date := (now() AT TIME ZONE 'Asia/Riyadh')::date;
    v_employee  uuid;
    v_end       date;
BEGIN
    PERFORM pg_advisory_xact_lock_shared(hashtextextended('housing_item:' || NEW.tenant_id::text, 0));
    -- A statement of its own: it sees what was committed while the lock was waited for.
    IF NOT EXISTS (SELECT 1 FROM payroll_item_settings AS s
                   WHERE s.tenant_id = NEW.tenant_id AND s.pay_group_id IS NULL
                     AND s.item_kind = 'ALLOWANCE' AND s.item_code = 'HOUSING' AND NOT s.enabled) THEN
        RETURN NEW;
    END IF;
    IF TG_TABLE_NAME = 'contracts' THEN
        v_employee := NEW.employee_id;
        v_end := NEW.end_date;
    ELSE
        SELECT c.employee_id, c.end_date INTO v_employee, v_end
        FROM contracts AS c WHERE c.tenant_id = NEW.tenant_id AND c.id = NEW.contract_id;
    END IF;
    IF (v_end IS NULL OR v_end >= v_today)
       AND NOT EXISTS (SELECT 1 FROM employees AS e
                       WHERE e.tenant_id = NEW.tenant_id AND e.id = v_employee AND e.end_date < v_today) THEN
        RAISE EXCEPTION 'housing is switched off' USING ERRCODE = '23514', CONSTRAINT = 'contracts_housing_item_on';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION contracts_housing_item_on() FROM PUBLIC;
CREATE TRIGGER contracts_housing_item_on_new BEFORE INSERT ON contracts
    FOR EACH ROW WHEN (NEW.housing_allowance > 0) EXECUTE FUNCTION contracts_housing_item_on();
-- Only another amount: the row keeps the pay of the first day, and a later change may have ended the housing it names.
CREATE TRIGGER contracts_housing_item_on_changed BEFORE UPDATE OF housing_allowance ON contracts
    FOR EACH ROW WHEN (NEW.housing_allowance > 0 AND NEW.housing_allowance IS DISTINCT FROM OLD.housing_allowance)
    EXECUTE FUNCTION contracts_housing_item_on();
CREATE TRIGGER contract_pay_changes_housing_item_on BEFORE INSERT ON contract_pay_changes
    FOR EACH ROW WHEN (NEW.housing_allowance > 0) EXECUTE FUNCTION contracts_housing_item_on();
