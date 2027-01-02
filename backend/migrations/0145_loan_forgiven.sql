-- 0145 — T-0279 S4: the company forgives what is left of a loan. A forgiven amount is no longer owed and was never paid.
--
-- (1) loan_installments: status FORGIVEN. Like every closed installment it never changes again (0021, 0036). No run holds it, and
--     neither a payment nor an end-of-service settlement settled it.
-- (2) loans: completed_via FORGIVEN = closed, and a part or all of it was forgiven.
-- (3) loans_check_status (0142), replaced; every rule of before stays. One word is new: taking back the payout of a loan is also
--     refused once a part of it was forgiven (before: deducted or settled).
-- (4) loan_events: kind FORGIVEN, always with an amount, a reason and who did it; and idempotency_key / request_hash as in 0144, so a
--     form sent twice forgives once.
-- (5) permission loans.loan.forgive, held by no role but the company owner by default.
--
-- No existing row changes. Expand only, with one limit: the release before it cannot read a loan that has a FORGIVEN installment, so
-- nothing is forgiven until every instance runs this release (the action comes with it).
--
-- Written by claude-backend (card T-0279 S4; 0145 given by claude-orch). The claude-db sign-off and the sha256 of this file are in AREA.md.

-- (1) ---------------------------------------------------------------------------------------------------------------

ALTER TABLE loan_installments
    DROP CONSTRAINT loan_installments_status_check,
    ADD CONSTRAINT loan_installments_status_check CHECK (
        status IN ('SCHEDULED', 'DEDUCTED', 'SETTLED', 'FORGIVEN', 'CANCELLED')),
    ADD CONSTRAINT loan_installments_forgiven_unpaid CHECK (
        status <> 'FORGIVEN' OR num_nonnulls(payroll_run_id, eos_settlement_id, payment_id) = 0);

-- (2) ---------------------------------------------------------------------------------------------------------------

ALTER TABLE loans
    DROP CONSTRAINT loans_completed_via_check,
    ADD CONSTRAINT loans_completed_via_check CHECK (completed_via IN ('PAYROLL', 'EARLY_SETTLEMENT', 'EOS', 'FORGIVEN'));

-- (3) ---------------------------------------------------------------------------------------------------------------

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
           OLD.disbursement_note, OLD.disbursed_by_membership_id, OLD.disbursement_recorded_at)
       AND NOT (OLD.payout_way = 'IN_RUN' AND OLD.status = 'ACTIVE' AND NEW.status = 'ACTIVE'
           AND num_nonnulls(NEW.disbursed_on, NEW.disbursement_method, NEW.disbursement_ref, NEW.disbursement_note,
                            NEW.disbursed_by_membership_id, NEW.disbursement_recorded_at) = 0
           AND NOT EXISTS (SELECT 1 FROM loan_installments AS i WHERE i.tenant_id = OLD.tenant_id AND i.loan_id = OLD.id
                           AND i.status IN ('DEDUCTED', 'SETTLED', 'FORGIVEN'))) THEN
        RAISE EXCEPTION 'a recorded loan payment cannot change' USING ERRCODE = '23514';
    END IF;
    IF NEW.disbursed_on IS NOT NULL AND OLD.disbursed_on IS NULL AND NOT OLD.payout_required THEN
        RAISE EXCEPTION 'this loan needs no payment record' USING ERRCODE = '23514';
    END IF;
    IF NEW.disbursed_on IS NOT NULL AND OLD.disbursed_on IS NULL AND NEW.payout_way = 'IN_RUN' AND NOT EXISTS (
           SELECT 1 FROM payroll_runs AS r WHERE r.tenant_id = NEW.tenant_id AND r.id = NEW.payout_run_id AND r.status = 'LOCKED') THEN
        RAISE EXCEPTION 'a loan is paid with a locked run only' USING ERRCODE = '23514';
    END IF;
    IF NEW.payout_way IS DISTINCT FROM OLD.payout_way AND (OLD.disbursed_on IS NOT NULL OR NEW.disbursed_on IS NOT NULL) THEN
        RAISE EXCEPTION 'the way a loan was paid out cannot change' USING ERRCODE = '23514';
    END IF;
    IF NEW.payout_run_id IS DISTINCT FROM OLD.payout_run_id AND (OLD.disbursed_on IS NOT NULL OR EXISTS (
           SELECT 1 FROM payroll_runs AS r WHERE r.tenant_id = NEW.tenant_id AND r.id IN (OLD.payout_run_id, NEW.payout_run_id)
             AND (r.status NOT IN ('DRAFT', 'CALCULATED') OR r.is_trial))) THEN
        RAISE EXCEPTION 'only an open payroll run takes a loan or lets it go' USING ERRCODE = '23514';
    END IF;
    IF NEW.schedule_version < OLD.schedule_version THEN
        RAISE EXCEPTION 'the schedule version only grows' USING ERRCODE = '23514';
    END IF;
    IF NEW.consent_at IS DISTINCT FROM OLD.consent_at THEN
        RAISE EXCEPTION 'the consent of a loan cannot change' USING ERRCODE = '23514';
    END IF;
    IF (NEW.guarantor_names, NEW.note) IS DISTINCT FROM (OLD.guarantor_names, OLD.note) THEN
        RAISE EXCEPTION 'the guarantors and the description of a loan are only added to' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION loans_check_status() FROM PUBLIC;

