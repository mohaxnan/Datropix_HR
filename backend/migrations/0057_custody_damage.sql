-- 0057 — T-0154 part B3: damaged, lost and incomplete custody items, and custody settled at the exit
--        (spec ux/13 §16, §17, §20.2).
--
-- (1) custody_damage_cases (new): one case per assignment, opened by HR after the return. A person decides it with a
--     reason; a charge may be objected to once, inside the objection window. Payroll takes a PAYROLL charge from
--     `deduct_month` on (held_amount / payroll_run_id while a run is open, deducted_total once it is locked).
-- (2) custody_assignments: status SETTLED with `settled_as` / `settled_on`: an item that did not come back and was
--     charged or waived on the confirmed end-of-service settlement. Before, it stayed OPEN for ever.
-- (3) custody_requests: why HR closed an approved request; the employee is told and reads it there.
-- (4) indexes of review d486-1: requests over all statuses, assets by type, assignments by request.
-- (5) permission `custody.damage.manage`.
-- Texts stay under RLS, are never logged and never enter a notification. Money: integer halalas.
--
-- Written by claude-backend (card T-0154 B3), claude-db sign-off pending.

CREATE TABLE custody_damage_cases (
    id                        uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                 uuid        NOT NULL REFERENCES tenants (id),
    assignment_id             uuid        NOT NULL,
    -- Of the assignment; kept here for payroll and the lists.
    employee_id               uuid        NOT NULL,
    cause                     text        NOT NULL CHECK (cause IN ('DAMAGED', 'LOST', 'ACCESSORIES_MISSING')),
    description               text        NOT NULL CHECK (char_length(description) BETWEEN 10 AND 1000),
    estimated_cost            bigint      NOT NULL CHECK (estimated_cost BETWEEN 1 AND 1000000000),
    status                    text        NOT NULL DEFAULT 'OPEN'
                                          CHECK (status IN ('OPEN', 'CHARGED', 'NOT_CHARGED', 'RECOVERED', 'WAIVED')),
    opened_by_membership_id   uuid        NOT NULL,
    -- The decision, always of a person.
    decided_at                timestamptz,
    decided_by_membership_id  uuid,
    decision_reason           text        CHECK (char_length(decision_reason) BETWEEN 1 AND 1000),
    charge_amount             bigint      CHECK (charge_amount BETWEEN 1 AND estimated_cost),
    recovery                  text        CHECK (recovery IN ('PAYROLL', 'DIRECT')),
    objection_deadline        date,
    -- What he still has to pay in all: the charge, less after an answered objection.
    due_amount                bigint      CHECK (due_amount BETWEEN 0 AND charge_amount),
    -- The employee's objection, one per case.
    objection_status          text        CHECK (objection_status IN ('SUBMITTED', 'WITHDRAWN', 'ACCEPTED', 'REDUCED',
                                                                      'REJECTED')),
    objection_text            text        CHECK (char_length(objection_text) BETWEEN 1 AND 1000),
    objected_at               timestamptz,
    answered_at               timestamptz,
    answered_by_membership_id uuid,
    answer_reason             text        CHECK (char_length(answer_reason) BETWEEN 1 AND 1000),
    -- Payroll: the first month that may deduct, what locked runs deducted, what an open run holds.
    deduct_month              date        CHECK (extract(day FROM deduct_month) = 1),
    deducted_total            bigint      NOT NULL DEFAULT 0 CHECK (deducted_total >= 0),
    held_amount               bigint      NOT NULL DEFAULT 0 CHECK (held_amount >= 0),
    payroll_run_id            uuid,
    -- A payment made outside payroll closes the case.
    paid_amount               bigint      CHECK (paid_amount > 0),
    paid_on                   date,
    payment_reference         text        CHECK (char_length(payment_reference) BETWEEN 1 AND 60),
    waive_reason              text        CHECK (char_length(waive_reason) BETWEEN 1 AND 1000),
    closed_at                 timestamptz,
    -- Who closed it; NULL when payroll deducted the rest.
    closed_by_membership_id   uuid,
    created_at                timestamptz NOT NULL DEFAULT now(),
    updated_at                timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, assignment_id),
    CONSTRAINT custody_damage_cases_assignment_fk FOREIGN KEY (tenant_id, assignment_id)
        REFERENCES custody_assignments (tenant_id, id),
    CONSTRAINT custody_damage_cases_employee_fk FOREIGN KEY (tenant_id, employee_id)
        REFERENCES employees (tenant_id, id),
    CONSTRAINT custody_damage_cases_opened_by_fk FOREIGN KEY (tenant_id, opened_by_membership_id)
        REFERENCES user_memberships (tenant_id, id),
    CONSTRAINT custody_damage_cases_decided_by_fk FOREIGN KEY (tenant_id, decided_by_membership_id)
        REFERENCES user_memberships (tenant_id, id),
    CONSTRAINT custody_damage_cases_answered_by_fk FOREIGN KEY (tenant_id, answered_by_membership_id)
        REFERENCES user_memberships (tenant_id, id),
    CONSTRAINT custody_damage_cases_closed_by_fk FOREIGN KEY (tenant_id, closed_by_membership_id)
        REFERENCES user_memberships (tenant_id, id),
    CONSTRAINT custody_damage_cases_run_fk FOREIGN KEY (tenant_id, payroll_run_id)
        REFERENCES payroll_runs (tenant_id, id),
    CONSTRAINT custody_damage_cases_decided CHECK (
        (status = 'OPEN') = (decided_at IS NULL)
        AND (decided_at IS NULL) = (decided_by_membership_id IS NULL)
        AND (decided_at IS NULL) = (decision_reason IS NULL)),
    CONSTRAINT custody_damage_cases_charge CHECK (
        (charge_amount IS NULL) = (recovery IS NULL)
        AND (charge_amount IS NULL) = (due_amount IS NULL)
        AND (charge_amount IS NULL) = (objection_deadline IS NULL)
        AND (charge_amount IS NULL OR decided_at IS NOT NULL)
        AND (status NOT IN ('CHARGED', 'RECOVERED', 'WAIVED') OR charge_amount IS NOT NULL)
        AND (deduct_month IS NULL OR recovery = 'PAYROLL')),
    CONSTRAINT custody_damage_cases_objection CHECK (
        (objection_status IS NULL) = (objected_at IS NULL)
        AND (objection_status IS NULL) = (objection_text IS NULL)
        AND (objection_status IS NULL OR charge_amount IS NOT NULL)
        AND (coalesce(objection_status IN ('ACCEPTED', 'REDUCED', 'REJECTED'), false)) = (answered_at IS NOT NULL)
        AND (answered_at IS NULL) = (answered_by_membership_id IS NULL)
        AND (answered_at IS NULL) = (answer_reason IS NULL)),
    -- Nothing is held while an objection waits for its answer, and never more than is due.
    CONSTRAINT custody_damage_cases_held CHECK (
        (payroll_run_id IS NULL) = (held_amount = 0)
        AND (held_amount = 0 OR (status = 'CHARGED' AND recovery = 'PAYROLL'
                                 AND objection_status IS DISTINCT FROM 'SUBMITTED'))
        AND deducted_total + held_amount + coalesce(paid_amount, 0) <= coalesce(due_amount, 0)),
    CONSTRAINT custody_damage_cases_closed CHECK (
        (status IN ('NOT_CHARGED', 'RECOVERED', 'WAIVED')) = (closed_at IS NOT NULL)
        AND (closed_by_membership_id IS NULL OR closed_at IS NOT NULL)
        AND (status = 'WAIVED') = (waive_reason IS NOT NULL)
        AND (paid_amount IS NULL) = (paid_on IS NULL)
        AND (paid_amount IS NULL OR status = 'RECOVERED')
        AND (payment_reference IS NULL OR paid_amount IS NOT NULL)
        AND (status <> 'RECOVERED' OR deducted_total + coalesce(paid_amount, 0) = due_amount))
);
CREATE INDEX custody_damage_cases_employee ON custody_damage_cases (tenant_id, employee_id, created_at);
CREATE INDEX custody_damage_cases_created ON custody_damage_cases (tenant_id, created_at, id);
CREATE INDEX custody_damage_cases_due ON custody_damage_cases (tenant_id, employee_id, deduct_month)
    WHERE status = 'CHARGED' AND recovery = 'PAYROLL';
