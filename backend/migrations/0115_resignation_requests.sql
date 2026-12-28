-- 0115 — T-0257 slice 1: the employee's own resignation request.
--
-- resignation_requests   one row per request: the employee, the day he sent it (the notice date), the last working
--                        day he proposes, a reason code and an optional note, the notice figures shown to the approver
--                        (required days, days given, shortfall: computed by the api and stored), the approval request
--                        that decides it and, once approved, the exit case it opened. One PENDING request per employee;
--                        one request per exit case. Status moves PENDING -> APPROVED / REJECTED / WITHDRAWN / CANCELLED
--                        and never again; the employee never changes (trigger).
--
-- The request kind is switched on by each company in its approvals settings (request type `resignation`, created
-- switched off and without a chain by the api): nothing here names an approver, and no row is written by this file.
-- The list of reason codes lives in the api (a format CHECK only), so a company list later needs no new migration.
--
-- Works with the code of the release before it: one new table; no existing table, grant or function changes. The note
-- is free text of the employee: it stays under RLS and is never logged, audited or sent as an approval fact. Dates are
-- civil dates (DATE). No new permission: the employee side uses `approvals.request.submit`, HR reads with
-- `eos.exit.read`.
--
-- Written by claude-backend (card T-0257 S1; number 0115 given by claude-orch: 0111 to 0114 belong to the open PRs
-- #864, #865, #867 and #868 and merge first), claude-db sign-off needed.

CREATE TABLE resignation_requests (
    id                          uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                   uuid        NOT NULL REFERENCES tenants (id),
    employee_id                 uuid        NOT NULL,
    -- The Saudi civil day the request was sent: the notice date of the exit case it opens.
    requested_on                date        NOT NULL,
    last_working_day            date        NOT NULL,
    reason_code                 text        NOT NULL CHECK (reason_code ~ '^[A-Z][A-Z0-9_]{0,39}$'),
    -- The employee's own words: never logged, never audited, never an approval fact.
    reason_note                 text        CHECK (char_length(reason_note) BETWEEN 1 AND 500),
    notice_required_days        integer     NOT NULL CHECK (notice_required_days BETWEEN 0 AND 365),
    notice_given_days           integer     NOT NULL CHECK (notice_given_days >= 1),
    notice_shortfall_days       integer     NOT NULL CHECK (notice_shortfall_days BETWEEN 0 AND 365),
    status                      text        NOT NULL DEFAULT 'PENDING'
                                            CHECK (status IN ('PENDING', 'APPROVED', 'REJECTED', 'WITHDRAWN', 'CANCELLED')),
    approval_request_id         uuid,
    -- The exit case the approval opened.
    exit_case_id                uuid,
    -- Approved, but no case was opened: the employee already had an open one.
    case_problem                text        CHECK (case_problem IN ('OPEN_CASE')),
    requested_by_membership_id  uuid,
    decided_at                  timestamptz,
    created_at                  timestamptz NOT NULL DEFAULT now(),
    updated_at                  timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CHECK (last_working_day >= requested_on),
    CHECK (exit_case_id IS NULL OR case_problem IS NULL),
    CONSTRAINT resignation_requests_employee_fk FOREIGN KEY (tenant_id, employee_id) REFERENCES employees (tenant_id, id),
    CONSTRAINT resignation_requests_approval_fk FOREIGN KEY (tenant_id, approval_request_id)
        REFERENCES approval_requests (tenant_id, id),
    CONSTRAINT resignation_requests_exit_case_fk FOREIGN KEY (tenant_id, exit_case_id)
        REFERENCES exit_cases (tenant_id, id),
    CONSTRAINT resignation_requests_requested_by_fk FOREIGN KEY (tenant_id, requested_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
-- At most one waiting request per employee.
CREATE UNIQUE INDEX resignation_requests_open ON resignation_requests (tenant_id, employee_id) WHERE status = 'PENDING';
-- An exit case is opened by at most one request.
CREATE UNIQUE INDEX resignation_requests_exit_case ON resignation_requests (tenant_id, exit_case_id)
    WHERE exit_case_id IS NOT NULL;
CREATE INDEX resignation_requests_list ON resignation_requests (tenant_id, created_at DESC, id DESC);
CREATE INDEX resignation_requests_employee ON resignation_requests (tenant_id, employee_id, created_at DESC);
CREATE INDEX resignation_requests_approval ON resignation_requests (tenant_id, approval_request_id)
    WHERE approval_request_id IS NOT NULL;
CREATE TRIGGER resignation_requests_updated_at BEFORE UPDATE ON resignation_requests
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE resignation_requests IS
    'Tenant-owned. An employee''s own resignation request; approved, it opens one exit case (T-0257).';

-- PENDING -> APPROVED / REJECTED / WITHDRAWN / CANCELLED; a decided request keeps its status. The employee never
-- changes.
CREATE FUNCTION resignation_requests_check() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF NEW.status IS DISTINCT FROM OLD.status AND OLD.status <> 'PENDING' THEN
        RAISE EXCEPTION 'a % resignation request cannot change its status', OLD.status USING ERRCODE = '23514';
    END IF;
    IF NEW.employee_id IS DISTINCT FROM OLD.employee_id THEN
        RAISE EXCEPTION 'the employee of a resignation request cannot change' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION resignation_requests_check() FROM PUBLIC;
CREATE TRIGGER resignation_requests_check BEFORE UPDATE ON resignation_requests
    FOR EACH ROW EXECUTE FUNCTION resignation_requests_check();

-- RLS -------------------------------------------------------------------------------------------

ALTER TABLE resignation_requests ENABLE ROW LEVEL SECURITY;
ALTER TABLE resignation_requests FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON resignation_requests
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- Grants ----------------------------------------------------------------------------------------
-- Nothing is deleted: a request closes by status. The worker applies the decision (status, the exit case).

GRANT SELECT ON resignation_requests TO app_user, app_worker;
GRANT INSERT (tenant_id, employee_id, requested_on, last_working_day, reason_code, reason_note, notice_required_days,
              notice_given_days, notice_shortfall_days, requested_by_membership_id)
    ON resignation_requests TO app_user, app_worker;
GRANT UPDATE (status, approval_request_id, exit_case_id, case_problem, decided_at)
    ON resignation_requests TO app_user, app_worker;
