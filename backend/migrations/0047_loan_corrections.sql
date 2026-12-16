-- 0047 — T-0196: corrections of a recorded loan payout; an approved early-payment request closed without payment.
--
-- Works with the code of the release before it: one new table, new nullable columns, wider checks; no row is written.
-- Reasons are free text: under RLS, never logged, never in a notice or an audit row.
--
-- Written by claude-backend (card T-0196; 0047 given by claude-orch, 0043–0046 belong to other cards), claude-db sign-off.

-- (1) Corrections of the payout record. loans.disbursed_* keep the first entry and their trigger.
CREATE TABLE loan_disbursement_corrections (
    id                          uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                   uuid        NOT NULL REFERENCES tenants (id),
    loan_id                     uuid        NOT NULL,
    seq                         integer     NOT NULL CHECK (seq BETWEEN 1 AND 100),
    -- The complete corrected record, not only what changed.
    paid_on                     date        NOT NULL,
    method                      text        NOT NULL CHECK (method IN ('BANK_TRANSFER', 'CASH', 'CHEQUE')),
    reference                   text        CHECK (char_length(reference) BETWEEN 1 AND 60),
    reason                      text        NOT NULL CHECK (char_length(reason) BETWEEN 10 AND 300),
    corrected_by_membership_id  uuid        NOT NULL,
    created_at                  timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, loan_id, seq),
    CHECK (method <> 'BANK_TRANSFER' OR reference IS NOT NULL),
    CONSTRAINT loan_disbursement_corrections_loan_fk FOREIGN KEY (tenant_id, loan_id) REFERENCES loans (tenant_id, id),
    CONSTRAINT loan_disbursement_corrections_by_fk FOREIGN KEY (tenant_id, corrected_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
COMMENT ON TABLE loan_disbursement_corrections IS
    'Tenant-owned. Corrections of a recorded loan payout; insert-only, the last seq is shown (T-0196).';

ALTER TABLE loan_disbursement_corrections ENABLE ROW LEVEL SECURITY;
ALTER TABLE loan_disbursement_corrections FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON loan_disbursement_corrections
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
GRANT SELECT ON loan_disbursement_corrections TO app_user, app_worker;
-- Insert-only. Both runtime roles, as the other loan tables (the isolation suite probes the keys as each of them).
GRANT INSERT (tenant_id, loan_id, seq, paid_on, method, reference, reason, corrected_by_membership_id)
    ON loan_disbursement_corrections TO app_user, app_worker;

-- (2) Who closed an approved request without payment, when and why.
ALTER TABLE loan_change_requests
    ADD COLUMN closed_at                timestamptz,
    ADD COLUMN closed_by_membership_id  uuid,
    ADD COLUMN close_reason             text CHECK (char_length(close_reason) BETWEEN 1 AND 300),
    ADD CONSTRAINT loan_change_requests_closed_by_fk FOREIGN KEY (tenant_id, closed_by_membership_id)
        REFERENCES user_memberships (tenant_id, id),
    ADD CONSTRAINT loan_change_requests_closed CHECK (
        (closed_at IS NULL) = (closed_by_membership_id IS NULL)
        AND (closed_at IS NOT NULL OR close_reason IS NULL)
        AND (closed_at IS NULL OR (status = 'NOT_APPLIED' AND outcome_code IN ('NOT_PAID', 'WITHDRAWN')))
        AND (closed_at IS NULL OR outcome_code <> 'NOT_PAID' OR close_reason IS NOT NULL));
GRANT UPDATE (closed_at, closed_by_membership_id, close_reason) ON loan_change_requests TO app_user, app_worker;

-- PENDING → any end; APPROVED (settle) → APPLIED, or NOT_APPLIED when it is closed without payment. What was asked
-- never changes, and a closed request stays as it was closed.
CREATE OR REPLACE FUNCTION loan_change_requests_check_status() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF NEW.status IS DISTINCT FROM OLD.status AND NOT (
           OLD.status = 'PENDING'
        OR (OLD.status = 'APPROVED' AND NEW.status = 'APPLIED')
        OR (OLD.status = 'APPROVED' AND NEW.status = 'NOT_APPLIED' AND OLD.kind = 'SETTLE' AND NEW.closed_at IS NOT NULL)) THEN
        RAISE EXCEPTION 'loan change request status cannot move from % to %', OLD.status, NEW.status USING ERRCODE = '23514';
    END IF;
    IF (NEW.loan_id, NEW.employee_id, NEW.kind, NEW.payload, NEW.reason, NEW.requested_by_membership_id)
       IS DISTINCT FROM (OLD.loan_id, OLD.employee_id, OLD.kind, OLD.payload, OLD.reason, OLD.requested_by_membership_id) THEN
        RAISE EXCEPTION 'a loan change request cannot change' USING ERRCODE = '23514';
    END IF;
    IF (NEW.closed_at, NEW.closed_by_membership_id, NEW.close_reason)
       IS DISTINCT FROM (OLD.closed_at, OLD.closed_by_membership_id, OLD.close_reason)
       AND NOT (OLD.status = 'APPROVED' AND NEW.status = 'NOT_APPLIED') THEN
        RAISE EXCEPTION 'a loan change request is closed once, from APPROVED' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION loan_change_requests_check_status() FROM PUBLIC;

-- (3) Two more kinds in the loan's history (the name PostgreSQL gave the column check of 0036).
ALTER TABLE loan_events DROP CONSTRAINT loan_events_kind_check;
ALTER TABLE loan_events ADD CONSTRAINT loan_events_kind_check CHECK (kind IN (
    'DISBURSED', 'DISBURSEMENT_CORRECTED', 'SHIFTED', 'POSTPONED', 'RESCHEDULED', 'SETTLED_EARLY', 'CANCELLED',
    'CHANGE_REQUESTED', 'CHANGE_DECIDED', 'CHANGE_CLOSED'));
