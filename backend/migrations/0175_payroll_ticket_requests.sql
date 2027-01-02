-- 0175 — T-0297: a flight ticket of the annual ticket policy is asked for, approved, and paid by hand or with a payroll run.
--
-- (1) payroll_ticket_requests (new): the tickets of one employee for one calendar year: his own and those of `family_members` of his
--     family; approval through approval_requests. On approval what the policy and the cost of his nationality said (`terms`) and the
--     amount are written down once; where it cannot be worked out any more, `amount_problem` says why and nothing is paid.
--     At most one request of an employee and year waits or is approved (unique index); a rejected or cancelled one frees the year.
--     `pay_run_id` is the one payroll run that carries the amount, `pay_way` whether it does so in the salary or outside it.
--     Trigger payroll_ticket_requests_check: as payroll_trips_check (0173).
-- (2) permissions payroll.ticket.read, request, request_on_behalf, manage. Every role that holds the same right on business trips
--     gets it, with the same reach. The company can take it away from a role. Pattern of 0173.
-- (3) Comment of payroll_ticket_policies (0133): it is not only stored any more.
--
-- No existing row of another table changes. Expand only: the release before runs on it and neither reads nor writes the new table;
-- it cannot delete a run that carries a ticket (foreign key, 23503). Rollback: drop the table and the function, delete the rows of the
-- four codes; lost are the ticket requests.
--
-- DEPLOY: it holds role_permissions exclusively for a moment. Tell the companies: a role of their own that holds a right on trips gets
-- the same right on tickets, seeing and cancelling included.
--
-- `withdraw_reason` is free text under RLS: never logged, never in a notice or an audit row.
--
-- Written by claude-backend (card T-0297; 0175 given by claude-orch), claude-db sign-off pending.

-- (1) ---------------------------------------------------------------------------------------------------------------

CREATE TABLE payroll_ticket_requests (
    id                         uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                  uuid        NOT NULL REFERENCES tenants (id),
    employee_id                uuid        NOT NULL,
    -- The calendar year of the tickets.
    year                       smallint    NOT NULL CONSTRAINT payroll_ticket_requests_year CHECK (year BETWEEN 2000 AND 2100),
    -- Tickets besides his own; most that a policy can have (0133).
    family_members             smallint    NOT NULL CONSTRAINT payroll_ticket_requests_family CHECK (family_members BETWEEN 0 AND 10),
    status                     text        NOT NULL DEFAULT 'PENDING' CONSTRAINT payroll_ticket_requests_status
                                           CHECK (status IN ('PENDING', 'APPROVED', 'REJECTED', 'CANCELLED', 'WITHDRAWN')),
    approval_request_id        uuid,
    requested_by_membership_id uuid        NOT NULL,
    decided_at                 timestamptz,
    -- His nationality, the cost of one ticket, their number and the version of the policy, as they were at the approval.
    terms                      jsonb       CONSTRAINT payroll_ticket_requests_terms
                                           CHECK (jsonb_typeof(terms) = 'object' AND octet_length(terms::text) <= 4096),
    -- Halalas.
    amount                     bigint      CONSTRAINT payroll_ticket_requests_amount CHECK (amount >= 0),
    amount_problem             text        CONSTRAINT payroll_ticket_requests_amount_problem CHECK (
                                           amount_problem IN ('NO_TICKET_POLICY', 'TICKET_BY_CONTRACT_OPEN', 'TOO_MANY_FAMILY_MEMBERS',
                                                              'NO_TICKET_COST')),
    pay_run_id                 uuid,
    pay_way                    text        CONSTRAINT payroll_ticket_requests_pay_way CHECK (pay_way IN ('IN_RUN', 'OUTSIDE_RUN')),
    withdrawn_at               timestamptz,
    withdrawn_by_membership_id uuid,
    withdraw_reason            text        CONSTRAINT payroll_ticket_requests_withdraw_reason
                                           CHECK (char_length(withdraw_reason) BETWEEN 3 AND 300),
    created_at                 timestamptz NOT NULL DEFAULT now(),
    updated_at                 timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT payroll_ticket_requests_decided CHECK ((status = 'PENDING') = (decided_at IS NULL)),
    CONSTRAINT payroll_ticket_requests_frozen CHECK (
        (terms IS NULL) = (amount IS NULL)
        AND num_nonnulls(amount, amount_problem) = CASE WHEN status IN ('APPROVED', 'WITHDRAWN') THEN 1 ELSE 0 END),
    CONSTRAINT payroll_ticket_requests_paid CHECK (
        (pay_run_id IS NULL) = (pay_way IS NULL)
        AND (pay_run_id IS NULL OR (status = 'APPROVED' AND amount > 0))),
    CONSTRAINT payroll_ticket_requests_withdrawn CHECK (
        num_nonnulls(withdrawn_at, withdrawn_by_membership_id, withdraw_reason)
            = CASE WHEN status = 'WITHDRAWN' THEN 3 ELSE 0 END),
    CONSTRAINT payroll_ticket_requests_employee_fk FOREIGN KEY (tenant_id, employee_id) REFERENCES employees (tenant_id, id),
    CONSTRAINT payroll_ticket_requests_approval_fk FOREIGN KEY (tenant_id, approval_request_id)
        REFERENCES approval_requests (tenant_id, id),
    CONSTRAINT payroll_ticket_requests_requested_by_fk FOREIGN KEY (tenant_id, requested_by_membership_id)
        REFERENCES user_memberships (tenant_id, id),
    CONSTRAINT payroll_ticket_requests_withdrawn_by_fk FOREIGN KEY (tenant_id, withdrawn_by_membership_id)
        REFERENCES user_memberships (tenant_id, id),
    CONSTRAINT payroll_ticket_requests_run_fk FOREIGN KEY (tenant_id, pay_run_id) REFERENCES payroll_runs (tenant_id, id)
);
CREATE UNIQUE INDEX payroll_ticket_requests_approval ON payroll_ticket_requests (tenant_id, approval_request_id)
    WHERE approval_request_id IS NOT NULL;
