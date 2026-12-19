-- 0063 — T-0150 slice 3: an unpaid salary goes with the next one (specs/ux/16-pay-the-month.md §6, moves 8 to 11).
--
-- The place of an amount (0056) gets one more state: CARRIED = not paid yet, and it will be paid together with a later
-- salary of the same legal entity. The later run and its payslips know nothing of it and nothing is calculated on it.
--
--   home_run_id   the run the amount goes with. NULL while that run was never sent for approval: until then it is the
--                 earliest later open run, whichever that is, so calculating, creating or deleting a run changes nothing
--                 here. Written when that run is sent. A run that was ever sent is never deleted (0058).
--
-- Paying a carried amount closes its CARRIED row (PAID) and opens a HANDED_OVER row with the same home; undoing that
-- payment opens a CARRIED row again. A payment is still written once and never changes, and the one open row per payslip
-- (0056) is still the one rule against paying twice: carried, or paid in its own month, or paid with the later one.
--
-- No row is changed. The code of the release before it works until the first salary is carried; then it cannot read
-- the payments of that run (a state it does not know).
--
-- Written by claude-backend (card T-0150; 0063 given by claude-orch, 0060 to 0062 belong to other cards), claude-db
-- sign-off pending.

-- (1) The place --------------------------------------------------------------------------------------------------------

ALTER TABLE payroll_salary_places
    ADD COLUMN home_run_id uuid,
    DROP CONSTRAINT payroll_salary_places_state,
    DROP CONSTRAINT payroll_salary_places_closed_as;
ALTER TABLE payroll_salary_places
    ADD CONSTRAINT payroll_salary_places_state CHECK (state IN ('HANDED_OVER', 'RECEIVED', 'NOT_RECEIVED', 'CARRIED')),
    -- A payment ends only by being undone. A carried amount is paid, taken back by HR, sent back because the employee is
    -- not in the later run, or moved on to a run after that one.
    ADD CONSTRAINT payroll_salary_places_closed_as CHECK (
        closed_as IS NULL
        OR (state = 'CARRIED' AND closed_as IN ('PAID', 'CARRY_UNDONE', 'NOT_IN_RUN', 'MOVED'))
        OR (state <> 'CARRIED' AND closed_as = 'UNDONE')),
    ADD CONSTRAINT payroll_salary_places_carried CHECK (
        state <> 'CARRIED'
        OR (paid_on IS NULL AND method IS NULL AND reference IS NULL AND method_reason IS NULL AND note IS NULL)),
    ADD CONSTRAINT payroll_salary_places_home CHECK (home_run_id <> run_id),
    ADD CONSTRAINT payroll_salary_places_home_fk FOREIGN KEY (tenant_id, home_run_id)
        REFERENCES payroll_runs (tenant_id, id);
-- What is paid with a run, also what a printed payslip of it says later. Also for the foreign key.
CREATE INDEX payroll_salary_places_home_idx ON payroll_salary_places (tenant_id, home_run_id)
    WHERE home_run_id IS NOT NULL;
COMMENT ON COLUMN payroll_salary_places.home_run_id IS
    'The later run this amount is paid with; NULL = paid in its own month, or carried and that run was not sent yet (T-0150).';
GRANT INSERT (home_run_id), UPDATE (home_run_id) ON payroll_salary_places TO app_user, app_worker;

-- The trigger of 0057 with the moves of slice 3. The moves between HANDED_OVER, RECEIVED and NOT_RECEIVED are unchanged.
CREATE OR REPLACE FUNCTION payroll_salary_places_check() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
DECLARE
    tracked     boolean;
    net         bigint;
    home_status text;
    home_fits   boolean;
    opened      CONSTANT text[] := ARRAY['state', 'receipt_via', 'closed_at', 'closed_as', 'home_run_id'];
