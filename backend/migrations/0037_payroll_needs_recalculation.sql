-- 0037 — T-0168 part B1 (G2): an entry added or deleted AFTER the calculation is in no payslip. Until now the run
-- could still be sent for approval, approved and locked like that: the employee was paid without it, and nothing said
-- so. `payroll_runs.needs_recalculation` remembers it:
--   raised  by the payroll service, under the run's row lock, when an entry of a CALCULATED run is added or deleted,
--           and when a refused lock (0032) sends the run back to CALCULATED;
--   cleared by the calculation only.
-- The service answers 409 `run: ENTRIES_CHANGED`; the trigger below is the second layer: whatever the code path, a run
-- that needs a recalculation never becomes REVIEWED, APPROVED or LOCKED.
--
-- Runs that exist before this migration: comparing times cannot tell (a deleted entry leaves no trace), so every
-- run that is CALCULATED now is marked: HR recalculates it once (one click, same inputs = same result). A run already
-- sent for approval or approved is marked only when it has an entry newer than its calculation; the approval decision
-- or the lock then sends it back to CALCULATED. LOCKED runs never change. No amount is touched.
--
-- Written by claude-backend (card T-0168; 0037 reserved by claude-orch), claude-db sign-off pending.

ALTER TABLE payroll_runs ADD COLUMN needs_recalculation boolean NOT NULL DEFAULT false;
COMMENT ON COLUMN payroll_runs.needs_recalculation IS
    'An entry changed after the calculation (or a lock was refused): the totals are out of date. Cleared only by a new calculation (T-0168).';

GRANT UPDATE (needs_recalculation) ON payroll_runs TO app_user, app_worker;

-- Backfill across every tenant, as in 0033: FORCE ROW LEVEL SECURITY applies to the owner too, so the UPDATE would see
-- no row. FORCE is lifted for this migration's transaction only and restored right after (on any error everything
-- rolls back with FORCE still on). Migrations never set app.tenant_id (static scan I-SQL-6).
ALTER TABLE payroll_runs NO FORCE ROW LEVEL SECURITY;
ALTER TABLE payroll_run_entries NO FORCE ROW LEVEL SECURITY;

UPDATE payroll_runs r SET needs_recalculation = true
 WHERE r.status = 'CALCULATED'
    OR (r.status IN ('REVIEWED', 'APPROVED')
        AND EXISTS (SELECT 1 FROM payroll_run_entries e
                     WHERE e.tenant_id = r.tenant_id AND e.run_id = r.id AND e.created_at > r.calculated_at));

ALTER TABLE payroll_run_entries FORCE ROW LEVEL SECURITY;
ALTER TABLE payroll_runs FORCE ROW LEVEL SECURITY;

-- The state machine of 0032, unchanged, plus the last check.
CREATE OR REPLACE FUNCTION payroll_runs_check_status() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF OLD.status = 'LOCKED' THEN
        RAISE EXCEPTION 'a locked payroll run cannot change' USING ERRCODE = '23514';
    END IF;
    IF NEW.status IS DISTINCT FROM OLD.status AND NOT (
           (OLD.status = 'DRAFT' AND NEW.status = 'CALCULATED')
        OR (OLD.status = 'CALCULATED' AND NEW.status = 'REVIEWED')
        OR (OLD.status = 'REVIEWED' AND NEW.status IN ('APPROVED', 'CALCULATED'))
        OR (OLD.status = 'APPROVED' AND NEW.status IN ('LOCKED', 'CALCULATED'))) THEN
        RAISE EXCEPTION 'payroll run status cannot move from % to %', OLD.status, NEW.status
            USING ERRCODE = '23514';
    END IF;
    IF OLD.status IN ('REVIEWED', 'APPROVED')
       AND (NEW.employee_count, NEW.gross_total, NEW.deduction_total, NEW.net_total,
            NEW.employer_contribution_total, NEW.warning_count, NEW.legal_entity_id, NEW.period_start)
           IS DISTINCT FROM
           (OLD.employee_count, OLD.gross_total, OLD.deduction_total, OLD.net_total,
            OLD.employer_contribution_total, OLD.warning_count, OLD.legal_entity_id, OLD.period_start) THEN
        RAISE EXCEPTION 'a reviewed payroll run cannot change its totals' USING ERRCODE = '23514';
    END IF;
    IF NEW.needs_recalculation AND NEW.status IS DISTINCT FROM OLD.status
       AND NEW.status IN ('REVIEWED', 'APPROVED', 'LOCKED') THEN
        RAISE EXCEPTION 'a payroll run that needs a recalculation cannot become %', NEW.status
            USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION payroll_runs_check_status() FROM PUBLIC;
