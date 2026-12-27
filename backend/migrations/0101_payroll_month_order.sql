-- 0101 — T-0244 slice 5: months close in order. A payroll run can be SKIPPED (the company pays no salary run for that
-- month) and taken back (SKIPPED -> DRAFT); a new run waits until every earlier run of its legal entity is LOCKED or
-- SKIPPED (the service answers 409 `month` PREVIOUS_UNCLOSED; no row of this file is needed for that).
--
--   payroll_runs + `skipped_at` (set by the trigger) and `skip_reason` (10-300 characters, under RLS, never logged):
--                both set exactly while the run is SKIPPED (CHECK `payroll_runs_skipped`).
--   status SKIPPED: only from DRAFT or CALCULATED, only for a run that was never sent for approval (the three facts
--                of 0058), that has no entry and no payslip (the service frees what a calculation held and deletes its
--                payslips first), and only while the legal entity has no run of a later month. A SKIPPED run never
--                changes, except back to DRAFT, again only while no later run exists. Nothing else leads to or from
--                SKIPPED.
--
-- The state machine of 0020 / 0032 / 0037 (and whatever later migration replaces its function body) is NOT rewritten
-- here: its trigger now fires only for rows that are not SKIPPED before or after (a WHEN clause), and a second trigger
-- with its own function judges every move to, from or inside SKIPPED. So a later CREATE OR REPLACE of
-- `payroll_runs_check_status()` keeps this slice intact; recreating the TRIGGER itself must keep the WHEN clause.
-- The delete rule of 0058 is unchanged: a SKIPPED run is not deleted (take it back to DRAFT first).
--
-- Expand only: one constraint widened, two nullable columns, one trigger narrowed, one trigger added. The release
-- before this one never writes SKIPPED, so it keeps working.
--
-- Written by claude-backend (card T-0244 S5; 0101 given by claude-orch, 0097-0100 are open PRs), claude-db sign-off
-- pending.

ALTER TABLE payroll_runs DROP CONSTRAINT payroll_runs_status_check;
ALTER TABLE payroll_runs
    ADD CONSTRAINT payroll_runs_status_check
        CHECK (status IN ('DRAFT', 'CALCULATED', 'REVIEWED', 'APPROVED', 'LOCKED', 'SKIPPED')),
    ADD COLUMN skipped_at  timestamptz,
    ADD COLUMN skip_reason text CHECK (char_length(skip_reason) BETWEEN 10 AND 300),
    ADD CONSTRAINT payroll_runs_skipped CHECK (
        (status = 'SKIPPED') = (skipped_at IS NOT NULL)
        AND (skipped_at IS NULL) = (skip_reason IS NULL));
COMMENT ON COLUMN payroll_runs.skipped_at IS
    'When the month was skipped (status SKIPPED); NULL otherwise. Written by the trigger (T-0244 S5).';
COMMENT ON COLUMN payroll_runs.skip_reason IS
    'Why the month was skipped, 10-300 characters, while SKIPPED. Stays under RLS, never logged (T-0244 S5).';

-- The API skips and takes back; no job does.
GRANT UPDATE (skipped_at, skip_reason) ON payroll_runs TO app_user;

CREATE FUNCTION payroll_runs_check_skip() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF OLD.status = 'SKIPPED' AND NEW.status = 'SKIPPED' THEN
        IF (to_jsonb(NEW) - 'updated_at') IS DISTINCT FROM (to_jsonb(OLD) - 'updated_at') THEN
            RAISE EXCEPTION 'a skipped payroll run cannot change' USING ERRCODE = '23514';
        END IF;
        RETURN NEW;
    END IF;
    IF NOT ((OLD.status IN ('DRAFT', 'CALCULATED') AND NEW.status = 'SKIPPED')
            OR (OLD.status = 'SKIPPED' AND NEW.status = 'DRAFT')) THEN
        RAISE EXCEPTION 'payroll run status cannot move from % to %', OLD.status, NEW.status
            USING ERRCODE = '23514';
    END IF;
    IF (NEW.legal_entity_id, NEW.period_start, NEW.period_end)
       IS DISTINCT FROM (OLD.legal_entity_id, OLD.period_start, OLD.period_end) THEN
        RAISE EXCEPTION 'a payroll run keeps its legal entity and month' USING ERRCODE = '23514';
    END IF;
    IF EXISTS (SELECT 1 FROM payroll_runs later
                WHERE later.tenant_id = OLD.tenant_id AND later.legal_entity_id = OLD.legal_entity_id
                  AND later.period_start > OLD.period_start) THEN
        RAISE EXCEPTION 'a payroll month with a later run cannot be skipped or taken back' USING ERRCODE = '23514';
    END IF;
    IF NEW.status = 'SKIPPED' THEN
        IF OLD.reviewed_at IS NOT NULL
           OR OLD.approval_request_id IS NOT NULL
           OR NEW.approval_request_id IS NOT NULL
           OR EXISTS (SELECT 1 FROM approval_requests a
                       WHERE a.tenant_id = OLD.tenant_id AND a.entity_ref = OLD.id) THEN
            RAISE EXCEPTION 'a payroll run that was sent for approval is never skipped' USING ERRCODE = '23514';
        END IF;
        IF EXISTS (SELECT 1 FROM payroll_run_entries e WHERE e.tenant_id = OLD.tenant_id AND e.run_id = OLD.id)
           OR EXISTS (SELECT 1 FROM payroll_payslips p WHERE p.tenant_id = OLD.tenant_id AND p.run_id = OLD.id) THEN
            RAISE EXCEPTION 'a payroll run with entries or payslips cannot be skipped' USING ERRCODE = '23514';
        END IF;
        NEW.skipped_at := now();
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION payroll_runs_check_skip() FROM PUBLIC;

DROP TRIGGER payroll_runs_check_status ON payroll_runs;
CREATE TRIGGER payroll_runs_check_status BEFORE UPDATE ON payroll_runs
    FOR EACH ROW WHEN (OLD.status <> 'SKIPPED' AND NEW.status <> 'SKIPPED')
    EXECUTE FUNCTION payroll_runs_check_status();
CREATE TRIGGER payroll_runs_check_skip BEFORE UPDATE ON payroll_runs
    FOR EACH ROW WHEN (OLD.status = 'SKIPPED' OR NEW.status = 'SKIPPED')
    EXECUTE FUNCTION payroll_runs_check_skip();
