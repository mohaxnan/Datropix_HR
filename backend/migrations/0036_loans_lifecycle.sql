-- 0036 — T-0154 part B1: the whole life of a loan (spec ux/13 §1–§9, §20.1).
--
-- (1) loans: the payment to the employee made OUTSIDE the system is recorded once (`disbursed_on`, method, reference,
--     note, who, when); `payout_required` says whether payroll must wait for that record. Rows that exist before 0036
--     get `payout_required = false` through the ADD COLUMN default (no UPDATE: FORCE RLS would make a migration UPDATE
--     touch zero rows), so nobody's deductions change; every later row defaults to true. `schedule_version` counts
--     the schedule revisions (shift, postpone, reschedule, partial settlement); `consent_at` = the employee agreed to
--     an instalment above the policy share of his wage. `cancel_reason` (≤ 300) for an approved loan cancelled before
--     payment. New transition ACTIVE → CANCELLED only while not paid out; payment columns are written once.
-- (2) loan_installments: `schedule_version` (the revision that created the row), `postponed_from_month`,
--     `cancel_reason` (RESCHEDULED = replaced by a new schedule version), `payment_id` (settled by an early payment).
--     The trigger is relaxed ONLY for: a free SCHEDULED row (no payroll run holds it) moving to a LATER month
--     (postpone / shift after a late payment). Amount, loan and seq never change; a closed row never changes; a row a
--     payroll run holds never moves and is never cancelled as RESCHEDULED. `seq` may now grow past 120 (versions
--     append rows), at most 2000.
-- (3) loan_payments (new): early payments recorded by HR (amount, date, method, reference, effect). Insert-only.
-- (4) loan_change_requests (new): the employee's requests to postpone / reschedule / settle, through the approvals
--     type `loan_change`; status PENDING → APPLIED / APPROVED / NOT_APPLIED / REJECTED / CANCELLED.
-- (5) loan_events (new): the loan's history the timeline shows (disbursed, shifted, postponed, rescheduled, settled,
--     cancelled, change requested / decided). Insert-only.
-- (6) permission `loans.loan.disburse`; `loans.loan.manage` describes what it now covers.
-- Reasons and notes stay under RLS, are never logged and never enter a notification.
--
-- Written by claude-backend (card T-0154 B1; 0035 = T-0148, not on main when this was written), claude-db sign-off.

-- loans -----------------------------------------------------------------------------------------

ALTER TABLE loans
    ADD COLUMN payout_required              boolean     NOT NULL DEFAULT false,
    ADD COLUMN disbursed_on                 date,
    ADD COLUMN disbursement_method          text        CHECK (disbursement_method IN ('BANK_TRANSFER', 'CASH', 'CHEQUE')),
    ADD COLUMN disbursement_ref             text        CHECK (char_length(disbursement_ref) BETWEEN 1 AND 60),
    ADD COLUMN disbursement_note            text        CHECK (char_length(disbursement_note) BETWEEN 1 AND 300),
    ADD COLUMN disbursed_by_membership_id   uuid,
    ADD COLUMN disbursement_recorded_at     timestamptz,
    ADD COLUMN schedule_version             integer     NOT NULL DEFAULT 1 CHECK (schedule_version BETWEEN 1 AND 10000),
    ADD COLUMN consent_at                   timestamptz,
    ADD COLUMN cancel_reason                text        CHECK (char_length(cancel_reason) BETWEEN 1 AND 300),
    ADD CONSTRAINT loans_disbursed_by_fk FOREIGN KEY (tenant_id, disbursed_by_membership_id)
        REFERENCES user_memberships (tenant_id, id),
    ADD CONSTRAINT loans_disbursement_complete CHECK (
        (disbursed_on IS NULL) = (disbursement_method IS NULL)
        AND (disbursed_on IS NULL) = (disbursement_recorded_at IS NULL)),
    ADD CONSTRAINT loans_disbursed_only_when_decided CHECK (disbursed_on IS NULL OR status IN ('ACTIVE', 'COMPLETED'));