CREATE INDEX custody_damage_cases_run ON custody_damage_cases (tenant_id, payroll_run_id) WHERE payroll_run_id IS NOT NULL;
CREATE TRIGGER custody_damage_cases_updated_at BEFORE UPDATE ON custody_damage_cases
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE custody_damage_cases IS
    'Tenant-owned. A damaged, lost or incomplete custody item: decision, objection and recovery (T-0154).';

-- OPEN → CHARGED / NOT_CHARGED; CHARGED → RECOVERED / WAIVED, or NOT_CHARGED when the objection is accepted. A closed
-- case never changes; a decision and an objection never change once written; money only moves one way.
CREATE FUNCTION custody_damage_cases_check() RETURNS trigger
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
            NEW.charge_amount, NEW.recovery, NEW.objection_deadline)
       IS DISTINCT FROM (OLD.description, OLD.estimated_cost, OLD.decided_at, OLD.decided_by_membership_id,
            OLD.decision_reason, OLD.charge_amount, OLD.recovery, OLD.objection_deadline) THEN
        RAISE EXCEPTION 'a decided damage case keeps its decision' USING ERRCODE = '23514';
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
CREATE TRIGGER custody_damage_cases_check BEFORE UPDATE ON custody_damage_cases
    FOR EACH ROW EXECUTE FUNCTION custody_damage_cases_check();

