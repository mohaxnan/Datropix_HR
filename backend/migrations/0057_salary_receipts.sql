-- 0057 — T-0150 slice 2: did the salary arrive? (specs/ux/16-pay-the-month.md §5, moves 3 to 7).
--
-- A handed-over amount is answered: the employee says it arrived or it did not, or HR records the sheet he signed.
-- The answer is a state of the same place (0056) and an event; date of the sheet and note of the employee are on the event,
-- so the history keeps them when an answer is taken back. The payment itself never changes.
--
-- A sheet never silences the employee: he may say "not received" also after HR recorded one, and a sheet that is taken
-- back never hides what he said.
--
-- No row is changed. The code of the release before it works until the first answer is stored; then it cannot read the
-- payments of that run (a state it does not know).
--
-- Written by claude-backend (card T-0150; 0057 given by claude-orch, 0058 before the merge), checked by claude-security
-- 2026-12-17 (SQL hash fb96afa49cdc94ae).

-- (1) The answer on the place ----------------------------------------------------------------------------------------

ALTER TABLE payroll_salary_places
    ADD COLUMN receipt_via text CHECK (receipt_via IN ('EMPLOYEE', 'SIGNED_SHEET')),
    DROP CONSTRAINT payroll_salary_places_state,
    DROP CONSTRAINT payroll_salary_places_payment;
ALTER TABLE payroll_salary_places
    ADD CONSTRAINT payroll_salary_places_state CHECK (state IN ('HANDED_OVER', 'RECEIVED', 'NOT_RECEIVED')),
    -- As in 0056, for every state in which the money was given or sent.
    ADD CONSTRAINT payroll_salary_places_payment CHECK (
        state NOT IN ('HANDED_OVER', 'RECEIVED', 'NOT_RECEIVED')
        OR (paid_on IS NOT NULL AND method IS NOT NULL
            AND (method = 'CASH' OR reference IS NOT NULL)
            AND (method = 'BANK_TRANSFER' OR method_reason IS NOT NULL))),
    -- Who says that it arrived is always known.
    ADD CONSTRAINT payroll_salary_places_receipt CHECK ((state = 'RECEIVED') = (receipt_via IS NOT NULL));
COMMENT ON COLUMN payroll_salary_places.receipt_via IS
    'RECEIVED only: the employee confirmed it himself, or HR recorded the sheet he signed (T-0150).';
GRANT UPDATE (state, receipt_via) ON payroll_salary_places TO app_user, app_worker;

-- The trigger of 0056 with the moves of slice 2. The part for INSERT is unchanged, but for the state: a place starts
-- handed over.
CREATE OR REPLACE FUNCTION payroll_salary_places_check() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
DECLARE
    tracked boolean;
    net     bigint;
    opened  CONSTANT text[] := ARRAY['state', 'receipt_via', 'closed_at', 'closed_as'];