-- Every loan created from now on waits for its payment record before payroll deducts anything (spec D5).
ALTER TABLE loans ALTER COLUMN payout_required SET DEFAULT true;
COMMENT ON COLUMN loans.payout_required IS
    'false = created before 0036 (counts as paid out) or payout not needed; true = payroll waits for disbursed_on (T-0154).';

-- PENDING → ACTIVE / REJECTED / CANCELLED; ACTIVE → COMPLETED; ACTIVE → CANCELLED only while not paid out (T-0154).
-- Terms never change; the payment record is written once; the schedule version only grows.
CREATE OR REPLACE FUNCTION loans_check_status() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF NEW.status IS DISTINCT FROM OLD.status AND NOT (
           (OLD.status = 'PENDING' AND NEW.status IN ('ACTIVE', 'REJECTED', 'CANCELLED'))
        OR (OLD.status = 'ACTIVE' AND NEW.status = 'COMPLETED')
        OR (OLD.status = 'ACTIVE' AND NEW.status = 'CANCELLED' AND OLD.payout_required AND OLD.disbursed_on IS NULL)) THEN
        RAISE EXCEPTION 'loan status cannot move from % to %', OLD.status, NEW.status USING ERRCODE = '23514';
    END IF;
    IF (NEW.employee_id, NEW.kind, NEW.principal, NEW.installment_count, NEW.first_month, NEW.payout_required)
       IS DISTINCT FROM (OLD.employee_id, OLD.kind, OLD.principal, OLD.installment_count, OLD.first_month, OLD.payout_required) THEN
        RAISE EXCEPTION 'the terms of a loan cannot change' USING ERRCODE = '23514';
    END IF;
    IF OLD.disbursed_on IS NOT NULL AND (NEW.disbursed_on, NEW.disbursement_method, NEW.disbursement_ref,
           NEW.disbursement_note, NEW.disbursed_by_membership_id, NEW.disbursement_recorded_at)
       IS DISTINCT FROM (OLD.disbursed_on, OLD.disbursement_method, OLD.disbursement_ref,
           OLD.disbursement_note, OLD.disbursed_by_membership_id, OLD.disbursement_recorded_at) THEN
        RAISE EXCEPTION 'a recorded loan payment cannot change' USING ERRCODE = '23514';
    END IF;
    IF NEW.disbursed_on IS NOT NULL AND OLD.disbursed_on IS NULL AND NOT OLD.payout_required THEN
        RAISE EXCEPTION 'this loan needs no payment record' USING ERRCODE = '23514';
    END IF;
    IF NEW.schedule_version < OLD.schedule_version THEN
        RAISE EXCEPTION 'the schedule version only grows' USING ERRCODE = '23514';
    END IF;
    IF NEW.consent_at IS DISTINCT FROM OLD.consent_at THEN
        RAISE EXCEPTION 'the consent of a loan cannot change' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION loans_check_status() FROM PUBLIC;

GRANT INSERT (consent_at) ON loans TO app_user, app_worker;
GRANT UPDATE (disbursed_on, disbursement_method, disbursement_ref, disbursement_note, disbursed_by_membership_id,
              disbursement_recorded_at, schedule_version, cancel_reason)
    ON loans TO app_user, app_worker;

-- loan_payments ---------------------------------------------------------------------------------

