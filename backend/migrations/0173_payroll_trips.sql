-- 0173 — T-0270 slice 1: a business trip is asked for, approved, and paid by hand or with a payroll run.
--
-- (1) payroll_trips (new): one trip of one employee to one city (payroll_trip_cities, 0136), its days, what it is for and which
--     allowances it has; approval through approval_requests. On approval what his trip policy said (`terms`) and the amount are
--     written down once; where the amount cannot be worked out any more, `amount_problem` says why and nothing is paid.
--     `pay_run_id` is the one payroll run that carries the amount, `pay_way` whether it does so in the salary or outside it.
--     Trigger payroll_trips_check: a decision is made once, what was asked for and frozen never changes, an approved trip is
--     cancelled once, and a run takes a trip or lets it go only while it is DRAFT or CALCULATED and no trial (as loans, 0132).
-- (2) time_trip_days (new): the days of an APPROVED trip, for attendance: no punch is asked for on them. Cancelling the trip
--     deletes the row.
-- (3) time_sheet_differences: + cause BUSINESS_TRIP (a trip was approved or cancelled after the sheet was confirmed). The list keeps
--     PAID_BEFORE of 0172, so this file runs after it.
-- (4) permissions payroll.trip.read, request, request_on_behalf, manage. Every role that holds the same right on loans gets it,
--     with the same reach. The company can take it away from a role. Pattern of 0148.
--
-- No existing row of another table changes. Expand only: the release before runs on it and neither reads nor writes the new
-- tables; it cannot delete a run that carries a trip (foreign key, 23503). Rollback: put back the causes of 0172 (only without
-- such a difference), drop both tables and the function, delete the rows of the four codes; lost are the trips.
--
-- DEPLOY: at a quiet time; it holds role_permissions and time_sheet_differences exclusively for a moment and reads the second one
-- whole. Tell the companies: a role of their own that holds a right on loans gets the same right on trips, seeing and cancelling
-- included.
--
-- `purpose` and `withdraw_reason` are free text under RLS: never logged, never in a notice or an audit row.
--
-- Written by claude-backend (card T-0270; 0173 given by claude-orch: 0163 to 0172 belong to open branches, so the gapless test
-- stays red until they merge; it was 0169 before), claude-db sign-off pending.

-- (1) ---------------------------------------------------------------------------------------------------------------

CREATE TABLE payroll_trips (
    id                         uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                  uuid        NOT NULL REFERENCES tenants (id),
    employee_id                uuid        NOT NULL,
    city_id                    uuid        NOT NULL,
    first_day                  date        NOT NULL,
    last_day                   date        NOT NULL,
    purpose                    text        NOT NULL CONSTRAINT payroll_trips_purpose CHECK (char_length(purpose) BETWEEN 3 AND 300),
    accommodation              boolean     NOT NULL,
    transport                  boolean     NOT NULL,
    food                       boolean     NOT NULL,
    status                     text        NOT NULL DEFAULT 'PENDING' CONSTRAINT payroll_trips_status
                                           CHECK (status IN ('PENDING', 'APPROVED', 'REJECTED', 'CANCELLED', 'WITHDRAWN')),
    approval_request_id        uuid,
    requested_by_membership_id uuid        NOT NULL,
    decided_at                 timestamptz,
    -- The policy, its way to count the stay and its amounts for the city, as they were at the approval.
    terms                      jsonb       CONSTRAINT payroll_trips_terms
                                           CHECK (jsonb_typeof(terms) = 'object' AND octet_length(terms::text) <= 4096),
    -- Halalas.
    amount                     bigint      CONSTRAINT payroll_trips_amount CHECK (amount >= 0),
    amount_problem             text        CONSTRAINT payroll_trips_amount_problem CHECK (
                                           amount_problem IN ('NO_TRIP_POLICY', 'CITY_NOT_IN_POLICY', 'TRIP_AMOUNT_RULE_OPEN')),
    pay_run_id                 uuid,
    pay_way                    text        CONSTRAINT payroll_trips_pay_way CHECK (pay_way IN ('IN_RUN', 'OUTSIDE_RUN')),
    withdrawn_at               timestamptz,
    withdrawn_by_membership_id uuid,
    withdraw_reason            text        CONSTRAINT payroll_trips_withdraw_reason
                                           CHECK (char_length(withdraw_reason) BETWEEN 3 AND 300),
    created_at                 timestamptz NOT NULL DEFAULT now(),
    updated_at                 timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT payroll_trips_days CHECK (last_day BETWEEN first_day AND first_day + 365),
    CONSTRAINT payroll_trips_decided CHECK ((status = 'PENDING') = (decided_at IS NULL)),
    CONSTRAINT payroll_trips_frozen CHECK (
        (terms IS NULL) = (amount IS NULL)
        AND num_nonnulls(amount, amount_problem) = CASE WHEN status IN ('APPROVED', 'WITHDRAWN') THEN 1 ELSE 0 END),
    CONSTRAINT payroll_trips_paid CHECK (
        (pay_run_id IS NULL) = (pay_way IS NULL)
        AND (pay_run_id IS NULL OR (status = 'APPROVED' AND amount > 0))),
    CONSTRAINT payroll_trips_withdrawn CHECK (
        num_nonnulls(withdrawn_at, withdrawn_by_membership_id, withdraw_reason)
            = CASE WHEN status = 'WITHDRAWN' THEN 3 ELSE 0 END),
    CONSTRAINT payroll_trips_employee_fk FOREIGN KEY (tenant_id, employee_id) REFERENCES employees (tenant_id, id),
    CONSTRAINT payroll_trips_city_fk FOREIGN KEY (tenant_id, city_id) REFERENCES payroll_trip_cities (tenant_id, id),
    CONSTRAINT payroll_trips_approval_fk FOREIGN KEY (tenant_id, approval_request_id)
        REFERENCES approval_requests (tenant_id, id),
    CONSTRAINT payroll_trips_requested_by_fk FOREIGN KEY (tenant_id, requested_by_membership_id)
        REFERENCES user_memberships (tenant_id, id),
    CONSTRAINT payroll_trips_withdrawn_by_fk FOREIGN KEY (tenant_id, withdrawn_by_membership_id)
        REFERENCES user_memberships (tenant_id, id),
    CONSTRAINT payroll_trips_run_fk FOREIGN KEY (tenant_id, pay_run_id) REFERENCES payroll_runs (tenant_id, id)
);
CREATE UNIQUE INDEX payroll_trips_approval ON payroll_trips (tenant_id, approval_request_id)
    WHERE approval_request_id IS NOT NULL;
