-- 0062 — T-0154: the time to object to a custody charge starts when the employee was told (rules R-DD-03, R-DD-08).
--
-- (1) custody_damage_cases: the day he was told, how, and who recorded it (NULL = he opened the case himself), and
--     the last day for the labour court. `objection_deadline` (the last day inside the company) is written with them;
--     until then it is empty and payroll takes nothing.
-- (2) the CHECK of 0059 that tied the deadline to the decision, and the trigger that froze it there. A case decided
--     before this file keeps its old deadline, but counts as not told: its days are written anew when he is told.
-- No row changes here, no new table, no new permission.
--
-- Written by claude-backend (card T-0154), claude-db sign-off pending.

ALTER TABLE custody_damage_cases
    ADD COLUMN told_on                    date,
    ADD COLUMN told_via                   text CHECK (told_via IN ('OPENED', 'SIGNED_PAPER', 'REGISTERED_MAIL', 'EMAIL')),
    ADD COLUMN told_recorded_by_membership_id uuid,
    ADD COLUMN court_deadline             date,
    DROP CONSTRAINT custody_damage_cases_charge,
    ADD CONSTRAINT custody_damage_cases_charge CHECK (
        (charge_amount IS NULL) = (recovery IS NULL)
        AND (charge_amount IS NULL) = (due_amount IS NULL)
        AND (charge_amount IS NOT NULL OR objection_deadline IS NULL)
        AND (charge_amount IS NULL OR decided_at IS NOT NULL)
        AND (status NOT IN ('CHARGED', 'RECOVERED', 'WAIVED') OR charge_amount IS NOT NULL)
        AND (deduct_month IS NULL OR recovery = 'PAYROLL')),
    ADD CONSTRAINT custody_damage_cases_told CHECK (
        (told_on IS NULL) = (told_via IS NULL)
        AND (told_on IS NULL) = (court_deadline IS NULL)
        AND (told_on IS NULL OR (charge_amount IS NOT NULL AND objection_deadline >= court_deadline
                                 AND court_deadline > told_on))
        AND (told_recorded_by_membership_id IS NULL) = (told_via IS NULL OR told_via = 'OPENED')),
    ADD CONSTRAINT custody_damage_cases_told_by_fk FOREIGN KEY (tenant_id, told_recorded_by_membership_id)
        REFERENCES user_memberships (tenant_id, id);
COMMENT ON COLUMN custody_damage_cases.told_on IS
    'The day the employee was told of the charge; the time to object starts here. NULL = not told, nothing is deducted.';

-- As in 0059, but the deadline is written when he is told (once), and what was recorded about it never changes.
CREATE OR REPLACE FUNCTION custody_damage_cases_check() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF OLD.status IN ('NOT_CHARGED', 'RECOVERED', 'WAIVED') THEN
        RAISE EXCEPTION 'a closed damage case cannot change' USING ERRCODE = '23514';
    END IF;
    IF NEW.status IS DISTINCT FROM OLD.status AND NOT (
           (OLD.status = 'OPEN' AND NEW.status IN ('CHARGED', 'NOT_CHARGED'))
        OR (OLD.status = 'CHARGED' AND NEW.status IN ('RECOVERED', 'WAIVED'))
        OR (OLD.status = 'CHARGED' AND NEW.status = 'NOT_CHARGED' AND NEW.objection_status = 'ACCEPTED')) THEN
        RAISE EXCEPTION 'damage case status cannot move from % to %', OLD.status, NEW.status USING ERRCODE = '23514';
    END IF;
    IF (NEW.assignment_id, NEW.employee_id, NEW.cause, NEW.opened_by_membership_id)
       IS DISTINCT FROM (OLD.assignment_id, OLD.employee_id, OLD.cause, OLD.opened_by_membership_id) THEN
        RAISE EXCEPTION 'a damage case stays with its assignment' USING ERRCODE = '23514';
    END IF;
    IF OLD.decided_at IS NOT NULL
       AND (NEW.description, NEW.estimated_cost, NEW.decided_at, NEW.decided_by_membership_id, NEW.decision_reason,
            NEW.charge_amount, NEW.recovery)
       IS DISTINCT FROM (OLD.description, OLD.estimated_cost, OLD.decided_at, OLD.decided_by_membership_id,
            OLD.decision_reason, OLD.charge_amount, OLD.recovery) THEN
        RAISE EXCEPTION 'a decided damage case keeps its decision' USING ERRCODE = '23514';
    END IF;
    IF OLD.told_on IS NOT NULL
       AND (NEW.told_on, NEW.told_via, NEW.told_recorded_by_membership_id, NEW.court_deadline, NEW.objection_deadline)
       IS DISTINCT FROM (OLD.told_on, OLD.told_via, OLD.told_recorded_by_membership_id, OLD.court_deadline,
            OLD.objection_deadline) THEN
        RAISE EXCEPTION 'the day the employee was told cannot change' USING ERRCODE = '23514';
    END IF;
    IF OLD.decided_at IS NOT NULL AND NEW.told_on IS NULL
       AND NEW.objection_deadline IS DISTINCT FROM OLD.objection_deadline THEN
        RAISE EXCEPTION 'the last day to object is written when the employee is told' USING ERRCODE = '23514';
    END IF;
    IF NEW.due_amount > OLD.due_amount OR NEW.deducted_total < OLD.deducted_total THEN
        RAISE EXCEPTION 'a charge never grows and a deduction is never undone' USING ERRCODE = '23514';
    END IF;
    IF OLD.objection_status IS NOT NULL
       AND ((NEW.objection_text, NEW.objected_at) IS DISTINCT FROM (OLD.objection_text, OLD.objected_at)
            OR (OLD.objection_status <> 'SUBMITTED'
                AND (NEW.objection_status, NEW.answered_at, NEW.answered_by_membership_id, NEW.answer_reason)
                IS DISTINCT FROM (OLD.objection_status, OLD.answered_at, OLD.answered_by_membership_id, OLD.answer_reason))) THEN
        RAISE EXCEPTION 'an objection and its answer cannot change' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION custody_damage_cases_check() FROM PUBLIC;

GRANT UPDATE (told_on, told_via, told_recorded_by_membership_id, court_deadline) ON custody_damage_cases
    TO app_user, app_worker;
