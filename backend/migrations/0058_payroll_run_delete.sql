-- 0058 — T-0226: a payroll run that was never sent for approval can be deleted (wrong legal entity or month).
--
-- Works with the code of the release before it: one more privilege and one trigger; no table, no column, no row changes.
-- 0020 gave nobody DELETE on payroll_runs ("Runs are never deleted"). That stays true for every run that was ever sent.
--
-- Written by claude-backend (card T-0226; 0058 given by claude-orch, 0059 before the merge), claude-db sign-off
-- 2026-12-17 (SQL hash 7c21fe27627572d8).

-- A run that was ever sent for approval stays, also when it came back. Three facts say so and none is ever taken back:
-- reviewed_at and approval_request_id are written when it is sent, and the approval request itself cannot be deleted.
-- The request is looked up too, because a role that may UPDATE payroll_runs could clear the two columns.
CREATE FUNCTION payroll_runs_check_delete() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF OLD.status NOT IN ('DRAFT', 'CALCULATED')
       OR OLD.reviewed_at IS NOT NULL
       OR OLD.approval_request_id IS NOT NULL
       OR EXISTS (SELECT 1 FROM approval_requests a
                   WHERE a.tenant_id = OLD.tenant_id AND a.entity_ref = OLD.id) THEN
        RAISE EXCEPTION 'a payroll run that was sent for approval is never deleted' USING ERRCODE = '23514';
    END IF;
    RETURN OLD;
END
$fn$;
REVOKE ALL ON FUNCTION payroll_runs_check_delete() FROM PUBLIC;
CREATE TRIGGER payroll_runs_check_delete BEFORE DELETE ON payroll_runs
    FOR EACH ROW EXECUTE FUNCTION payroll_runs_check_delete();

-- The API only: no job deletes a run.
GRANT DELETE ON payroll_runs TO app_user;
