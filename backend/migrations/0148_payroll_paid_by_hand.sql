-- 0148 — T-0280 S3m-3: what was paid by hand outside a payroll run is recorded; and two ready allowances take shorter names.
--
-- (1) payroll_outside_payments (new): one row = one person got one item of a LOCKED run by hand. `code` is the code of the amount in
--     payroll_payslips.facts -> outside_run (an addition; later overtime too), `amount` the sum of that code when it was recorded.
--     Written once; taking it back fills the three taken_back columns and keeps the row. At most one standing row per person, item
--     and run. No row = nobody said that it was paid.
-- (2) payroll_runs_paid_by_hand (new trigger): a locked run is not reopened while such a row stands, since its amounts could change.
--     The api answers first (`payroll::reopen`); this also stops the release before, which does not know the table.
-- (3) permission payroll.run.pay_outside. Every role that holds payroll.run.manage gets it, with the same reach: that right
--     records salaries as paid today. The company can take it away from a role. Pattern of 0099.
-- (4) payroll_allowances: rows of two ready allowances that have exactly the old ready names take the new ones, and the trigger
--     function of 0129 / 0134 writes the new ones. Another name is the company's word and stays; so does the old one where the
--     company has an allowance of its own under the new name. Payslips keep the names that were written on them. Pattern of 0134.
--
-- No amount, entry, payslip or run is read or written. Expand only; the release before runs on it and writes none of (1). Rollback:
-- drop the trigger, its function and the table; lost is who was recorded as paid by hand, no amount.
--
-- Written by claude-backend (card T-0280 S3m-3; 0148 given by claude-orch: 0143 to 0147 belong to open branches, so the gapless test
-- stays red until they merge), claude-db sign-off pending.

-- (1) ---------------------------------------------------------------------------------------------------------------