CREATE UNIQUE INDEX payroll_ticket_requests_one_a_year ON payroll_ticket_requests (tenant_id, employee_id, year)
    WHERE status IN ('PENDING', 'APPROVED');
CREATE INDEX payroll_ticket_requests_employee ON payroll_ticket_requests (tenant_id, employee_id, created_at);
CREATE INDEX payroll_ticket_requests_latest ON payroll_ticket_requests (tenant_id, created_at, id);
CREATE INDEX payroll_ticket_requests_run ON payroll_ticket_requests (tenant_id, pay_run_id) WHERE pay_run_id IS NOT NULL;
CREATE TRIGGER payroll_ticket_requests_updated_at BEFORE UPDATE ON payroll_ticket_requests
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE payroll_ticket_requests IS
    'Tenant-owned. The flight tickets of one employee for a year: request, decision, frozen amount and the run that carries it (T-0297).';

CREATE FUNCTION payroll_ticket_requests_check() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF NEW.status IS DISTINCT FROM OLD.status
       AND NOT (OLD.status = 'PENDING' AND NEW.status IN ('APPROVED', 'REJECTED', 'CANCELLED'))
       AND NOT (OLD.status = 'APPROVED' AND NEW.status = 'WITHDRAWN') THEN
        RAISE EXCEPTION 'ticket request status cannot move from % to %', OLD.status, NEW.status USING ERRCODE = '23514';
    END IF;
    IF OLD.approval_request_id IS NOT NULL AND NEW.approval_request_id IS DISTINCT FROM OLD.approval_request_id THEN
        RAISE EXCEPTION 'the approval request of a ticket request cannot change' USING ERRCODE = '23514';
    END IF;
    IF OLD.status <> 'PENDING' AND (NEW.decided_at, NEW.terms, NEW.amount, NEW.amount_problem)
       IS DISTINCT FROM (OLD.decided_at, OLD.terms, OLD.amount, OLD.amount_problem) THEN
        RAISE EXCEPTION 'what was approved about a ticket request cannot change' USING ERRCODE = '23514';
    END IF;
    IF OLD.status = 'WITHDRAWN' AND (NEW.withdrawn_at, NEW.withdrawn_by_membership_id, NEW.withdraw_reason)
       IS DISTINCT FROM (OLD.withdrawn_at, OLD.withdrawn_by_membership_id, OLD.withdraw_reason) THEN
        RAISE EXCEPTION 'a ticket request is cancelled only once' USING ERRCODE = '23514';
    END IF;
    IF (NEW.pay_run_id, NEW.pay_way) IS DISTINCT FROM (OLD.pay_run_id, OLD.pay_way) AND EXISTS (
           SELECT 1 FROM payroll_runs AS r WHERE r.tenant_id = NEW.tenant_id AND r.id IN (OLD.pay_run_id, NEW.pay_run_id)
             AND (r.status NOT IN ('DRAFT', 'CALCULATED') OR r.is_trial)) THEN
        RAISE EXCEPTION 'only an open payroll run takes a ticket request or lets it go' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION payroll_ticket_requests_check() FROM PUBLIC;
