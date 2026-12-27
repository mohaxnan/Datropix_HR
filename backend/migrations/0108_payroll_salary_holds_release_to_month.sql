-- 0108 — T-0244 S7 hardening (T-0116 d779-10): a plain release of a salary hold always names its last month.
--
-- A plain release (no cancel_reference) keeps the hold for every month that was sent: `to_month` is the last of them
-- (0098, q779-B1), and a calculation reads it (`holds::orders_of`, `exclusions::store`). Left NULL, a sent month would
-- lose its hold when it is calculated again or reopened. The service always sets it; this CHECK makes the database
-- refuse a released row with neither `cancel_reference` nor `to_month` (23514), so no later writer can forget it.
-- The 0098 CHECK `payroll_salary_holds_to_month` (only on a plain release, not before the month before from_month)
-- stays as it is.
--
-- Existing rows: every release since 0098 was written by `holds::release`, which sets `to_month` on a plain release in
-- the same UPDATE, and the 0098 trigger refuses any change after a release. The DO block below checks it first and
-- stops the migration with the number of such rows, rather than letting ADD CONSTRAINT fail with a bare violation.
-- No row is changed: a missing `to_month` cannot be rebuilt safely (the runs sent when it was released may have moved
-- since), so such a row needs a person to decide. FORCE ROW LEVEL SECURITY applies to the table owner too, so the
-- count would see no row: FORCE is lifted for this transaction only and restored right after (pattern of 0033 / 0099;
-- on any error everything rolls back with FORCE still on). Migrations never set app.tenant_id (static scan I-SQL-6).
--
-- Works with the code of the release before it: that code already sets `to_month` on every plain release. No new
-- column, no grant, no row written; the table keeps RLS + FORCE and its tenant_isolation policy (0098).
--
-- Idempotent: the constraint checks the catalog first; a second run changes nothing.
-- Written by claude-backend (card T-0244 S7 hardening; 0108 given by claude-orch: 0105-0107 are open PRs that merge
-- first, gapless red until they do); claude-db sign-off pending.

ALTER TABLE payroll_salary_holds NO FORCE ROW LEVEL SECURITY;

DO $$
DECLARE
    missing bigint;
BEGIN
    SELECT count(*) INTO missing FROM payroll_salary_holds
    WHERE released_at IS NOT NULL AND cancel_reference IS NULL AND to_month IS NULL;
    IF missing > 0 THEN
        RAISE EXCEPTION '0108: % released salary hold(s) have neither cancel_reference nor to_month', missing
            USING ERRCODE = '23514';
    END IF;
    IF NOT EXISTS (SELECT 1 FROM pg_constraint
                   WHERE conrelid = 'public.payroll_salary_holds'::regclass
                     AND conname = 'payroll_salary_holds_release_to_month') THEN
        ALTER TABLE payroll_salary_holds ADD CONSTRAINT payroll_salary_holds_release_to_month
            CHECK (released_at IS NULL OR cancel_reference IS NOT NULL OR to_month IS NOT NULL);
    END IF;
END
$$;

ALTER TABLE payroll_salary_holds FORCE ROW LEVEL SECURITY;