CREATE TABLE loan_payments (
    id                          uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                   uuid        NOT NULL REFERENCES tenants (id),
    loan_id                     uuid        NOT NULL,
    amount                      bigint      NOT NULL CHECK (amount BETWEEN 1 AND 100000000000),
    paid_on                     date        NOT NULL,
    method                      text        NOT NULL CHECK (method IN ('BANK_TRANSFER', 'CASH', 'CHEQUE')),
    reference                   text        CHECK (char_length(reference) BETWEEN 1 AND 60),
    -- FULL (the whole free balance), FEWER_INSTALLMENTS (the last ones first), SMALLER_INSTALLMENTS.
    effect                      text        NOT NULL CHECK (effect IN ('FULL', 'FEWER_INSTALLMENTS', 'SMALLER_INSTALLMENTS')),
    note                        text        CHECK (char_length(note) BETWEEN 1 AND 300),
    change_request_id           uuid,
    recorded_by_membership_id   uuid        NOT NULL,
    created_at                  timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT loan_payments_loan_fk FOREIGN KEY (tenant_id, loan_id) REFERENCES loans (tenant_id, id),
    CONSTRAINT loan_payments_recorded_by_fk FOREIGN KEY (tenant_id, recorded_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
CREATE INDEX loan_payments_loan ON loan_payments (tenant_id, loan_id, created_at);
COMMENT ON TABLE loan_payments IS
    'Tenant-owned. Early loan payments recorded by HR (made outside the system); insert-only (T-0154).';

-- loan_change_requests --------------------------------------------------------------------------

CREATE TABLE loan_change_requests (
    id                          uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                   uuid        NOT NULL REFERENCES tenants (id),
    loan_id                     uuid        NOT NULL,
    employee_id                 uuid        NOT NULL,
    kind                        text        NOT NULL CHECK (kind IN ('POSTPONE', 'RESCHEDULE', 'SETTLE')),
    -- What is asked: installment_seqs, installment_count, monthly_amount, from_month, amount, effect, intended_on.
    payload                     jsonb       NOT NULL DEFAULT '{}'::jsonb
                                            CHECK (jsonb_typeof(payload) = 'object' AND octet_length(payload::text) <= 2048),
    -- Free text by the employee: under RLS, never logged.
    reason                      text        CHECK (char_length(reason) BETWEEN 1 AND 300),
    status                      text        NOT NULL DEFAULT 'PENDING'
                                            CHECK (status IN ('PENDING', 'APPROVED', 'APPLIED', 'NOT_APPLIED', 'REJECTED', 'CANCELLED')),
    -- NOT_APPLIED: why (IN_PAYROLL, POSTPONE_LIMIT, AFTER_EXIT, NOT_REPAYING, …).
    outcome_code                text        CHECK (outcome_code ~ '^[A-Z][A-Z0-9_]{0,40}$'),
    approval_request_id         uuid,
    requested_by_membership_id  uuid        NOT NULL,
    decided_at                  timestamptz,
    created_at                  timestamptz NOT NULL DEFAULT now(),
    updated_at                  timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CHECK ((status = 'PENDING') = (decided_at IS NULL)),
    CHECK ((status = 'NOT_APPLIED') = (outcome_code IS NOT NULL)),
    CONSTRAINT loan_change_requests_loan_fk FOREIGN KEY (tenant_id, loan_id) REFERENCES loans (tenant_id, id),
    CONSTRAINT loan_change_requests_employee_fk FOREIGN KEY (tenant_id, employee_id) REFERENCES employees (tenant_id, id),
    CONSTRAINT loan_change_requests_approval_fk FOREIGN KEY (tenant_id, approval_request_id)
        REFERENCES approval_requests (tenant_id, id),
    CONSTRAINT loan_change_requests_requested_by_fk FOREIGN KEY (tenant_id, requested_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
CREATE INDEX loan_change_requests_loan ON loan_change_requests (tenant_id, loan_id, created_at);
CREATE UNIQUE INDEX loan_change_requests_approval ON loan_change_requests (tenant_id, approval_request_id)
    WHERE approval_request_id IS NOT NULL;
-- One open request per loan at a time.
CREATE UNIQUE INDEX loan_change_requests_one_pending ON loan_change_requests (tenant_id, loan_id) WHERE status = 'PENDING';
CREATE TRIGGER loan_change_requests_updated_at BEFORE UPDATE ON loan_change_requests
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE loan_change_requests IS
    'Tenant-owned. Employee requests to postpone / reschedule / settle a loan, approved through approval_requests (T-0154).';

-- PENDING → APPROVED / APPLIED / NOT_APPLIED / REJECTED / CANCELLED; APPROVED (settle) → APPLIED. What was asked never
-- changes.
CREATE FUNCTION loan_change_requests_check_status() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF NEW.status IS DISTINCT FROM OLD.status AND NOT (
           OLD.status = 'PENDING'
        OR (OLD.status = 'APPROVED' AND NEW.status = 'APPLIED')) THEN
        RAISE EXCEPTION 'loan change request status cannot move from % to %', OLD.status, NEW.status USING ERRCODE = '23514';
    END IF;
    IF (NEW.loan_id, NEW.employee_id, NEW.kind, NEW.payload, NEW.reason, NEW.requested_by_membership_id)
       IS DISTINCT FROM (OLD.loan_id, OLD.employee_id, OLD.kind, OLD.payload, OLD.reason, OLD.requested_by_membership_id) THEN
        RAISE EXCEPTION 'a loan change request cannot change' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION loan_change_requests_check_status() FROM PUBLIC;
CREATE TRIGGER loan_change_requests_check_status BEFORE UPDATE ON loan_change_requests
    FOR EACH ROW EXECUTE FUNCTION loan_change_requests_check_status();

ALTER TABLE loan_payments
    ADD CONSTRAINT loan_payments_change_request_fk FOREIGN KEY (tenant_id, change_request_id)
        REFERENCES loan_change_requests (tenant_id, id);

-- loan_installments -----------------------------------------------------------------------------

ALTER TABLE loan_installments DROP CONSTRAINT loan_installments_seq_check;
ALTER TABLE loan_installments
    ADD CONSTRAINT loan_installments_seq_check CHECK (seq BETWEEN 1 AND 2000),
    ADD COLUMN schedule_version      integer NOT NULL DEFAULT 1 CHECK (schedule_version BETWEEN 1 AND 10000),
    ADD COLUMN postponed_from_month  date    CHECK (extract(day FROM postponed_from_month) = 1),
    ADD COLUMN cancel_reason         text    CHECK (cancel_reason IN ('RESCHEDULED')),
    ADD COLUMN payment_id            uuid,
    ADD CONSTRAINT loan_installments_payment_fk FOREIGN KEY (tenant_id, payment_id) REFERENCES loan_payments (tenant_id, id),
    ADD CONSTRAINT loan_installments_cancel_reason CHECK (cancel_reason IS NULL OR status = 'CANCELLED'),
    ADD CONSTRAINT loan_installments_payment_settles CHECK (payment_id IS NULL OR status = 'SETTLED');
CREATE INDEX loan_installments_loan_open ON loan_installments (tenant_id, loan_id, due_month) WHERE status = 'SCHEDULED';

-- A closed installment never changes. Loan, seq, amount and version never change. Only a FREE scheduled row (no run
-- holds it) may move, and only to a later month; a held row is never cancelled as RESCHEDULED (T-0154).
CREATE OR REPLACE FUNCTION loan_installments_check_status() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF OLD.status <> 'SCHEDULED' THEN
        RAISE EXCEPTION 'a closed loan installment cannot change' USING ERRCODE = '23514';
    END IF;
    IF (NEW.loan_id, NEW.seq, NEW.amount, NEW.schedule_version)
       IS DISTINCT FROM (OLD.loan_id, OLD.seq, OLD.amount, OLD.schedule_version) THEN
        RAISE EXCEPTION 'the terms of a loan installment cannot change' USING ERRCODE = '23514';
    END IF;
    IF NEW.due_month IS DISTINCT FROM OLD.due_month AND NOT (
           NEW.due_month > OLD.due_month AND NEW.status = 'SCHEDULED'
       AND OLD.payroll_run_id IS NULL AND NEW.payroll_run_id IS NULL) THEN
        RAISE EXCEPTION 'a loan installment may only move later while no payroll run holds it' USING ERRCODE = '23514';
    END IF;
    IF NEW.cancel_reason = 'RESCHEDULED' AND OLD.payroll_run_id IS NOT NULL THEN
        RAISE EXCEPTION 'an installment held by a payroll run cannot be rescheduled' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION loan_installments_check_status() FROM PUBLIC;

GRANT INSERT (schedule_version) ON loan_installments TO app_user, app_worker;
GRANT UPDATE (due_month, postponed_from_month, cancel_reason, payment_id) ON loan_installments TO app_user, app_worker;

-- loan_events -----------------------------------------------------------------------------------

CREATE TABLE loan_events (
    id                   uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id            uuid        NOT NULL REFERENCES tenants (id),
    loan_id              uuid        NOT NULL,
    kind                 text        NOT NULL CHECK (kind IN ('DISBURSED', 'SHIFTED', 'POSTPONED', 'RESCHEDULED', 'SETTLED_EARLY',
                                                              'CANCELLED', 'CHANGE_REQUESTED', 'CHANGE_DECIDED')),
    month                date        CHECK (extract(day FROM month) = 1),
    to_month             date        CHECK (extract(day FROM to_month) = 1),
    amount               bigint      CHECK (amount BETWEEN 0 AND 100000000000),
    count                integer     CHECK (count BETWEEN 0 AND 2000),
    -- HR's reason of a direct change: under RLS, never logged.
    reason               text        CHECK (char_length(reason) BETWEEN 1 AND 300),
    change_request_id    uuid,
    actor_membership_id  uuid,
    at                   timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT loan_events_loan_fk FOREIGN KEY (tenant_id, loan_id) REFERENCES loans (tenant_id, id),
    CONSTRAINT loan_events_change_request_fk FOREIGN KEY (tenant_id, change_request_id)
        REFERENCES loan_change_requests (tenant_id, id),
    CONSTRAINT loan_events_actor_fk FOREIGN KEY (tenant_id, actor_membership_id) REFERENCES user_memberships (tenant_id, id)
);
CREATE INDEX loan_events_loan ON loan_events (tenant_id, loan_id, at);
COMMENT ON TABLE loan_events IS 'Tenant-owned. History of a loan for its timeline; insert-only (T-0154).';

-- RLS -------------------------------------------------------------------------------------------

ALTER TABLE loan_payments ENABLE ROW LEVEL SECURITY;
ALTER TABLE loan_payments FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON loan_payments
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE loan_change_requests ENABLE ROW LEVEL SECURITY;
ALTER TABLE loan_change_requests FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON loan_change_requests
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE loan_events ENABLE ROW LEVEL SECURITY;
ALTER TABLE loan_events FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON loan_events
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- Grants ----------------------------------------------------------------------------------------
-- Nothing is deleted: payments and events are insert-only, change requests are closed by status.

GRANT SELECT ON loan_payments, loan_change_requests, loan_events TO app_user, app_worker;

GRANT INSERT (tenant_id, loan_id, amount, paid_on, method, reference, effect, note, change_request_id,
              recorded_by_membership_id)
    ON loan_payments TO app_user, app_worker;

GRANT INSERT (tenant_id, loan_id, employee_id, kind, payload, reason, requested_by_membership_id)
    ON loan_change_requests TO app_user, app_worker;
GRANT UPDATE (status, outcome_code, approval_request_id, decided_at) ON loan_change_requests TO app_user, app_worker;

GRANT INSERT (tenant_id, loan_id, kind, month, to_month, amount, count, reason, change_request_id, actor_membership_id)
    ON loan_events TO app_user, app_worker;

-- Permission catalog (global, no runtime grant) -------------------------------------------------

INSERT INTO permissions (code, module, description)
VALUES ('loans.loan.disburse', 'loans', 'Record the payment of approved loans to employees in scope (never one''s own)')
ON CONFLICT (code) DO NOTHING;
-- Global catalog table (no RLS): the UPDATE reaches its row.
UPDATE permissions SET description = 'Change loans (postpone, reschedule, cancel) and record early settlements'
WHERE code = 'loans.loan.manage';
