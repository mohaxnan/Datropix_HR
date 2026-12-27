-- 0105 — T-0244 slice 5 safeguards: what a skipped payroll month gave back to waiting, and how HR closes it.
--
-- A skip (0101) frees what the month's calculation held: penalties, unpaid suspension days, custody charges and
-- attendance differences wait for the next run again, and loan installments move one month on. In a month that was
-- paid outside this system the same money may already have been taken there, so taking it again would be a deduction
-- without basis (knowledge/payroll-exports-and-part-time.md §13.4). Two changes:
--
--   (1) payroll_skip_items: one row per item a skip gave back, written by the skip in its own transaction. `skipped_at`
--       is the run's `skipped_at` of that skip, so a month skipped, taken back and skipped again keeps both lists.
--       `amount` = what the month's calculation held (halalas; an attendance difference is signed, below zero = taken),
--       `deducted_before` = what locked runs had deducted of the item at that moment (penalties and custody charges),
--       so a later deduction is seen. HR closes a penalty, a suspension or a custody charge once, with a reason:
--       SETTLED_OUTSIDE (the month's share was taken outside this system) or CANCELLED (the company gives up the
--       rest). Loan installments (moved) and attendance differences (settled outside on the sheet, 0065) are listed
--       only. A closed row never changes; no row changes its facts. Goes with its run (cascade): a run is deleted only
--       after its skip was taken back (0058, 0101).
--   (2) discipline_violations + `waived_at`, `waive_reason`: the company gives up what is left of an approved money
--       penalty that payroll has not taken (the CANCELLED of (1)). A waived penalty is never held again, never changes,
--       and nothing of it is held at that moment. SETTLED_OUTSIDE needs no column: it adds the month's share to
--       `deducted_total` as a locked run does (0024). Custody charges reuse RECOVERED and WAIVED (0059).
--
-- The state machine of 0022 / 0024 is not rewritten: the freeze of a waived row is a trigger of its own, so a later
-- CREATE OR REPLACE of `discipline_violations_check_status()` keeps it.
--
-- Expand only: one new table, two nullable columns, one constraint, two triggers. The release before this one never
-- writes these, and reads every penalty as before (none is waived).
--
-- Written by claude-backend (card T-0244 S5 safeguards; 0105 given by claude-orch, 0102-0104 are open PRs), claude-db
-- sign-off pending.

-- (1) -------------------------------------------------------------------------------------------