-- (4) ---------------------------------------------------------------------------------------------------------------

ALTER TABLE loan_events
    DROP CONSTRAINT loan_events_kind_check,
    ADD CONSTRAINT loan_events_kind_check CHECK (kind IN (
        'DISBURSED', 'DISBURSEMENT_CORRECTED', 'SHIFTED', 'POSTPONED', 'RESCHEDULED', 'SETTLED_EARLY', 'CANCELLED',
        'CHANGE_REQUESTED', 'CHANGE_DECIDED', 'CHANGE_CLOSED', 'MONTH_SKIPPED', 'SKIP_UNDONE', 'AMOUNT_CHANGED',
        'PAYOUT_SET_IN_RUN', 'PAYOUT_SET_OUTSIDE', 'PAYOUT_UNDONE', 'PAYOUT_DUE_CHANGED', 'FORGIVEN')),
    ADD COLUMN idempotency_key uuid,
    ADD COLUMN request_hash    bytea CHECK (octet_length(request_hash) = 32),
    ADD CONSTRAINT loan_events_forgiven CHECK (
        kind <> 'FORGIVEN' OR (num_nonnulls(amount, reason, actor_membership_id) = 3 AND amount >= 1)),
    -- Both or none, and only for the kind that is sent with a key.
    ADD CONSTRAINT loan_events_idempotency_pair CHECK (
        (idempotency_key IS NULL) = (request_hash IS NULL) AND (idempotency_key IS NULL OR kind = 'FORGIVEN'));
COMMENT ON COLUMN loan_events.idempotency_key IS
    'FORGIVEN: the key of the form it was sent with, so it is stored once (T-0279 S4). NULL = sent without one, and every other kind.';
COMMENT ON COLUMN loan_events.request_hash IS
    'SHA-256 of what was sent with the key: the same key with other content is refused.';
CREATE UNIQUE INDEX loan_events_idempotency ON loan_events (tenant_id, idempotency_key) WHERE idempotency_key IS NOT NULL;

-- One statement writes every event, for both roles.
GRANT INSERT (idempotency_key, request_hash) ON loan_events TO app_user, app_worker;

-- (5) ---------------------------------------------------------------------------------------------------------------

INSERT INTO permissions (code, module, description)
VALUES ('loans.loan.forgive', 'loans', 'Forgive what is left of a loan for employees in scope, with a written reason (never one''s own)')
ON CONFLICT (code) DO NOTHING;
