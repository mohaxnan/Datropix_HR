-- 0184 — T-0153: an approved leave is changed through its own approval: cancelled, ended early, extended, or its return confirmed.
--
-- leave_changes (new): one row = one request to change an approved leave. Until it is approved the leave stays as it was. At most one
--     waits per leave. Its status moves once, from PENDING, with the days that were applied; its approval request is set once, when it
--     is sent; nothing else of it ever changes.
--
-- leave_requests:
--   returned_on          the first day back at work, once it was confirmed; NULL = not confirmed (every leave before this file).
--   history_of_leave_id  this row is the version of that leave before its dates changed: CANCELLED from the moment of the change, never
--                        listed. The leave keeps its id and always has its final dates; whoever asks what was in force at an earlier
--                        time (a confirmed attendance sheet, a locked pay run, the sick year) reads `decided_at` and `cancelled_at` of both
--                        rows, as it already does for a leave that was taken back.
--   The last day of a decided leave moves only in the statement after such a row was written (trigger): no version is ever lost.
--
-- No existing row is read or written. Expand only: the release before runs on it, it never writes the new columns and reads a kept version
-- as a cancelled leave. Rollback: drop the table, the two columns and restore the trigger function of 0048; lost is who asked for which
-- change and the days of return. The kept versions stay as cancelled leaves, so pay and attendance do not change.
--
-- Written by claude-backend (card T-0153; 0184 given by claude-orch); the claude-db sign-off and the hash are in AREA.md.

ALTER TABLE leave_requests
    ADD COLUMN returned_on         date,
    ADD COLUMN history_of_leave_id uuid,
    ADD CONSTRAINT leave_requests_returned_after_end CHECK (returned_on IS NULL OR returned_on > end_date),
    ADD CONSTRAINT leave_requests_history_is_closed CHECK (
        history_of_leave_id IS NULL
        OR (status = 'CANCELLED' AND decided_at IS NOT NULL AND cancelled_at IS NOT NULL
            AND approval_request_id IS NULL AND history_of_leave_id <> id)),
    ADD CONSTRAINT leave_requests_history_of_fk FOREIGN KEY (tenant_id, history_of_leave_id)
        REFERENCES leave_requests (tenant_id, id);
CREATE INDEX leave_requests_history_of ON leave_requests (tenant_id, history_of_leave_id)
    WHERE history_of_leave_id IS NOT NULL;
COMMENT ON COLUMN leave_requests.returned_on IS
    'The first day back at work, once it was confirmed (T-0153).';
COMMENT ON COLUMN leave_requests.history_of_leave_id IS
    'This row is an earlier version of that leave, closed when its dates changed; never listed (T-0153).';
GRANT INSERT (history_of_leave_id, cancelled_at, cancelled_by_membership_id, cancel_reason) ON leave_requests TO app_user, app_worker;
GRANT UPDATE (end_date, returned_on) ON leave_requests TO app_user, app_worker;

-- 0048 with two rules more: the last day moves only beside its kept version, and a confirmed return stays.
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
    IF NEW.end_date IS DISTINCT FROM OLD.end_date
       AND NOT (OLD.status = 'APPROVED' AND NEW.status = 'APPROVED' AND EXISTS (
            SELECT 1 FROM leave_requests AS kept
            WHERE kept.tenant_id = OLD.tenant_id AND kept.history_of_leave_id = OLD.id
              AND kept.employee_id = OLD.employee_id AND kept.start_date = OLD.start_date AND kept.end_date = OLD.end_date
              AND kept.decided_at = OLD.decided_at AND kept.cancelled_at = NEW.decided_at)) THEN
        RAISE EXCEPTION 'the last day of a leave moves only when its earlier version was kept' USING ERRCODE = '23514';
    END IF;
    IF NEW.returned_on IS DISTINCT FROM OLD.returned_on
       AND (OLD.returned_on IS NOT NULL OR NEW.status <> 'APPROVED') THEN
        RAISE EXCEPTION 'the return from an approved leave is confirmed once' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION leave_requests_check_status() FROM PUBLIC;