ALTER TABLE custody_damage_cases ENABLE ROW LEVEL SECURITY;
ALTER TABLE custody_damage_cases FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON custody_damage_cases
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

GRANT SELECT ON custody_damage_cases TO app_user, app_worker;
GRANT INSERT (tenant_id, assignment_id, employee_id, cause, description, estimated_cost, opened_by_membership_id)
    ON custody_damage_cases TO app_user, app_worker;
GRANT UPDATE (description, estimated_cost, status, decided_at, decided_by_membership_id, decision_reason, charge_amount,
              recovery, objection_deadline, due_amount, objection_status, objection_text, objected_at, answered_at,
              answered_by_membership_id, answer_reason, deduct_month, deducted_total, held_amount, payroll_run_id,
              paid_amount, paid_on, payment_reference, waive_reason, closed_at, closed_by_membership_id)
    ON custody_damage_cases TO app_user, app_worker;

-- Custody settled at the exit -------------------------------------------------------------------

ALTER TABLE custody_assignments DROP CONSTRAINT custody_assignments_status_check;
ALTER TABLE custody_assignments
    ADD CONSTRAINT custody_assignments_status_check CHECK (status IN ('OPEN', 'RETURNED', 'CANCELLED', 'SETTLED')),
    ADD COLUMN settled_as text CHECK (settled_as IN ('CHARGED', 'WAIVED')),
    ADD COLUMN settled_on date,
    ADD CONSTRAINT custody_assignments_settled CHECK (
        (status = 'SETTLED') = (settled_as IS NOT NULL) AND (settled_as IS NULL) = (settled_on IS NULL));
GRANT UPDATE (settled_as, settled_on) ON custody_assignments TO app_user, app_worker;

-- Why an approved request was closed ---------------------------------------------------------------

ALTER TABLE custody_requests
    ADD COLUMN close_reason text,
    ADD CONSTRAINT custody_requests_close_reason CHECK (
        close_reason IS NULL OR (status = 'CANCELLED' AND char_length(close_reason) BETWEEN 1 AND 300));
GRANT UPDATE (close_reason) ON custody_requests TO app_user, app_worker;

-- Review d486-1 ---------------------------------------------------------------------------------

CREATE INDEX custody_requests_created ON custody_requests (tenant_id, created_at, id);
CREATE INDEX custody_assets_type ON custody_assets (tenant_id, type_id) WHERE type_id IS NOT NULL;
CREATE INDEX custody_assignments_request ON custody_assignments (tenant_id, request_id) WHERE request_id IS NOT NULL;

INSERT INTO permissions (code, module, description)
VALUES ('custody.damage.manage', 'custody', 'Decide what a damaged or lost custody item costs the employee')
ON CONFLICT (code) DO NOTHING;
