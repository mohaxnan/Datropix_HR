-- 0064 — T-0207 slice 2: overtime asked for and approved, before or after it is worked.
--
-- (1) time_overtime_requests       an employee asks for the overtime minutes of one day; approval through approval_requests.
--                                  It pays nothing: the sheet offers HR the smaller of the approved and the worked minutes.
--                                  HR (or the employee, before the day) takes an approved one back.
-- (2) time_sheet_days              + overtime_requested_minutes: the minutes that were approved for a confirmed day, so that
--                                  a later approval or withdrawal can be told from it. NULL = none.
-- (3) time_sheet_differences       + cause OVERTIME_REQUEST: approved or taken back after the sheet was confirmed.
-- (4) time_sheet_decisions         the reason rule of 0039 knows the offer of an approved request.
--
-- Works with the code of the release before it: one new table, one nullable column, one more allowed cause; no row is
-- written. Reasons are free text under RLS: never logged, never in a notice or an audit row. No new permission.
--
-- Written by claude-backend (card T-0207; 0064 given by claude-orch, 0060 to 0063 belong to other cards), claude-db sign-off.

-- (1) -------------------------------------------------------------------------------------------

CREATE TABLE time_overtime_requests (
    id                          uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                   uuid        NOT NULL REFERENCES tenants (id),
    employee_id                 uuid        NOT NULL,
    -- The day of the schedule the work belongs to (a night shift ends on the next day).
    work_date                   date        NOT NULL,
    minutes                     integer     NOT NULL CHECK (minutes BETWEEN 1 AND 1440),
    -- What the approver was told: the overtime attendance had counted when it was asked for; NULL = the day was not over.
    worked_minutes              integer     CHECK (worked_minutes BETWEEN 0 AND 1440),
    reason                      text        NOT NULL CHECK (char_length(reason) BETWEEN 1 AND 500),
    status                      text        NOT NULL DEFAULT 'PENDING'
                                            CHECK (status IN ('PENDING', 'APPROVED', 'REJECTED', 'CANCELLED', 'WITHDRAWN')),
    approval_request_id         uuid,
    requested_by_membership_id  uuid,
    decided_at                  timestamptz,
    -- An APPROVED request taken back: who, when and why.
    withdrawn_at                timestamptz,
    withdrawn_by_membership_id  uuid,
    withdraw_reason             text        CHECK (char_length(withdraw_reason) BETWEEN 3 AND 300),
    created_at                  timestamptz NOT NULL DEFAULT now(),
    updated_at                  timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CHECK ((status = 'PENDING') = (decided_at IS NULL)),
    CHECK ((status = 'WITHDRAWN') = (withdrawn_at IS NOT NULL)),
    CHECK ((withdrawn_at IS NULL) = (withdrawn_by_membership_id IS NULL)),
    CHECK ((withdrawn_at IS NULL) = (withdraw_reason IS NULL)),
    CONSTRAINT time_overtime_requests_employee_fk FOREIGN KEY (tenant_id, employee_id)
        REFERENCES employees (tenant_id, id),
    CONSTRAINT time_overtime_requests_approval_fk FOREIGN KEY (tenant_id, approval_request_id)
        REFERENCES approval_requests (tenant_id, id),
    CONSTRAINT time_overtime_requests_requested_by_fk FOREIGN KEY (tenant_id, requested_by_membership_id)
        REFERENCES user_memberships (tenant_id, id),
    CONSTRAINT time_overtime_requests_withdrawn_by_fk FOREIGN KEY (tenant_id, withdrawn_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
CREATE UNIQUE INDEX time_overtime_requests_approval ON time_overtime_requests (tenant_id, approval_request_id)
    WHERE approval_request_id IS NOT NULL;
CREATE INDEX time_overtime_requests_employee ON time_overtime_requests (tenant_id, employee_id, work_date);
-- One answer a day: two approved requests for one day could offer the same worked hour twice.
CREATE UNIQUE INDEX time_overtime_requests_one_a_day ON time_overtime_requests (tenant_id, employee_id, work_date)
    WHERE status IN ('PENDING', 'APPROVED');
CREATE TRIGGER time_overtime_requests_updated_at BEFORE UPDATE ON time_overtime_requests
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE time_overtime_requests IS
    'Tenant-owned. Overtime asked for on one day; approval through approval_requests, taken back once (T-0207).';

-- A decision is made once; after it only APPROVED → WITHDRAWN is possible, once.
CREATE FUNCTION time_overtime_requests_check_status() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF NEW.status IS DISTINCT FROM OLD.status
       AND NOT (OLD.status = 'PENDING' AND NEW.status IN ('APPROVED', 'REJECTED', 'CANCELLED'))
       AND NOT (OLD.status = 'APPROVED' AND NEW.status = 'WITHDRAWN') THEN
        RAISE EXCEPTION 'overtime request status cannot move from % to %', OLD.status, NEW.status USING ERRCODE = '23514';
    END IF;
    IF OLD.status = 'WITHDRAWN'
       AND (NEW.withdrawn_at, NEW.withdrawn_by_membership_id, NEW.withdraw_reason)
           IS DISTINCT FROM (OLD.withdrawn_at, OLD.withdrawn_by_membership_id, OLD.withdraw_reason) THEN
        RAISE EXCEPTION 'an overtime request is taken back only once' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION time_overtime_requests_check_status() FROM PUBLIC;
CREATE TRIGGER time_overtime_requests_check_status BEFORE UPDATE ON time_overtime_requests
    FOR EACH ROW EXECUTE FUNCTION time_overtime_requests_check_status();

ALTER TABLE time_overtime_requests ENABLE ROW LEVEL SECURITY;
ALTER TABLE time_overtime_requests FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON time_overtime_requests
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- The api and the worker (which applies the decision) get the same rights; nobody deletes a request, and what was asked
-- for (day, minutes, reason) never changes.
GRANT SELECT ON time_overtime_requests TO app_user, app_worker;
GRANT INSERT (tenant_id, employee_id, work_date, minutes, worked_minutes, reason, approval_request_id,
              requested_by_membership_id)
    ON time_overtime_requests TO app_user, app_worker;
GRANT UPDATE (status, approval_request_id, decided_at, withdrawn_at, withdrawn_by_membership_id, withdraw_reason)
    ON time_overtime_requests TO app_user, app_worker;

-- (2) -------------------------------------------------------------------------------------------

ALTER TABLE time_sheet_days
    ADD COLUMN overtime_requested_minutes integer CHECK (overtime_requested_minutes BETWEEN 1 AND 1440);
COMMENT ON COLUMN time_sheet_days.overtime_requested_minutes IS
    'Overtime minutes that were approved for the day when the sheet was confirmed (T-0207); NULL = none.';
GRANT INSERT (overtime_requested_minutes) ON time_sheet_days TO app_user, app_worker;

-- (3) -------------------------------------------------------------------------------------------

ALTER TABLE time_sheet_differences
    DROP CONSTRAINT time_sheet_differences_cause_check,
    ADD CONSTRAINT time_sheet_differences_cause_check CHECK (cause IN ('PUNCH', 'CORRECTION', 'LEAVE', 'HOLIDAY',
        'AFTER_CLOSE', 'EXCLUSION', 'EMPLOYMENT', 'SHORT_ABSENCE', 'OVERTIME_REQUEST'));

-- (4) -------------------------------------------------------------------------------------------

-- Accepting other overtime than offered needs a reason. Without a request the offer is all of it, as before; with an
-- approved one (the decision's facts keep its minutes as `requested`) it is the smaller of the two. Every stored row
-- has no `requested`, so it meets the new rule as it met the old one.
ALTER TABLE time_sheet_decisions
    DROP CONSTRAINT time_sheet_decisions_check5,
    ADD CONSTRAINT time_sheet_decisions_other_minutes_explained CHECK (
        reason IS NOT NULL OR accepted_minutes IS NULL
        OR accepted_minutes = CASE WHEN facts ? 'requested'
                                   THEN LEAST(computed_minutes, (facts ->> 'requested')::integer)
                                   ELSE computed_minutes END);