CREATE TABLE leave_changes (
    id                          uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                   uuid        NOT NULL REFERENCES tenants (id),
    leave_request_id            uuid        NOT NULL,
    employee_id                 uuid        NOT NULL,
    kind                        text        NOT NULL CHECK (kind IN ('CANCEL', 'EARLY_RETURN', 'EXTEND', 'CONFIRM_RETURN')),
    status                      text        NOT NULL DEFAULT 'PENDING'
                                            CHECK (status IN ('PENDING', 'APPROVED', 'REJECTED', 'CANCELLED')),
    -- The last day of the leave when the change was sent, and with it (NULL for CANCEL).
    end_date_before             date        NOT NULL,
    end_date_after              date,
    -- The first day back at work.
    return_date                 date,
    -- Hundredths of a day that the leave grows, below zero = shrinks. A waiting extension holds them in the balance.
    days_change_x100            integer     NOT NULL CHECK (days_change_x100 >= -36600 AND days_change_x100 <= 36600),
    -- Free text: stays under RLS, never logged, published or audited.
    reason                      text        CHECK (char_length(reason) >= 10 AND char_length(reason) <= 300),
    -- The first punch after the leave sent it, not a person.
    opened_by_punch             boolean     NOT NULL DEFAULT false,
    -- NULL only inside the transaction that sends it: the request in the chain names this row, so the row is written first.
    approval_request_id         uuid,
    requested_by_membership_id  uuid        NOT NULL,
    decided_at                  timestamptz,
    created_at                  timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT leave_changes_decided CHECK ((status = 'PENDING') = (decided_at IS NULL)),
    CONSTRAINT leave_changes_decided_in_chain CHECK (status = 'PENDING' OR approval_request_id IS NOT NULL),
    CONSTRAINT leave_changes_shape CHECK (CASE kind
        WHEN 'CANCEL' THEN end_date_after IS NULL AND return_date IS NULL AND days_change_x100 < 0 AND reason IS NOT NULL
        WHEN 'EARLY_RETURN' THEN end_date_after IS NOT NULL AND return_date IS NOT NULL AND end_date_after < end_date_before
                                 AND return_date = end_date_after + 1 AND days_change_x100 <= 0
        WHEN 'EXTEND' THEN end_date_after IS NOT NULL AND return_date IS NULL AND end_date_after > end_date_before
                           AND days_change_x100 >= 0
        ELSE end_date_after IS NOT NULL AND return_date IS NOT NULL AND end_date_after = end_date_before
             AND return_date > end_date_before AND days_change_x100 = 0 END),
    CONSTRAINT leave_changes_by_punch CHECK (NOT opened_by_punch OR kind = 'CONFIRM_RETURN'),
    CONSTRAINT leave_changes_leave_fk FOREIGN KEY (tenant_id, leave_request_id) REFERENCES leave_requests (tenant_id, id),
    CONSTRAINT leave_changes_employee_fk FOREIGN KEY (tenant_id, employee_id) REFERENCES employees (tenant_id, id),
    CONSTRAINT leave_changes_approval_fk FOREIGN KEY (tenant_id, approval_request_id)
        REFERENCES approval_requests (tenant_id, id),
    CONSTRAINT leave_changes_requested_by_fk FOREIGN KEY (tenant_id, requested_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
CREATE UNIQUE INDEX leave_changes_one_open ON leave_changes (tenant_id, leave_request_id) WHERE status = 'PENDING';
CREATE INDEX leave_changes_leave ON leave_changes (tenant_id, leave_request_id, created_at);
CREATE INDEX leave_changes_employee ON leave_changes (tenant_id, employee_id, created_at);
CREATE INDEX leave_changes_newest ON leave_changes (tenant_id, created_at, id);
CREATE INDEX leave_changes_approval ON leave_changes (tenant_id, approval_request_id);
COMMENT ON TABLE leave_changes IS
    'Tenant-owned. Requests to cancel, shorten or extend an approved leave, or to confirm the return from it (T-0153).';

CREATE FUNCTION leave_changes_decided_once() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    RAISE EXCEPTION 'a decided change of a leave never changes again, and a change keeps its approval request' USING ERRCODE = '23514';
END
$fn$;
REVOKE ALL ON FUNCTION leave_changes_decided_once() FROM PUBLIC;
CREATE TRIGGER leave_changes_decided_once BEFORE UPDATE ON leave_changes
    FOR EACH ROW WHEN (OLD.status <> 'PENDING'
                       OR (OLD.approval_request_id IS NOT NULL AND NEW.approval_request_id IS DISTINCT FROM OLD.approval_request_id))
    EXECUTE FUNCTION leave_changes_decided_once();

ALTER TABLE leave_changes ENABLE ROW LEVEL SECURITY;
ALTER TABLE leave_changes FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON leave_changes
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
-- The worker opens the confirmation of a first punch and applies the decisions.
GRANT SELECT ON leave_changes TO app_user, app_worker;
-- No `id`: it comes from the database (SQL-8).
GRANT INSERT (tenant_id, leave_request_id, employee_id, kind, end_date_before, end_date_after, return_date, days_change_x100,
              reason, opened_by_punch, approval_request_id, requested_by_membership_id)
    ON leave_changes TO app_user, app_worker;
-- The days are counted again when the change is applied: the row keeps what was applied.
GRANT UPDATE (approval_request_id, status, decided_at, days_change_x100) ON leave_changes TO app_user, app_worker;