CREATE INDEX payroll_trips_employee ON payroll_trips (tenant_id, employee_id, first_day);
CREATE INDEX payroll_trips_latest ON payroll_trips (tenant_id, first_day, id);
CREATE INDEX payroll_trips_run ON payroll_trips (tenant_id, pay_run_id) WHERE pay_run_id IS NOT NULL;
CREATE TRIGGER payroll_trips_updated_at BEFORE UPDATE ON payroll_trips
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE payroll_trips IS
    'Tenant-owned. A business trip of one employee: request, decision, frozen amount and the run that carries it (T-0270).';

CREATE FUNCTION payroll_trips_check() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF NEW.status IS DISTINCT FROM OLD.status
       AND NOT (OLD.status = 'PENDING' AND NEW.status IN ('APPROVED', 'REJECTED', 'CANCELLED'))
       AND NOT (OLD.status = 'APPROVED' AND NEW.status = 'WITHDRAWN') THEN
        RAISE EXCEPTION 'business trip status cannot move from % to %', OLD.status, NEW.status USING ERRCODE = '23514';
    END IF;
    IF OLD.approval_request_id IS NOT NULL AND NEW.approval_request_id IS DISTINCT FROM OLD.approval_request_id THEN
        RAISE EXCEPTION 'the approval request of a business trip cannot change' USING ERRCODE = '23514';
    END IF;
    IF OLD.status <> 'PENDING' AND (NEW.decided_at, NEW.terms, NEW.amount, NEW.amount_problem)
       IS DISTINCT FROM (OLD.decided_at, OLD.terms, OLD.amount, OLD.amount_problem) THEN
        RAISE EXCEPTION 'what was approved about a business trip cannot change' USING ERRCODE = '23514';
    END IF;
    IF OLD.status = 'WITHDRAWN' AND (NEW.withdrawn_at, NEW.withdrawn_by_membership_id, NEW.withdraw_reason)
       IS DISTINCT FROM (OLD.withdrawn_at, OLD.withdrawn_by_membership_id, OLD.withdraw_reason) THEN
        RAISE EXCEPTION 'a business trip is cancelled only once' USING ERRCODE = '23514';
    END IF;
    IF (NEW.pay_run_id, NEW.pay_way) IS DISTINCT FROM (OLD.pay_run_id, OLD.pay_way) AND EXISTS (
           SELECT 1 FROM payroll_runs AS r WHERE r.tenant_id = NEW.tenant_id AND r.id IN (OLD.pay_run_id, NEW.pay_run_id)
             AND (r.status NOT IN ('DRAFT', 'CALCULATED') OR r.is_trial)) THEN
        RAISE EXCEPTION 'only an open payroll run takes a business trip or lets it go' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION payroll_trips_check() FROM PUBLIC;
