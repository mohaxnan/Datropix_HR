-- 0134 — T-0280 S3c: the names of the ready allowances, commission off for a company that starts now, and a place for the
-- description of housing. No amount, entry, payslip or run is read or written.
--
-- (1) payroll_item_settings.description (new, NULL): what the company says about an item that has no row of its own. Used for
--     housing, which stands in the contract. Company row only. Row level security, grants per column and the version of the
--     row are those of 0131.
-- (2) payroll_allowances, one row for every company that exists and has no commission: the ready allowance, switched ON. From
--     this release on, no row means OFF, so a company that starts later switches it on itself. Left out: a company that calls an
--     allowance of its own so; the ready one is hidden there, as before.
-- (3) payroll_allowances, TRANSPORT: a row that has exactly the two old ready names takes the new ones. Any other name is the
--     company's word and stays. Also left out: a company that has an allowance of its own under the new name; it would have two
--     of one name. Payslips keep the names that were written on them.
-- (4) payroll_pay_components_item (trigger function of 0129): an item that a row makes gets its ready names, for all seven.
--
-- The release before this one runs on the migrated database:
--   - it names the columns it reads and writes, so it neither sees nor clears the new one;
--   - it shows commission switched on, as it is for every company that existed. A company that starts while both run finds it on
--     in the old one and off in the new one until somebody uses it; the first use makes its row, switched on;
--   - it shows the new name of transport, as a stored name. One thing it does not know: «بدل النقل» TYPED for an employee in the
--     old release while both run, in a company whose row was renamed, makes an allowance of its own. Picking it from the list
--     does not. Nobody is paid another amount by it.
--
-- Written by claude-backend (card T-0280 S3c; 0134 given by claude-orch), claude-db sign-off pending.

-- (1) ---------------------------------------------------------------------------------------------------------------

ALTER TABLE payroll_item_settings
    ADD COLUMN description text CONSTRAINT payroll_item_settings_description CHECK (char_length(description) BETWEEN 1 AND 500),
    ADD CONSTRAINT payroll_item_settings_description_scope CHECK (description IS NULL OR pay_group_id IS NULL);
COMMENT ON COLUMN payroll_item_settings.description IS
    'Company row only: what the company says about an item without a row of its own (housing, T-0280). The others have theirs.';
GRANT INSERT (description) ON payroll_item_settings TO app_user;
GRANT UPDATE (description) ON payroll_item_settings TO app_user;

-- (4), before the rows: a row written after this file gets the new names --------------------------------------------

CREATE OR REPLACE FUNCTION payroll_pay_components_item() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    -- The lock of `components::hold_allowance_codes`: no item is deleted meanwhile.
    PERFORM pg_advisory_xact_lock(hashtextextended('pay_components:' || NEW.tenant_id::text, 0));
    -- The names of `components::READY_ALLOWANCES`; any other code has the names of the row.
    INSERT INTO payroll_allowances (tenant_id, code, name_ar, name_en)
    SELECT NEW.tenant_id, NEW.code, COALESCE(r.name_ar, NEW.name_ar),
           CASE WHEN r.code IS NULL THEN NULLIF(NEW.name_en, NEW.name_ar) ELSE r.name_en END
    FROM (SELECT 1) AS one
    LEFT JOIN (VALUES
        ('TRANSPORT', 'بدل مواصلات', 'Transportation'),
        ('COMMISSION_ALLOWANCE', 'عمولة', 'Commission'),
        ('PAY_READY_REMOTE_WORK', 'بدل العمل عن بعد', 'Remote work allowance'),
        ('PAY_READY_MOBILE', 'بدل الهاتف', 'Mobile allowance'),
        ('PAY_READY_FOOD', 'بدل الطعام', 'Food allowance'),
        ('PAY_READY_EDUCATION', 'بدل التعليم', 'Education allowance'),
        ('PAY_READY_COST_OF_LIVING', 'بدل غلاء المعيشة', 'Cost of living allowance')
    ) AS r (code, name_ar, name_en) ON r.code = NEW.code
    ON CONFLICT (tenant_id, code) DO NOTHING;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION payroll_pay_components_item() FROM PUBLIC;

-- (2), (3) ----------------------------------------------------------------------------------------------------------

-- The 0033 pattern: FORCE RLS would hide every row from the migrator; restored in this transaction.
LOCK TABLE payroll_allowances IN SHARE ROW EXCLUSIVE MODE;
ALTER TABLE payroll_allowances NO FORCE ROW LEVEL SECURITY;

-- A name without marks, tatweel and double spaces; the article and the last letter are spelled out below.
CREATE TEMPORARY TABLE own_names ON COMMIT DROP AS
SELECT tenant_id, code,
       btrim(regexp_replace(regexp_replace(name_ar, '[\u0610-\u061A\u0640\u064B-\u065F]', '', 'g'), '\s+', ' ', 'g')) AS name
FROM payroll_allowances;

INSERT INTO payroll_allowances (tenant_id, code, name_ar, name_en)
SELECT t.id, 'COMMISSION_ALLOWANCE', 'عمولة', 'Commission'
FROM tenants AS t
WHERE NOT EXISTS (SELECT 1 FROM own_names AS o
                  WHERE o.tenant_id = t.id AND o.name IN ('عمولة', 'العمولة', 'عموله', 'العموله'))
ON CONFLICT (tenant_id, code) DO NOTHING;

UPDATE payroll_allowances AS a
SET name_ar = 'بدل مواصلات', name_en = 'Transportation'
WHERE a.code = 'TRANSPORT' AND a.name_ar = 'بدل النقل' AND a.name_en = 'Transport allowance'
  AND NOT EXISTS (SELECT 1 FROM own_names AS o
                  WHERE o.tenant_id = a.tenant_id AND o.code <> 'TRANSPORT'
                    AND o.name IN ('بدل مواصلات', 'بدل المواصلات', 'البدل مواصلات', 'البدل المواصلات'));

ALTER TABLE payroll_allowances FORCE ROW LEVEL SECURITY;
