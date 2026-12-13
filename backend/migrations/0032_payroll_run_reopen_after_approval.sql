-- T-0140 (violations review, orch addition a): a payroll run calculated BEFORE an objection to a
-- penalty was filed, accepted or amended must not be locked as it is — it would deduct the wrong
-- amount. The lock is refused and the run goes back to CALCULATED so HR can recalculate it and send it
-- for approval again (the lock stays a manual click). The state machine of 0020 had no way back from
-- APPROVED; this adds exactly one transition: APPROVED → CALCULATED. Everything else is unchanged
-- (a LOCKED run never changes; totals change only while DRAFT / CALCULATED).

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
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION payroll_runs_check_status() FROM PUBLIC;
