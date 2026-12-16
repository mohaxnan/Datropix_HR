-- 0048 — T-0221: HR takes back an approved leave.
--
-- Works with the code of the release before it: three new nullable columns and one more allowed change of status; no row
-- is written. The reason is free text: under RLS, never logged, never in a notice or an audit row.
--
-- Written by claude-backend (card T-0221; 0048 given by claude-orch, the paused custody work T-0154 B2 takes the next free
-- number), claude-db sign-off.

-- Who took an APPROVED leave back, when and why. All three or none: a request cancelled or rejected before its approval
-- has none of them, as today.
ALTER TABLE leave_requests
    ADD COLUMN cancelled_at                timestamptz,
    ADD COLUMN cancelled_by_membership_id  uuid,
    ADD COLUMN cancel_reason               text CHECK (char_length(cancel_reason) BETWEEN 10 AND 300),
    ADD CONSTRAINT leave_requests_cancelled_by_fk FOREIGN KEY (tenant_id, cancelled_by_membership_id)
        REFERENCES user_memberships (tenant_id, id),
    ADD CONSTRAINT leave_requests_cancelled CHECK (
        (cancelled_at IS NULL) = (cancelled_by_membership_id IS NULL)
        AND (cancelled_at IS NULL) = (cancel_reason IS NULL)
        AND (cancelled_at IS NULL OR status = 'CANCELLED'));
GRANT UPDATE (cancelled_at, cancelled_by_membership_id, cancel_reason) ON leave_requests TO app_user, app_worker;

-- 0017 let a decided request never move again. Now one more step is allowed: APPROVED → CANCELLED, with who and why.
-- A leave is taken back once, and what was written then never changes.
CREATE OR REPLACE FUNCTION leave_requests_check_status() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
DECLARE
    taken_back CONSTANT boolean := OLD.status = 'APPROVED' AND NEW.status = 'CANCELLED' AND NEW.cancelled_at IS NOT NULL;
BEGIN
    IF OLD.status <> 'PENDING' AND NEW.status IS DISTINCT FROM OLD.status AND NOT taken_back THEN
        RAISE EXCEPTION 'leave request status cannot move from %', OLD.status USING ERRCODE = '23514';
    END IF;
    IF (NEW.cancelled_at, NEW.cancelled_by_membership_id, NEW.cancel_reason)
       IS DISTINCT FROM (OLD.cancelled_at, OLD.cancelled_by_membership_id, OLD.cancel_reason) AND NOT taken_back THEN
        RAISE EXCEPTION 'only an approved leave is taken back, and only once' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION leave_requests_check_status() FROM PUBLIC;