CREATE TRIGGER payroll_trips_check BEFORE UPDATE ON payroll_trips
    FOR EACH ROW EXECUTE FUNCTION payroll_trips_check();

ALTER TABLE payroll_trips ENABLE ROW LEVEL SECURITY;
ALTER TABLE payroll_trips FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON payroll_trips
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- The worker applies the decision and calculates runs. Nobody deletes a trip, and what was asked for never changes.
GRANT SELECT ON payroll_trips TO app_user, app_worker;
GRANT INSERT (tenant_id, employee_id, city_id, first_day, last_day, purpose, accommodation, transport, food,
              requested_by_membership_id)
    ON payroll_trips TO app_user;
GRANT UPDATE (approval_request_id, withdrawn_at, withdrawn_by_membership_id, withdraw_reason) ON payroll_trips TO app_user;
GRANT UPDATE (status, pay_run_id, pay_way) ON payroll_trips TO app_user, app_worker;
GRANT UPDATE (decided_at, terms, amount, amount_problem) ON payroll_trips TO app_worker;

-- (2) ---------------------------------------------------------------------------------------------------------------

CREATE TABLE time_trip_days (
    id          uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id   uuid        NOT NULL REFERENCES tenants (id),
    employee_id uuid        NOT NULL,
    trip_id     uuid        NOT NULL,
    first_day   date        NOT NULL,
    last_day    date        NOT NULL,
    created_at  timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT time_trip_days_one UNIQUE (tenant_id, trip_id),
    CONSTRAINT time_trip_days_days CHECK (last_day >= first_day),
    CONSTRAINT time_trip_days_employee_fk FOREIGN KEY (tenant_id, employee_id) REFERENCES employees (tenant_id, id),
    CONSTRAINT time_trip_days_trip_fk FOREIGN KEY (tenant_id, trip_id) REFERENCES payroll_trips (tenant_id, id)
);
CREATE INDEX time_trip_days_employee ON time_trip_days (tenant_id, employee_id, first_day);
COMMENT ON TABLE time_trip_days IS
    'Tenant-owned. The days of approved business trips: no punch is asked for on them (T-0270).';

ALTER TABLE time_trip_days ENABLE ROW LEVEL SECURITY;
ALTER TABLE time_trip_days FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON time_trip_days
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- The worker writes them when it applies the approval, the api deletes them when the trip is cancelled.
GRANT SELECT ON time_trip_days TO app_user, app_worker;
GRANT INSERT (tenant_id, employee_id, trip_id, first_day, last_day) ON time_trip_days TO app_worker;
GRANT DELETE ON time_trip_days TO app_user;

-- (3) ---------------------------------------------------------------------------------------------------------------

ALTER TABLE time_sheet_differences
    DROP CONSTRAINT time_sheet_differences_cause_check,
    ADD CONSTRAINT time_sheet_differences_cause_check CHECK (cause IN ('PUNCH', 'CORRECTION', 'LEAVE', 'HOLIDAY',
        'AFTER_CLOSE', 'EXCLUSION', 'EMPLOYMENT', 'SHORT_ABSENCE', 'OVERTIME_REQUEST', 'PAID_BEFORE', 'BUSINESS_TRIP'));

-- (4) ---------------------------------------------------------------------------------------------------------------

INSERT INTO permissions (code, module, description) VALUES
    ('payroll.trip.read', 'payroll', 'View business trips of people in scope'),
    ('payroll.trip.request', 'payroll', 'Request a business trip for oneself'),
    ('payroll.trip.request_on_behalf', 'payroll', 'Request a business trip for another employee in scope'),
    ('payroll.trip.manage', 'payroll', 'Cancel approved business trips of employees in scope')
ON CONFLICT (code) DO NOTHING;

-- FORCE RLS would hide every row from the migrator; restored in this transaction (pattern of 0033 and 0099).
ALTER TABLE role_permissions NO FORCE ROW LEVEL SECURITY;
INSERT INTO role_permissions (tenant_id, role_id, permission_code, reach)
SELECT loans.tenant_id, loans.role_id, pair.trip, loans.reach
FROM role_permissions AS loans
JOIN (VALUES
    ('loans.loan.read', 'payroll.trip.read'),
    ('loans.loan.request', 'payroll.trip.request'),
    ('loans.loan.request_on_behalf', 'payroll.trip.request_on_behalf'),
    ('loans.loan.manage', 'payroll.trip.manage')
) AS pair (loan, trip) ON pair.loan = loans.permission_code
ON CONFLICT (tenant_id, role_id, permission_code) DO NOTHING;
ALTER TABLE role_permissions FORCE ROW LEVEL SECURITY;