CREATE TRIGGER payroll_ticket_requests_check BEFORE UPDATE ON payroll_ticket_requests
    FOR EACH ROW EXECUTE FUNCTION payroll_ticket_requests_check();

ALTER TABLE payroll_ticket_requests ENABLE ROW LEVEL SECURITY;
ALTER TABLE payroll_ticket_requests FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON payroll_ticket_requests
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- The worker applies the decision and calculates runs. Nobody deletes a request, and what was asked for never changes.
GRANT SELECT ON payroll_ticket_requests TO app_user, app_worker;
GRANT INSERT (tenant_id, employee_id, year, family_members, requested_by_membership_id) ON payroll_ticket_requests TO app_user;
GRANT UPDATE (approval_request_id, withdrawn_at, withdrawn_by_membership_id, withdraw_reason) ON payroll_ticket_requests TO app_user;
GRANT UPDATE (status, pay_run_id, pay_way) ON payroll_ticket_requests TO app_user, app_worker;
GRANT UPDATE (decided_at, terms, amount, amount_problem) ON payroll_ticket_requests TO app_worker;

-- (2) ---------------------------------------------------------------------------------------------------------------

INSERT INTO permissions (code, module, description) VALUES
    ('payroll.ticket.read', 'payroll', 'View flight ticket requests of people in scope'),
    ('payroll.ticket.request', 'payroll', 'Request flight tickets for oneself'),
    ('payroll.ticket.request_on_behalf', 'payroll', 'Request flight tickets for another employee in scope'),
    ('payroll.ticket.manage', 'payroll', 'Cancel approved flight tickets of employees in scope')
ON CONFLICT (code) DO NOTHING;

-- FORCE RLS would hide every row from the migrator; restored in this transaction (pattern of 0033 and 0173).
ALTER TABLE role_permissions NO FORCE ROW LEVEL SECURITY;
INSERT INTO role_permissions (tenant_id, role_id, permission_code, reach)
SELECT trips.tenant_id, trips.role_id, pair.ticket, trips.reach
FROM role_permissions AS trips
JOIN (VALUES
    ('payroll.trip.read', 'payroll.ticket.read'),
    ('payroll.trip.request', 'payroll.ticket.request'),
    ('payroll.trip.request_on_behalf', 'payroll.ticket.request_on_behalf'),
    ('payroll.trip.manage', 'payroll.ticket.manage')
) AS pair (trip, ticket) ON pair.trip = trips.permission_code
ON CONFLICT (tenant_id, role_id, permission_code) DO NOTHING;
ALTER TABLE role_permissions FORCE ROW LEVEL SECURITY;

-- (3) ---------------------------------------------------------------------------------------------------------------

COMMENT ON TABLE payroll_ticket_policies IS
    'Tenant-owned. The annual ticket policy of the company, one row (T-0282). An approved ticket request takes its amount from it (T-0297).';
