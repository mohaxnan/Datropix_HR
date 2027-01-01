-- 0132 — T-0279 S5: a loan is paid out with the employee's payroll run.
--
-- (1) loans.payout_way (new): how this loan reaches the employee. OUTSIDE = by hand and recorded (every loan until now);
--     IN_RUN = with his next payroll run. The default is OUTSIDE, so every existing loan keeps its way, and so does a loan the
--     release before this one writes, whatever its type says. Only a request of this release takes the default of its type.
--     loans.payout_run_id (new): the run whose payslip carries the loan. One column, so at most one run at a time. It stays after
--     the payment: it says with which run the loan was paid.
-- (2) loans_check_status (0036), replaced; every rule of before stays, and these are new:
--     - the way never changes once the loan is paid out, nor while a run carries the loan (CHECK);
--     - a run takes a loan or lets it go only while it is DRAFT or CALCULATED: what a sent, approved or locked run carries stays;
--     - a loan paid with a run is recorded as paid only when that run is LOCKED;
--     - the payment record of such a loan, and only of such a loan, can be emptied again (the payment of the salary was taken
--       back), and only while nothing was repaid. Another value in its place is refused as before.
-- (3) loan_events: kinds PAYOUT_SET_IN_RUN, PAYOUT_SET_OUTSIDE (the way was changed) and PAYOUT_UNDONE.
--
-- No existing row changes. The release before it neither reads nor writes the new columns; it cannot record a payment by hand for a
-- loan of this release that is paid with a run (CHECK, 23514), and it cannot delete a run that carries one (foreign key, 23503).
--
-- Written by claude-backend (card T-0279 S5; 0132 given by claude-orch), claude-db sign-off pending.

-- (1) ---------------------------------------------------------------------------------------------------------------

ALTER TABLE loans
    ADD COLUMN payout_way    text NOT NULL DEFAULT 'OUTSIDE' CHECK (payout_way IN ('IN_RUN', 'OUTSIDE')),
    ADD COLUMN payout_run_id uuid,
    ADD CONSTRAINT loans_payout_run_fk FOREIGN KEY (tenant_id, payout_run_id) REFERENCES payroll_runs (tenant_id, id),
    ADD CONSTRAINT loans_payout_run_way CHECK (payout_run_id IS NULL OR payout_way = 'IN_RUN'),
    ADD CONSTRAINT loans_payout_run_active CHECK (payout_run_id IS NULL OR status IN ('ACTIVE', 'COMPLETED')),
    ADD CONSTRAINT loans_paid_with_its_run CHECK (
        disbursed_on IS NULL OR payout_way = 'OUTSIDE' OR payout_run_id IS NOT NULL);
COMMENT ON COLUMN loans.payout_way IS
    'OUTSIDE = paid by hand and recorded (every loan from before 0132); IN_RUN = with his next payroll run (T-0279 S5).';
COMMENT ON COLUMN loans.payout_run_id IS
    'The payroll run whose payslip carries the loan, and after the payment the run it was paid with (T-0279 S5).';
CREATE INDEX loans_payout_run ON loans (tenant_id, payout_run_id) WHERE payout_run_id IS NOT NULL;

GRANT INSERT (payout_way) ON loans TO app_user, app_worker;
GRANT UPDATE (payout_way, payout_run_id) ON loans TO app_user, app_worker;

-- (2) ---------------------------------------------------------------------------------------------------------------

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
                           AND i.status IN ('DEDUCTED', 'SETTLED'))) THEN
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
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION loans_check_status() FROM PUBLIC;

-- (3) ---------------------------------------------------------------------------------------------------------------

ALTER TABLE loan_events
    DROP CONSTRAINT loan_events_kind_check,
    ADD CONSTRAINT loan_events_kind_check CHECK (kind IN (
        'DISBURSED', 'DISBURSEMENT_CORRECTED', 'SHIFTED', 'POSTPONED', 'RESCHEDULED', 'SETTLED_EARLY', 'CANCELLED',
        'CHANGE_REQUESTED', 'CHANGE_DECIDED', 'CHANGE_CLOSED', 'MONTH_SKIPPED', 'SKIP_UNDONE', 'AMOUNT_CHANGED',
        'PAYOUT_SET_IN_RUN', 'PAYOUT_SET_OUTSIDE', 'PAYOUT_UNDONE'));
