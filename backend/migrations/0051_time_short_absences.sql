-- 0051 — T-0207 slice 1: a short absence inside a work day, asked for and approved.
--
-- (1) time_short_absences          an employee asks to be away for some hours of one day; approval through
--                                  approval_requests. Approved = the sheet does not count those hours as late, early leave
--                                  or short hours. HR (or the employee, before it begins) takes an approved one back.
-- (2) time_sheet_days              + excused_minutes: the minutes of a confirmed day that an approved absence covers.
-- (3) time_sheet_differences       + cause SHORT_ABSENCE: approved or taken back after the sheet was confirmed.
--
-- Works with the code of the release before it: one new table, one column with a default, one more allowed cause; no row is
-- written. Reasons are free text under RLS: never logged, never in a notice or an audit row. No new permission.
--
-- Written by claude-backend (card T-0207; 0051 given by claude-orch), claude-db sign-off.

-- (1) -------------------------------------------------------------------------------------------

CREATE TABLE time_short_absences (
    id                          uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                   uuid        NOT NULL REFERENCES tenants (id),
    employee_id                 uuid        NOT NULL,
    -- The day of the schedule the hours belong to (a night shift ends on the next day).
    work_date                   date        NOT NULL,
    starts_at                   timestamptz NOT NULL,
    ends_at                     timestamptz NOT NULL,
    -- The scheduled minutes it covers, as counted when it was asked.
    minutes                     integer     NOT NULL CHECK (minutes BETWEEN 1 AND 1440),
    -- What the approver was told: the minutes asked for in the month with this request, and the company's limit that day.
    month_minutes               integer     NOT NULL CHECK (month_minutes BETWEEN 1 AND 44640),
    limit_minutes               integer     CHECK (limit_minutes BETWEEN 1 AND 44640),
    reason                      text        NOT NULL CHECK (char_length(reason) BETWEEN 1 AND 500),
    status                      text        NOT NULL DEFAULT 'PENDING'
                                            CHECK (status IN ('PENDING', 'APPROVED', 'REJECTED', 'CANCELLED', 'WITHDRAWN')),
    approval_request_id         uuid,
    requested_by_membership_id  uuid,
    decided_at                  timestamptz,
    -- An APPROVED absence taken back: who, when and why.
    withdrawn_at                timestamptz,
    withdrawn_by_membership_id  uuid,
    withdraw_reason             text        CHECK (char_length(withdraw_reason) BETWEEN 3 AND 300),
    created_at                  timestamptz NOT NULL DEFAULT now(),
    updated_at                  timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CHECK (ends_at > starts_at),
    CHECK (month_minutes >= minutes),
    CHECK ((status = 'PENDING') = (decided_at IS NULL)),
    CHECK ((status = 'WITHDRAWN') = (withdrawn_at IS NOT NULL)),
    CHECK ((withdrawn_at IS NULL) = (withdrawn_by_membership_id IS NULL)),
    CHECK ((withdrawn_at IS NULL) = (withdraw_reason IS NULL)),
    CONSTRAINT time_short_absences_employee_fk FOREIGN KEY (tenant_id, employee_id) REFERENCES employees (tenant_id, id),
    CONSTRAINT time_short_absences_approval_fk FOREIGN KEY (tenant_id, approval_request_id)
        REFERENCES approval_requests (tenant_id, id),
    CONSTRAINT time_short_absences_requested_by_fk FOREIGN KEY (tenant_id, requested_by_membership_id)
        REFERENCES user_memberships (tenant_id, id),
    CONSTRAINT time_short_absences_withdrawn_by_fk FOREIGN KEY (tenant_id, withdrawn_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
CREATE UNIQUE INDEX time_short_absences_approval ON time_short_absences (tenant_id, approval_request_id)
    WHERE approval_request_id IS NOT NULL;
CREATE INDEX time_short_absences_employee ON time_short_absences (tenant_id, employee_id, work_date);
CREATE TRIGGER time_short_absences_updated_at BEFORE UPDATE ON time_short_absences
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE time_short_absences IS
    'Tenant-owned. Hours away inside a work day; approval through approval_requests, taken back once (T-0207).';

-- A decision is made once; after it only APPROVED → WITHDRAWN is possible, once.
CREATE FUNCTION time_short_absences_check_status() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF NEW.status IS DISTINCT FROM OLD.status
       AND NOT (OLD.status = 'PENDING' AND NEW.status IN ('APPROVED', 'REJECTED', 'CANCELLED'))
       AND NOT (OLD.status = 'APPROVED' AND NEW.status = 'WITHDRAWN') THEN
        RAISE EXCEPTION 'short absence status cannot move from % to %', OLD.status, NEW.status USING ERRCODE = '23514';
    END IF;
    IF OLD.status = 'WITHDRAWN'
       AND (NEW.withdrawn_at, NEW.withdrawn_by_membership_id, NEW.withdraw_reason)
           IS DISTINCT FROM (OLD.withdrawn_at, OLD.withdrawn_by_membership_id, OLD.withdraw_reason) THEN
        RAISE EXCEPTION 'a short absence is taken back only once' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION time_short_absences_check_status() FROM PUBLIC;
CREATE TRIGGER time_short_absences_check_status BEFORE UPDATE ON time_short_absences
    FOR EACH ROW EXECUTE FUNCTION time_short_absences_check_status();

ALTER TABLE time_short_absences ENABLE ROW LEVEL SECURITY;
ALTER TABLE time_short_absences FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON time_short_absences
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- The api and the worker (which applies the decision) get the same rights; nobody deletes a request.
GRANT SELECT ON time_short_absences TO app_user, app_worker;
GRANT INSERT (tenant_id, employee_id, work_date, starts_at, ends_at, minutes, month_minutes, limit_minutes, reason,
              approval_request_id, requested_by_membership_id)
    ON time_short_absences TO app_user, app_worker;
GRANT UPDATE (status, approval_request_id, decided_at, withdrawn_at, withdrawn_by_membership_id, withdraw_reason)
    ON time_short_absences TO app_user, app_worker;

-- (2) -------------------------------------------------------------------------------------------

-- The late, early-leave and short minutes of the day are stored WITHOUT these. Up to a week, as short_minutes.
ALTER TABLE time_sheet_days
    ADD COLUMN excused_minutes integer NOT NULL DEFAULT 0 CHECK (excused_minutes BETWEEN 0 AND 10080),
    ADD CONSTRAINT time_sheet_days_excused CHECK (status <> 'ABSENT' OR excused_minutes = 0);
GRANT INSERT (excused_minutes) ON time_sheet_days TO app_user, app_worker;

-- (3) -------------------------------------------------------------------------------------------

ALTER TABLE time_sheet_differences
    DROP CONSTRAINT time_sheet_differences_cause_check,
    ADD CONSTRAINT time_sheet_differences_cause_check CHECK (cause IN ('PUNCH', 'CORRECTION', 'LEAVE', 'HOLIDAY',
        'AFTER_CLOSE', 'EXCLUSION', 'EMPLOYMENT', 'SHORT_ABSENCE'));