BEGIN
    IF TG_OP = 'INSERT' THEN
        SELECT r.payments_tracked, p.net_amount INTO tracked, net
        FROM payroll_payslips p JOIN payroll_runs r ON r.tenant_id = p.tenant_id AND r.id = p.run_id
        WHERE p.tenant_id = NEW.tenant_id AND p.run_id = NEW.run_id AND p.employee_id = NEW.employee_id;
        -- No such payslip in this company: the foreign key (or RLS) refuses the row.
        IF FOUND AND NOT tracked THEN
            RAISE EXCEPTION 'payments are recorded only for a locked payroll run that is tracked' USING ERRCODE = '23514';
        END IF;
        IF FOUND AND net <> NEW.amount THEN
            RAISE EXCEPTION 'a salary is paid whole: the amount is the net pay of the payslip' USING ERRCODE = '23514';
        END IF;
        IF NEW.state <> 'HANDED_OVER' THEN
            RAISE EXCEPTION 'a payment starts as handed over' USING ERRCODE = '23514';
        END IF;
        RETURN NEW;
    END IF;
    IF NEW IS NOT DISTINCT FROM OLD THEN
        RETURN NEW;
    END IF;
    -- A closed place is final, and what was paid, when and how never changes.
    IF OLD.closed_at IS NOT NULL OR (to_jsonb(NEW) - opened) IS DISTINCT FROM (to_jsonb(OLD) - opened) THEN
        RAISE EXCEPTION 'a recorded payment never changes: close it and record again' USING ERRCODE = '23514';
    END IF;
    IF NEW.closed_at IS NOT NULL THEN
        -- Undone as it is. A received salary is not undone: the employee's word stands, a signed sheet is taken back first.
        IF OLD.state = 'RECEIVED' OR (NEW.state, NEW.receipt_via) IS DISTINCT FROM (OLD.state, OLD.receipt_via) THEN
            RAISE EXCEPTION 'a received salary cannot be undone' USING ERRCODE = '23514';
        END IF;
        RETURN NEW;
    END IF;
    IF NOT (
           (OLD.state = 'HANDED_OVER' AND NEW.state IN ('RECEIVED', 'NOT_RECEIVED'))
        OR (OLD.state = 'NOT_RECEIVED' AND NEW.state = 'RECEIVED')
        OR (OLD.state = 'RECEIVED' AND OLD.receipt_via = 'SIGNED_SHEET' AND NEW.state IN ('HANDED_OVER', 'NOT_RECEIVED'))) THEN
        RAISE EXCEPTION 'a salary payment cannot move from % to %', OLD.state, NEW.state USING ERRCODE = '23514';
    END IF;
    -- A sheet taken back does not turn his "not received" into "paid". The other way is always open: it is also his
    -- objection to a sheet, and then his event is written after this row.
    IF OLD.state = 'RECEIVED' AND NEW.state = 'HANDED_OVER' AND EXISTS (
        SELECT 1 FROM payroll_payment_events e
        WHERE e.tenant_id = NEW.tenant_id AND e.run_id = NEW.run_id AND e.employee_id = NEW.employee_id
          AND e.place_id = NEW.id AND e.kind = 'NOT_RECEIVED') THEN
        RAISE EXCEPTION 'the employee said of this payment that nothing arrived' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION payroll_salary_places_check() FROM PUBLIC;

-- (2) The answer in the history --------------------------------------------------------------------------------------

ALTER TABLE payroll_payment_events
    -- The day the employee signed the sheet.
    ADD COLUMN received_on date,
    -- What the employee wrote with "not received". Free text: under RLS, never logged, never in an audit row or a notice.
    ADD COLUMN note text CHECK (char_length(note) BETWEEN 1 AND 300),
    DROP CONSTRAINT payroll_payment_events_kind,
    DROP CONSTRAINT payroll_payment_events_reason;
ALTER TABLE payroll_payment_events
    ADD CONSTRAINT payroll_payment_events_kind CHECK (
        kind IN ('RECORDED', 'UNDONE', 'RECEIVED', 'NOT_RECEIVED', 'RECEIPT_UNDONE')),
    ADD CONSTRAINT payroll_payment_events_reason CHECK (kind NOT IN ('UNDONE', 'RECEIPT_UNDONE') OR reason IS NOT NULL),
    ADD CONSTRAINT payroll_payment_events_received_on CHECK (received_on IS NULL OR kind = 'RECEIVED'),
    ADD CONSTRAINT payroll_payment_events_note CHECK (note IS NULL OR kind = 'NOT_RECEIVED');
GRANT INSERT (received_on, note) ON payroll_payment_events TO app_user, app_worker;

-- One payment is recorded once (d509-1): two such events would show the person twice and double his amount in the sums.
-- Also the index of the steps of one place.
CREATE UNIQUE INDEX payroll_payment_events_recorded ON payroll_payment_events (tenant_id, place_id)
    WHERE kind = 'RECORDED';
