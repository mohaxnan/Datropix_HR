-- 0142 — T-0279 S3: the guarantors of a loan, and what is added to a loan after its request was sent.
--
-- (1) loans.guarantor_names (new): the names of the guarantors as written with the request, in one text. Not linked to employees.
--     loans.payout_due_on (new): the day a loan paid by hand is to be paid. Read only while the way is OUTSIDE.
-- (2) loans_check_status (0132), replaced; every rule of before stays, and one is new: the guarantors and the description (note)
--     never change after the request is sent, for any database user.
-- (3) loan_additions (new): one row per text added to the guarantors or the description later, with who and when. Insert only.
-- (4) loan_events.installment_before / installment_after (new): what a month took before and after a new plan or an early payment.
--
-- (5) loan_events: kind PAYOUT_DUE_CHANGED with due_before / due_after (new): another due date of a payout by hand.
--
-- No existing row changes: a loan from before has no guarantors and no due date, an event from before has no such amounts. Expand only: the release
-- before it neither reads nor writes the new columns, and it never changed a note. No new permission.
--
-- Written by claude-backend (card T-0279 S3; 0142 given by claude-orch). The claude-db sign-off and the sha256 of this file are in AREA.md.

-- (1) ---------------------------------------------------------------------------------------------------------------

ALTER TABLE loans
    ADD COLUMN guarantor_names text CHECK (char_length(guarantor_names) BETWEEN 1 AND 500);
COMMENT ON COLUMN loans.guarantor_names IS
    'Names of the guarantors as sent with the request; never changed, added to in loan_additions (T-0279 S3). Personal data, never logged.';

ALTER TABLE loans ADD COLUMN payout_due_on date;
COMMENT ON COLUMN loans.payout_due_on IS
    'The day a loan paid by hand is to be paid (T-0279 S3); NULL = not stated. Of no meaning while payout_way is IN_RUN.';

GRANT INSERT (guarantor_names) ON loans TO app_user, app_worker;
GRANT UPDATE (payout_due_on) ON loans TO app_user, app_worker;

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
    IF (NEW.guarantor_names, NEW.note) IS DISTINCT FROM (OLD.guarantor_names, OLD.note) THEN
        RAISE EXCEPTION 'the guarantors and the description of a loan are only added to' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION loans_check_status() FROM PUBLIC;

-- (3) ---------------------------------------------------------------------------------------------------------------

CREATE TABLE loan_additions (
    id                      uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id               uuid        NOT NULL REFERENCES tenants (id),
    loan_id                 uuid        NOT NULL,
    field                   text        NOT NULL CHECK (field IN ('GUARANTORS', 'DESCRIPTION')),
    -- Free text, names of people among it: under RLS, never logged.
    body                    text        NOT NULL CHECK (char_length(body) BETWEEN 1 AND 500),
    added_by_membership_id  uuid        NOT NULL,
    created_at              timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT loan_additions_loan_fk FOREIGN KEY (tenant_id, loan_id) REFERENCES loans (tenant_id, id),
    CONSTRAINT loan_additions_added_by_fk FOREIGN KEY (tenant_id, added_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
CREATE INDEX loan_additions_loan ON loan_additions (tenant_id, loan_id, created_at);
COMMENT ON TABLE loan_additions IS
    'Tenant-owned. What was added to the guarantors or the description of a loan after its request was sent; insert-only (T-0279 S3).';

ALTER TABLE loan_additions ENABLE ROW LEVEL SECURITY;
ALTER TABLE loan_additions FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON loan_additions
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- No UPDATE and no DELETE. Only the API writes it.
GRANT SELECT ON loan_additions TO app_user, app_worker;
GRANT INSERT (tenant_id, loan_id, field, body, added_by_membership_id) ON loan_additions TO app_user;

-- (4) ---------------------------------------------------------------------------------------------------------------

ALTER TABLE loan_events
    ADD COLUMN installment_before bigint CHECK (installment_before BETWEEN 1 AND 100000000000),
    ADD COLUMN installment_after  bigint CHECK (installment_after BETWEEN 1 AND 100000000000),
    ADD CONSTRAINT loan_events_installment_amounts CHECK (
        kind IN ('RESCHEDULED', 'SETTLED_EARLY') OR num_nonnulls(installment_before, installment_after) = 0);
COMMENT ON COLUMN loan_events.installment_before IS
    'RESCHEDULED and SETTLED_EARLY: what most open months took before, in halalas (T-0279 S3). NULL for an event from before 0142.';
COMMENT ON COLUMN loan_events.installment_after IS
    'The same after it. NULL when no open installment is left.';

-- The worker applies approved change requests, so it writes them as the API does.
GRANT INSERT (installment_before, installment_after) ON loan_events TO app_user, app_worker;

-- (5) ---------------------------------------------------------------------------------------------------------------

ALTER TABLE loan_events
    DROP CONSTRAINT loan_events_kind_check,
    ADD CONSTRAINT loan_events_kind_check CHECK (kind IN (
        'DISBURSED', 'DISBURSEMENT_CORRECTED', 'SHIFTED', 'POSTPONED', 'RESCHEDULED', 'SETTLED_EARLY', 'CANCELLED',
        'CHANGE_REQUESTED', 'CHANGE_DECIDED', 'CHANGE_CLOSED', 'MONTH_SKIPPED', 'SKIP_UNDONE', 'AMOUNT_CHANGED',
        'PAYOUT_SET_IN_RUN', 'PAYOUT_SET_OUTSIDE', 'PAYOUT_UNDONE', 'PAYOUT_DUE_CHANGED')),
    ADD COLUMN due_before date,
    ADD COLUMN due_after  date,
    -- One of the two can be missing (no date before, none any more), never both, and they differ. No other kind has them.
    ADD CONSTRAINT loan_events_due_dates CHECK (
        CASE WHEN kind = 'PAYOUT_DUE_CHANGED' THEN due_before IS DISTINCT FROM due_after
             ELSE num_nonnulls(due_before, due_after) = 0 END);
COMMENT ON COLUMN loan_events.due_before IS
    'PAYOUT_DUE_CHANGED: the due date of the payout by hand before the change; NULL = there was none (T-0279 S3).';
COMMENT ON COLUMN loan_events.due_after IS
    'PAYOUT_DUE_CHANGED: the due date after the change; NULL = none any more.';

-- One statement writes every event, for both roles.
GRANT INSERT (due_before, due_after) ON loan_events TO app_user, app_worker;