CREATE TABLE payroll_outside_payments (
    id                          uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                   uuid        NOT NULL REFERENCES tenants (id),
    run_id                      uuid        NOT NULL,
    employee_id                 uuid        NOT NULL,
    code                        text        NOT NULL CHECK (char_length(code) BETWEEN 1 AND 60),
    -- Halalas.
    amount                      bigint      NOT NULL CHECK (amount > 0),
    paid_on                     date        NOT NULL,
    reference                   text        CHECK (char_length(reference) BETWEEN 1 AND 60),
    idempotency_key             uuid        NOT NULL,
    recorded_by_membership_id   uuid        NOT NULL,
    recorded_at                 timestamptz NOT NULL DEFAULT now(),
    taken_back_by_membership_id uuid,
    taken_back_at               timestamptz,
    -- Free text: stays under RLS, never logged or audited.
    taken_back_reason           text        CHECK (char_length(taken_back_reason) BETWEEN 10 AND 300),
    UNIQUE (tenant_id, id),
    CONSTRAINT payroll_outside_payments_taken_back CHECK (
        num_nonnulls(taken_back_by_membership_id, taken_back_at, taken_back_reason) IN (0, 3)),
    CONSTRAINT payroll_outside_payments_run_fk FOREIGN KEY (tenant_id, run_id)
        REFERENCES payroll_runs (tenant_id, id),
    CONSTRAINT payroll_outside_payments_employee_fk FOREIGN KEY (tenant_id, employee_id)
        REFERENCES employees (tenant_id, id),
    CONSTRAINT payroll_outside_payments_recorded_by_fk FOREIGN KEY (tenant_id, recorded_by_membership_id)
        REFERENCES user_memberships (tenant_id, id),
    CONSTRAINT payroll_outside_payments_taken_back_by_fk FOREIGN KEY (tenant_id, taken_back_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
CREATE UNIQUE INDEX payroll_outside_payments_standing
    ON payroll_outside_payments (tenant_id, run_id, employee_id, code) WHERE taken_back_at IS NULL;
-- One form sent twice is stored once.
CREATE UNIQUE INDEX payroll_outside_payments_key
    ON payroll_outside_payments (tenant_id, idempotency_key, employee_id, code);
CREATE INDEX payroll_outside_payments_employee ON payroll_outside_payments (tenant_id, employee_id);
COMMENT ON TABLE payroll_outside_payments IS
    'Tenant-owned. Who got an item of a locked run by hand, outside the run, and when; taken back rows stay (T-0280).';

ALTER TABLE payroll_outside_payments ENABLE ROW LEVEL SECURITY;
ALTER TABLE payroll_outside_payments FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON payroll_outside_payments
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
-- The worker reads it: a queued reopening runs there.
GRANT SELECT ON payroll_outside_payments TO app_user, app_worker;
GRANT INSERT (tenant_id, run_id, employee_id, code, amount, paid_on, reference, idempotency_key, recorded_by_membership_id)
    ON payroll_outside_payments TO app_user;
GRANT UPDATE (taken_back_by_membership_id, taken_back_at, taken_back_reason) ON payroll_outside_payments TO app_user;

-- (2) ---------------------------------------------------------------------------------------------------------------

CREATE FUNCTION payroll_runs_paid_by_hand() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF EXISTS (SELECT 1 FROM payroll_outside_payments AS p
               WHERE p.tenant_id = OLD.tenant_id AND p.run_id = OLD.id AND p.taken_back_at IS NULL) THEN
        RAISE EXCEPTION 'a payroll run with an amount paid by hand cannot be reopened' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION payroll_runs_paid_by_hand() FROM PUBLIC;
CREATE TRIGGER payroll_runs_paid_by_hand BEFORE UPDATE OF status ON payroll_runs
    FOR EACH ROW WHEN (OLD.status = 'LOCKED' AND NEW.status <> 'LOCKED')
    EXECUTE FUNCTION payroll_runs_paid_by_hand();

-- (3) ---------------------------------------------------------------------------------------------------------------

INSERT INTO permissions (code, module, description)
VALUES ('payroll.run.pay_outside', 'payroll',
        'Record what was paid by hand outside a locked payroll run, and take it back with a reason (never one''s own, the account owner excepted)')
ON CONFLICT (code) DO NOTHING;

-- FORCE RLS would hide every row from the migrator; restored in this transaction (pattern of 0033 and 0099).
ALTER TABLE role_permissions NO FORCE ROW LEVEL SECURITY;
INSERT INTO role_permissions (tenant_id, role_id, permission_code, reach)
SELECT manage.tenant_id, manage.role_id, 'payroll.run.pay_outside', manage.reach
FROM role_permissions AS manage
WHERE manage.permission_code = 'payroll.run.manage'
ON CONFLICT (tenant_id, role_id, permission_code) DO NOTHING;
ALTER TABLE role_permissions FORCE ROW LEVEL SECURITY;

-- (4) ---------------------------------------------------------------------------------------------------------------

-- Before the rows: one written after this file gets the new names.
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
        ('PAY_READY_MOBILE', 'بدل هاتف', 'Mobile allowance'),
        ('PAY_READY_FOOD', 'بدل الطعام', 'Food allowance'),
        ('PAY_READY_EDUCATION', 'بدل تعليم', 'Education allowance'),
        ('PAY_READY_COST_OF_LIVING', 'بدل غلاء المعيشة', 'Cost of living allowance')
    ) AS r (code, name_ar, name_en) ON r.code = NEW.code
    ON CONFLICT (tenant_id, code) DO NOTHING;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION payroll_pay_components_item() FROM PUBLIC;

LOCK TABLE payroll_allowances IN SHARE ROW EXCLUSIVE MODE;
ALTER TABLE payroll_allowances NO FORCE ROW LEVEL SECURITY;

-- Every allowance without marks, tatweel and double spaces, and without the article of its second word.
WITH plain AS (
    SELECT tenant_id, code,
           regexp_replace(
               btrim(regexp_replace(regexp_replace(name_ar, '[\u0610-\u061A\u0640\u064B-\u065F]', '', 'g'), '\s+', ' ', 'g')),
               '^(ال)?بدل (ال)?', 'بدل ') AS name
    FROM payroll_allowances
)
UPDATE payroll_allowances AS a
SET name_ar = n.new_ar
FROM (VALUES
    ('PAY_READY_MOBILE', 'بدل الهاتف', 'Mobile allowance', 'بدل هاتف'),
    ('PAY_READY_EDUCATION', 'بدل التعليم', 'Education allowance', 'بدل تعليم')
) AS n (code, old_ar, old_en, new_ar)
WHERE a.code = n.code AND a.name_ar = n.old_ar AND a.name_en = n.old_en
  AND NOT EXISTS (SELECT 1 FROM plain AS o
                  WHERE o.tenant_id = a.tenant_id AND o.code <> a.code AND o.name = n.new_ar);

ALTER TABLE payroll_allowances FORCE ROW LEVEL SECURITY;
