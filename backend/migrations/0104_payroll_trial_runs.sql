-- 0104 — T-0244 S9: a trial payroll run, and the export right names the run summary PDF too.
--
-- A trial run is made before a company's first live month, to see what the system calculates: it is calculated and
-- exported (run table, payslip PDFs, run summary PDF) like any open run, but it is never sent for approval, never
-- approved, never locked and so never paid, and it can always be deleted (0058: it was never sent). It is allowed only
-- while its legal entity has no run that was ever locked (LOCKED now, or reopened after a lock: reopen_count > 0, 0097).
-- Employees never see its payslips: they read payslips of LOCKED runs only, and a trial run is never LOCKED.
--
-- One column, set when the run is made and never changed: is_trial. The trigger below is the second layer behind the
-- service (`payroll::trial`), which answers each case with its own 409 first:
--   * is_trial never changes after the insert;
--   * a trial run never has a status past CALCULATED, an approval request or a sending time; payments need a tracked
--     run (0056 CHECK: tracked only when LOCKED), so a trial run is never paid either;
--   * a trial run is inserted only while no run of the same legal entity was ever locked. The service also refuses to
--     calculate a trial run once one was (409); the database does not, because the month check and the input check of
--     a sending calculate every open run of a month inside a rolled-back transaction, and an error there would be a 500.
--   * no run is locked while a trial run of its legal entity exists (q821-2, decided by claude-orch): HR deletes the
--     trial run first, so a forgotten one never keeps a loan installment, a penalty or a custody charge from the live
--     months (the service answers 409 `run` TRIAL_RUN_EXISTS);
--   * the race of a trial insert with a lock at the same moment is left open (neither sees the other's uncommitted
--     row): the trial run stays a trial run (never sent, never paid) and can only be deleted.
-- The month order of T-0244 S5 (0101: PREVIOUS_UNCLOSED, EARLIER_THAN_LATEST) is applied by the service
-- (`payroll::month_order`), which never counts a trial run. The skip trigger of 0101 still counts a later trial run
-- as a later run (a skip waits until it is deleted).
--
-- Works with the code of the release before it: one defaulted column (no table rewrite), no row changed, the old code
-- never names it and never inserts a trial run. The table keeps RLS + FORCE and its tenant_isolation policy (0020).
--
-- Written by claude-backend (card T-0244 S9; 0104 reserved by claude-orch: 0101 = S5, 0102 = S4, 0103 = S8 follow-ups,
-- open PRs); claude-db sign-off pending.

ALTER TABLE payroll_runs
    ADD COLUMN is_trial boolean NOT NULL DEFAULT false;
COMMENT ON COLUMN payroll_runs.is_trial IS
    'A trial run (T-0244 S9): calculated and exported, never sent, approved, locked or paid; deletable; only before '
    'the legal entity''s first locked run. Set at insert, never changed.';

-- Only the api makes runs with this flag; the worker and the demo seed make live runs only.
GRANT INSERT (is_trial) ON payroll_runs TO app_user;

CREATE FUNCTION payroll_runs_check_trial() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF TG_OP = 'UPDATE' AND NEW.is_trial IS DISTINCT FROM OLD.is_trial THEN
        RAISE EXCEPTION 'a payroll run never becomes a trial run or stops being one' USING ERRCODE = '23514';
    END IF;
    IF NOT NEW.is_trial THEN
        IF TG_OP = 'UPDATE' AND NEW.status = 'LOCKED' AND OLD.status IS DISTINCT FROM 'LOCKED'
           AND EXISTS (SELECT 1 FROM payroll_runs t
                        WHERE t.tenant_id = NEW.tenant_id AND t.legal_entity_id = NEW.legal_entity_id AND t.is_trial) THEN
            RAISE EXCEPTION 'no payroll run is locked while a trial run of its legal entity exists'
                USING ERRCODE = '23514';
        END IF;
        RETURN NEW;
    END IF;
    IF NEW.status NOT IN ('DRAFT', 'CALCULATED')
       OR NEW.approval_request_id IS NOT NULL
       OR NEW.reviewed_at IS NOT NULL
       OR NEW.approved_at IS NOT NULL
       OR NEW.locked_at IS NOT NULL THEN
        RAISE EXCEPTION 'a trial payroll run is never sent, approved or locked' USING ERRCODE = '23514';
    END IF;
    IF TG_OP = 'INSERT'
       AND EXISTS (SELECT 1 FROM payroll_runs r
                    WHERE r.tenant_id = NEW.tenant_id AND r.legal_entity_id = NEW.legal_entity_id
                      AND (r.status = 'LOCKED' OR r.reopen_count > 0)) THEN
        RAISE EXCEPTION 'a trial payroll run is made only before the first locked run of its legal entity'
            USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION payroll_runs_check_trial() FROM PUBLIC;
CREATE TRIGGER payroll_runs_check_trial BEFORE INSERT OR UPDATE ON payroll_runs
    FOR EACH ROW EXECUTE FUNCTION payroll_runs_check_trial();

-- The export right covers the run summary PDF too (catalog description; `payroll::PERMISSIONS` says the same).
UPDATE permissions
SET description = 'Export the files of a payroll run: the bank transfer (WPS) file and the run summary PDF'
WHERE code = 'payroll.run.export';