CREATE TABLE payroll_skip_items (
    id                       uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                uuid        NOT NULL REFERENCES tenants (id),
    run_id                   uuid        NOT NULL,
    skipped_at               timestamptz NOT NULL,
    kind                     text        NOT NULL
        CHECK (kind IN ('PENALTY', 'SUSPENSION', 'CUSTODY_CHARGE', 'ATTENDANCE_DIFFERENCE', 'LOAN_INSTALLMENT')),
    -- The row of the item in its own module: violation, damage case, installment; for an attendance difference the
    -- first of `difference_ids`.
    item_id                  uuid        NOT NULL,
    employee_id              uuid        NOT NULL,
    amount                   bigint      NOT NULL CHECK (amount BETWEEN -100000000000 AND 100000000000),
    deducted_before          bigint      NOT NULL DEFAULT 0 CHECK (deducted_before BETWEEN 0 AND 100000000000),
    difference_ids           uuid[]      NOT NULL DEFAULT '{}' CHECK (cardinality(difference_ids) <= 62),
    outcome                  text        CHECK (outcome IN ('SETTLED_OUTSIDE', 'CANCELLED')),
    outcome_reason           text        CHECK (char_length(outcome_reason) BETWEEN 10 AND 300),
    decided_at               timestamptz,
    decided_by_membership_id uuid,
    created_at               timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, run_id, skipped_at, kind, item_id),
    CONSTRAINT payroll_skip_items_amount CHECK (amount >= 0 OR kind = 'ATTENDANCE_DIFFERENCE'),
    CONSTRAINT payroll_skip_items_differences
        CHECK ((kind = 'ATTENDANCE_DIFFERENCE') = (cardinality(difference_ids) > 0)),
    CONSTRAINT payroll_skip_items_outcome CHECK (
        (outcome IS NULL) = (outcome_reason IS NULL)
        AND (outcome IS NULL) = (decided_at IS NULL)
        AND (outcome IS NULL) = (decided_by_membership_id IS NULL)
        AND (outcome IS NULL OR kind IN ('PENALTY', 'SUSPENSION', 'CUSTODY_CHARGE'))),
    CONSTRAINT payroll_skip_items_run_fk FOREIGN KEY (tenant_id, run_id)
        REFERENCES payroll_runs (tenant_id, id) ON DELETE CASCADE,
    CONSTRAINT payroll_skip_items_employee_fk FOREIGN KEY (tenant_id, employee_id)
        REFERENCES employees (tenant_id, id),
    CONSTRAINT payroll_skip_items_decided_by_fk FOREIGN KEY (tenant_id, decided_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
CREATE INDEX payroll_skip_items_employee_idx ON payroll_skip_items (tenant_id, employee_id);
COMMENT ON TABLE payroll_skip_items IS
    'Tenant-owned. What a skipped payroll month gave back to waiting, and how HR closed it (T-0244 S5).';
COMMENT ON COLUMN payroll_skip_items.outcome_reason IS
    'Why HR closed the item, 10-300 characters. Stays under RLS, never logged (T-0244 S5).';

-- Closed once; the facts never change.
CREATE FUNCTION payroll_skip_items_check() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
DECLARE
    closing CONSTANT text[] := ARRAY['outcome', 'outcome_reason', 'decided_at', 'decided_by_membership_id'];
BEGIN
    IF OLD.outcome IS NOT NULL OR (to_jsonb(NEW) - closing) IS DISTINCT FROM (to_jsonb(OLD) - closing) THEN
        RAISE EXCEPTION 'a released item of a skipped month is closed once and keeps its facts'
            USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION payroll_skip_items_check() FROM PUBLIC;
CREATE TRIGGER payroll_skip_items_check BEFORE UPDATE ON payroll_skip_items
    FOR EACH ROW EXECUTE FUNCTION payroll_skip_items_check();

ALTER TABLE payroll_skip_items ENABLE ROW LEVEL SECURITY;
ALTER TABLE payroll_skip_items FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON payroll_skip_items
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- Both runtime roles, as the other payroll tables (no job writes these today). Nothing is deleted by hand (the run's
-- cascade only).
GRANT SELECT ON payroll_skip_items TO app_user, app_worker;
GRANT INSERT (tenant_id, run_id, skipped_at, kind, item_id, employee_id, amount, deducted_before, difference_ids)
    ON payroll_skip_items TO app_user, app_worker;
GRANT UPDATE (outcome, outcome_reason, decided_at, decided_by_membership_id) ON payroll_skip_items
    TO app_user, app_worker;

-- (2) -------------------------------------------------------------------------------------------

ALTER TABLE discipline_violations
    ADD COLUMN waived_at    timestamptz,
    ADD COLUMN waive_reason text CHECK (char_length(waive_reason) BETWEEN 10 AND 300),
    ADD CONSTRAINT discipline_violations_waived CHECK (
        (waived_at IS NULL) = (waive_reason IS NULL)
        AND (waived_at IS NULL
             OR (status = 'APPROVED' AND deducted_at IS NULL AND held_amount = 0 AND payroll_run_id IS NULL)));
COMMENT ON COLUMN discipline_violations.waived_at IS
    'The company gave up what payroll had not taken of this penalty; it is never held again (T-0244 S5).';
COMMENT ON COLUMN discipline_violations.waive_reason IS
    'Why the rest of the penalty was given up, 10-300 characters. Stays under RLS, never logged (T-0244 S5).';

CREATE FUNCTION discipline_violations_check_waived() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF (to_jsonb(NEW) - 'updated_at') IS DISTINCT FROM (to_jsonb(OLD) - 'updated_at') THEN
        RAISE EXCEPTION 'a waived penalty cannot change' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION discipline_violations_check_waived() FROM PUBLIC;
CREATE TRIGGER discipline_violations_check_waived BEFORE UPDATE ON discipline_violations
    FOR EACH ROW WHEN (OLD.waived_at IS NOT NULL)
    EXECUTE FUNCTION discipline_violations_check_waived();

GRANT UPDATE (waived_at, waive_reason) ON discipline_violations TO app_user;
