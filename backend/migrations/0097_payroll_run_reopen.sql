-- 0097 — T-0244 S2: a locked payroll run is reopened, by its own right (`payroll.run.reopen`, held by no role but the
-- company owner by default), with a written reason (in the audit entry of the reopening, never on the row).
--
-- Until now a LOCKED run never changed (0020, 0032, 0037: the first line of the status trigger). This adds exactly one
-- way out: LOCKED -> CALCULATED, and only while nothing has happened since the lock that a reopened run would make wrong:
--   * no payment place of the run's payslips exists (0056 / 0057 / 0063: paid, handed over, received, not received,
--     carried, or undone again: every place is kept), and nothing was paid with it (a place whose home is this run,
--     other than an amount still CARRIED and waiting for it);
--   * no payslip of the run was corrected (0055), cancelled corrections included;
--   * no later run of the same legal entity was ever sent for approval (reviewed_at stays once written, 0058);
--   * the lock settled nothing in another module: no payslip line of a loan or advance installment, a disciplinary
--     penalty or refund, or a custody charge. The lock marks those as deducted for good, without keeping which amount
--     came from which run (loans, discipline, custody), so a reopened run could not give them back exactly.
-- The service answers each case with its own 409 first (`payroll::runs::reopen`); this trigger is the second layer.
--
-- The reopened row: status CALCULATED, needs_recalculation true (it is calculated again before it is sent), approved_at,
-- locked_at and locked_by cleared (the 0020 CHECK locked_at <=> LOCKED stays true), payments_tracked false (the 0056
-- CHECK; the next lock sets it again), reopen_count + 1 and reopened_at set; every other column unchanged. reviewed_at
-- and approval_request_id stay: the run was sent, so it is never deleted (0058), and the next sending writes a new
-- approval request while the approved one stays as it was.
--
-- Works with the code of the release before it: two columns with a default (no table rewrite), no row changed, the old
-- code never names them and never tries to change a LOCKED run. The table keeps RLS + FORCE and its tenant_isolation
-- policy (0020).
--
-- Written by claude-backend (card T-0244 S2; 0097 = the next free number after main's 0096); claude-db sign-off pending.

ALTER TABLE payroll_runs
    ADD COLUMN reopen_count integer NOT NULL DEFAULT 0,
    ADD COLUMN reopened_at timestamptz;
ALTER TABLE payroll_runs
    ADD CONSTRAINT payroll_runs_reopen_count CHECK (reopen_count BETWEEN 0 AND 1000),
    ADD CONSTRAINT payroll_runs_reopened CHECK ((reopen_count = 0) = (reopened_at IS NULL));
COMMENT ON COLUMN payroll_runs.reopen_count IS
    'How often the locked run was reopened (T-0244 S2); also the version a reopening must name.';
COMMENT ON COLUMN payroll_runs.reopened_at IS
    'The last reopening of the locked run; NULL when it was never reopened (T-0244 S2).';

-- Only the api reopens a run; the worker never does.
GRANT UPDATE (reopen_count, reopened_at) ON payroll_runs TO app_user;

-- The state machine of 0037, unchanged, with the one way out of LOCKED in front of it.
CREATE OR REPLACE FUNCTION payroll_runs_check_status() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
DECLARE
    moved constant text[] := ARRAY['status', 'needs_recalculation', 'approved_at', 'locked_at',
                                   'locked_by_membership_id', 'payments_tracked', 'reopen_count', 'reopened_at',
                                   'updated_at'];
BEGIN
    IF OLD.status = 'LOCKED' THEN
        IF NEW.status IS DISTINCT FROM 'CALCULATED'
           OR NOT NEW.needs_recalculation
           OR NEW.approved_at IS NOT NULL
           OR NEW.locked_at IS NOT NULL
           OR NEW.locked_by_membership_id IS NOT NULL
           OR NEW.reopen_count IS DISTINCT FROM OLD.reopen_count + 1
           OR NEW.reopened_at IS NULL
           OR (to_jsonb(NEW) - moved) IS DISTINCT FROM (to_jsonb(OLD) - moved) THEN
            RAISE EXCEPTION 'a locked payroll run cannot change' USING ERRCODE = '23514';
        END IF;
        IF EXISTS (SELECT 1 FROM payroll_salary_places p
                    WHERE p.tenant_id = OLD.tenant_id
                      AND (p.run_id = OLD.id
                           OR (p.home_run_id = OLD.id AND NOT (p.state = 'CARRIED' AND p.closed_at IS NULL)))) THEN
            RAISE EXCEPTION 'a payroll run with a recorded payment cannot be reopened' USING ERRCODE = '23514';
        END IF;
        IF EXISTS (SELECT 1 FROM payroll_payslip_corrections c
                    WHERE c.tenant_id = OLD.tenant_id AND c.run_id = OLD.id) THEN
            RAISE EXCEPTION 'a payroll run with a corrected payslip cannot be reopened' USING ERRCODE = '23514';
        END IF;
        IF EXISTS (SELECT 1 FROM payroll_runs r
                    WHERE r.tenant_id = OLD.tenant_id AND r.legal_entity_id = OLD.legal_entity_id
                      AND r.period_start > OLD.period_start AND r.reviewed_at IS NOT NULL) THEN
            RAISE EXCEPTION 'a later payroll run of the legal entity was sent: this one cannot be reopened'
                USING ERRCODE = '23514';
        END IF;
        IF EXISTS (SELECT 1 FROM payroll_payslips s CROSS JOIN LATERAL jsonb_array_elements(s.lines) AS l (line)
                    WHERE s.tenant_id = OLD.tenant_id AND s.run_id = OLD.id
                      AND l.line->>'code' IN ('LOAN_INSTALLMENT', 'ADVANCE_RECOVERY', 'DISCIPLINARY_DEDUCTION',
                                              'SUSPENSION_UNPAID', 'DISCIPLINARY_REFUND', 'CUSTODY_DAMAGE')) THEN
            RAISE EXCEPTION 'the lock of this payroll run settled deductions of other records: it cannot be reopened'
                USING ERRCODE = '23514';
        END IF;
        NEW.payments_tracked := false;
        RETURN NEW;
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
    -- The reopening columns move only with the reopening above.
    IF (NEW.reopen_count, NEW.reopened_at) IS DISTINCT FROM (OLD.reopen_count, OLD.reopened_at) THEN
        RAISE EXCEPTION 'only the reopening of a locked payroll run counts a reopening' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION payroll_runs_check_status() FROM PUBLIC;

-- Permission catalog (global, no runtime grant).
INSERT INTO permissions (code, module, description)
VALUES ('payroll.run.reopen', 'payroll',
        'Reopen a locked payroll run with a written reason while nothing of it was paid, corrected or settled')
ON CONFLICT (code) DO NOTHING;