BEGIN
    IF TG_OP = 'UPDATE' AND NEW IS NOT DISTINCT FROM OLD THEN
        RETURN NEW;
    END IF;
    IF NEW.home_run_id IS NOT NULL THEN
        SELECT h.status, h.legal_entity_id = r.legal_entity_id AND h.period_start > r.period_start
          INTO home_status, home_fits
        FROM payroll_runs h JOIN payroll_runs r ON r.tenant_id = h.tenant_id AND r.id = NEW.run_id
        WHERE h.tenant_id = NEW.tenant_id AND h.id = NEW.home_run_id;
        -- No such run in this company: the foreign key refuses the row.
        IF FOUND AND NOT home_fits THEN
            RAISE EXCEPTION 'a salary goes only with a later salary of the same legal entity' USING ERRCODE = '23514';
        END IF;
    END IF;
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
        IF NEW.state NOT IN ('HANDED_OVER', 'CARRIED') THEN
            RAISE EXCEPTION 'a place starts as handed over or carried' USING ERRCODE = '23514';
        END IF;
        -- With a home from the start: paid with that run, or carried again after such a payment was undone.
        IF home_status <> 'LOCKED' THEN
            RAISE EXCEPTION 'a salary is paid with a later run only after that run is locked' USING ERRCODE = '23514';
        END IF;
        RETURN NEW;
    END IF;
    -- A closed place is final, and what was paid, when and how never changes.
    IF OLD.closed_at IS NOT NULL OR (to_jsonb(NEW) - opened) IS DISTINCT FROM (to_jsonb(OLD) - opened) THEN
        RAISE EXCEPTION 'a recorded payment never changes: close it and record again' USING ERRCODE = '23514';
    END IF;
    IF OLD.state = 'CARRIED' THEN
        IF NEW.state <> 'CARRIED' OR NEW.receipt_via IS NOT NULL THEN
            RAISE EXCEPTION 'a carried salary is closed and then paid' USING ERRCODE = '23514';
        END IF;
        IF NEW.closed_at IS NULL THEN
            -- The run it goes with is sent for approval: from here the two belong together.
            IF OLD.home_run_id IS NOT NULL OR NEW.home_run_id IS NULL OR home_status <> 'CALCULATED' THEN
                RAISE EXCEPTION 'a carried salary joins a run once, when that run is sent' USING ERRCODE = '23514';
            END IF;
            RETURN NEW;
        END IF;
        IF NEW.home_run_id IS DISTINCT FROM OLD.home_run_id THEN
            RAISE EXCEPTION 'the run of a carried salary never changes' USING ERRCODE = '23514';
        END IF;
        -- Paid or moved on once its run is locked, taken back only while its run is open.
        IF NEW.closed_as IN ('PAID', 'MOVED') AND home_status IS DISTINCT FROM 'LOCKED'
           OR NEW.closed_as IN ('CARRY_UNDONE', 'NOT_IN_RUN') AND home_status NOT IN ('DRAFT', 'CALCULATED') THEN
            RAISE EXCEPTION 'a carried salary cannot end like this while its run is %', COALESCE(home_status, 'not sent')
                USING ERRCODE = '23514';
        END IF;
        RETURN NEW;
    END IF;
    IF NEW.home_run_id IS DISTINCT FROM OLD.home_run_id THEN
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

-- (2) The history ------------------------------------------------------------------------------------------------------

-- NOT_IN_RUN is the one step without a person: sending the later run sends the amount back to its own month, because the
-- employee has no payslip in that run.
ALTER TABLE payroll_payment_events
    ALTER COLUMN by_membership_id DROP NOT NULL,
    DROP CONSTRAINT payroll_payment_events_kind,
    DROP CONSTRAINT payroll_payment_events_reason;
ALTER TABLE payroll_payment_events
    ADD CONSTRAINT payroll_payment_events_kind CHECK (
        kind IN ('RECORDED', 'UNDONE', 'RECEIVED', 'NOT_RECEIVED', 'RECEIPT_UNDONE', 'CARRIED', 'CARRY_UNDONE', 'NOT_IN_RUN')),
    ADD CONSTRAINT payroll_payment_events_reason CHECK (
        kind NOT IN ('UNDONE', 'RECEIPT_UNDONE', 'CARRIED', 'CARRY_UNDONE') OR reason IS NOT NULL),
    ADD CONSTRAINT payroll_payment_events_by CHECK ((by_membership_id IS NULL) = (kind = 'NOT_IN_RUN'));
