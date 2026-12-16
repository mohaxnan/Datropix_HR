-- 0050 — T-0208: papers on requests (slice 1: file fields of the company's own request forms; slice 2: the paper on a
-- leave request).
--
-- (1) A file can be sent before its record exists. Until then it is UNSENT: `owner_type = 'unsent'`, `owner_id` = an id
--     the screen chose for one field of one open form, and only the person who sent it sees it. When the request is sent,
--     the file moves to the request in the same transaction. The trigger of 0040 allows exactly this one move, once, for
--     a file whose bytes arrived and that was not found harmful. An unsent file that nobody sent is removed by the files
--     job after 24 hours.
-- (2) leave_types.paper_after_days: a paper is required when a request counts MORE days than this (0 = always, NULL =
--     never, as today). Part of the type's version like every other rule, so it is never updated in place. Used by slice 2.
-- (3) Permission `leave.paper.open`: open the paper of a leave request. Apart from `leave.request.read`, which a manager
--     has too: he sees that a paper is there, not its name or content. Used by slice 2.
-- No table, no row of a company is written. Works with the code of the release before it.
--
-- Written by claude-backend (card T-0208; 0050 given by claude-orch), claude-db sign-off.

CREATE OR REPLACE FUNCTION files_check_change() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
DECLARE
    sent_with_record CONSTANT boolean := OLD.owner_type = 'unsent' AND NEW.owner_type <> 'unsent'
        AND NEW.status = OLD.status AND OLD.status IN ('QUARANTINED', 'CLEAN');
BEGIN
    IF NEW.status IS DISTINCT FROM OLD.status AND NOT (
           (OLD.status = 'AWAITING_UPLOAD' AND NEW.status IN ('QUARANTINED', 'REMOVED'))
        OR (OLD.status = 'QUARANTINED' AND NEW.status IN ('CLEAN', 'INFECTED', 'SCAN_FAILED', 'REMOVED'))
        OR (OLD.status = 'SCAN_FAILED' AND NEW.status IN ('QUARANTINED', 'REMOVED'))
        OR (OLD.status IN ('CLEAN', 'INFECTED') AND NEW.status = 'REMOVED')) THEN
        RAISE EXCEPTION 'file status cannot move from % to %', OLD.status, NEW.status USING ERRCODE = '23514';
    END IF;
    IF (NEW.file_name, NEW.content_type, NEW.size_bytes, NEW.sha256, NEW.uploaded_by_membership_id, NEW.created_at)
       IS DISTINCT FROM (OLD.file_name, OLD.content_type, OLD.size_bytes, OLD.sha256, OLD.uploaded_by_membership_id,
        OLD.created_at) THEN
        RAISE EXCEPTION 'what was declared for a file cannot change' USING ERRCODE = '23514';
    END IF;
    IF (NEW.owner_type, NEW.owner_id) IS DISTINCT FROM (OLD.owner_type, OLD.owner_id) AND NOT sent_with_record THEN
        RAISE EXCEPTION 'a file stays with its record' USING ERRCODE = '23514';
    END IF;
    IF OLD.purge_started_at IS NOT NULL AND NEW.purge_started_at IS DISTINCT FROM OLD.purge_started_at THEN
        RAISE EXCEPTION 'a started purge cannot be changed' USING ERRCODE = '23514';
    END IF;
    -- `retain_until` is the last day the bytes are kept (Saudi calendar day).
    IF OLD.purge_started_at IS NULL AND NEW.purge_started_at IS NOT NULL
       AND NEW.retain_until IS NOT NULL AND (now() AT TIME ZONE 'Asia/Riyadh')::date <= NEW.retain_until THEN
        RAISE EXCEPTION 'the file is still inside its retention period' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION files_check_change() FROM PUBLIC;

-- Only the API sends a request; the worker never moves a file.
GRANT UPDATE (owner_type, owner_id) ON files TO app_user;

ALTER TABLE leave_types
    ADD COLUMN paper_after_days integer CHECK (paper_after_days BETWEEN 0 AND 366);
COMMENT ON COLUMN leave_types.paper_after_days IS
    'A paper is required when a request counts more days than this; 0 = always, NULL = never (T-0208).';
GRANT INSERT (paper_after_days) ON leave_types TO app_user, app_worker;

-- Permission catalog (global, no runtime grant).
INSERT INTO permissions (code, module, description)
VALUES ('leave.paper.open', 'leave', 'Open the paper of a leave request of people in scope')
ON CONFLICT (code) DO NOTHING;
