-- 0030 — T-0142: the employee side of a violation (Labour Law Arts. 71–72; saudi-labor-rules R-DP-03, R-DP-06).
--
-- (1) discipline_violations: `statement_due_on` (the last day of the employee's statement window, frozen at recording
--     from the company setting `discipline.statement_window_days`) and `recorded_by_membership_id` (who recorded it:
--     he never decides the employee's objection). Both written once at INSERT; NULL on rows recorded before 0030.
-- (2) discipline_violation_responses: one row per violation — the employee's written statement (before the decision)
--     and his acknowledgement of the decision. Each value is written once and never changes.
-- (3) discipline_objections: one written objection (grievance, Art. 72) per violation: SUBMITTED → ACCEPTED /
--     AMENDED / REJECTED (by a decider) or WITHDRAWN (by the employee). The text and deadlines never change; a decision
--     never changes; `unanswered_at` marks a passed answer deadline (never an automatic decision). `outcome_amount` is
--     the penalty money after the decision (ACCEPTED 0, AMENDED lower). Money deducted above it is refunded by payroll:
--     `refund_held` by the calculated run `refund_run_id`, `refunded_total` by locked runs (only grows).
-- Free text (statement, objection, decision reason) stays under RLS, is never logged and never enters a notification.
--
-- Written by claude-backend (card T-0142, 0030 reserved by claude-orch), claude-db sign-off. Additive.

-- discipline_violations -------------------------------------------------------------------------

ALTER TABLE discipline_violations
    ADD COLUMN statement_due_on          date,
    ADD COLUMN recorded_by_membership_id uuid,
    ADD CONSTRAINT discipline_violations_recorded_by_fk FOREIGN KEY (tenant_id, recorded_by_membership_id)
        REFERENCES user_memberships (tenant_id, id);

GRANT INSERT (statement_due_on, recorded_by_membership_id) ON discipline_violations TO app_user, app_worker;

-- discipline_violation_responses ----------------------------------------------------------------

CREATE TABLE discipline_violation_responses (
    id               uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id        uuid        NOT NULL REFERENCES tenants (id),
    violation_id     uuid        NOT NULL,
    employee_id      uuid        NOT NULL,
    -- The employee's written statement (his defence, Art. 71): free text, under RLS, never logged.
    statement        text        CHECK (char_length(statement) BETWEEN 1 AND 4000),
    statement_at     timestamptz,
    acknowledged_at  timestamptz,
    created_at       timestamptz NOT NULL DEFAULT now(),
    updated_at       timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, violation_id),
    CHECK ((statement IS NULL) = (statement_at IS NULL)),
    CONSTRAINT discipline_violation_responses_violation_fk FOREIGN KEY (tenant_id, violation_id)
        REFERENCES discipline_violations (tenant_id, id),
    CONSTRAINT discipline_violation_responses_employee_fk FOREIGN KEY (tenant_id, employee_id)
        REFERENCES employees (tenant_id, id)
);
CREATE TRIGGER discipline_violation_responses_updated_at BEFORE UPDATE ON discipline_violation_responses
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE discipline_violation_responses IS
    'Tenant-owned. The employee''s statement on a violation and his acknowledgement of the decision; written once (T-0142).';

CREATE FUNCTION discipline_violation_responses_check() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF (NEW.violation_id, NEW.employee_id) IS DISTINCT FROM (OLD.violation_id, OLD.employee_id)
       OR (OLD.statement IS NOT NULL
           AND (NEW.statement, NEW.statement_at) IS DISTINCT FROM (OLD.statement, OLD.statement_at))
       OR (OLD.acknowledged_at IS NOT NULL AND NEW.acknowledged_at IS DISTINCT FROM OLD.acknowledged_at) THEN
        RAISE EXCEPTION 'a statement or an acknowledgement cannot change' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION discipline_violation_responses_check() FROM PUBLIC;
CREATE TRIGGER discipline_violation_responses_check BEFORE UPDATE ON discipline_violation_responses
    FOR EACH ROW EXECUTE FUNCTION discipline_violation_responses_check();

-- discipline_objections -------------------------------------------------------------------------

CREATE TABLE discipline_objections (
    id                        uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                 uuid        NOT NULL REFERENCES tenants (id),
    violation_id              uuid        NOT NULL,
    employee_id               uuid        NOT NULL,
    filed_by_membership_id    uuid        NOT NULL,
    -- The written objection: free text, under RLS, never logged.
    text                      text        NOT NULL CHECK (char_length(text) BETWEEN 1 AND 4000),
    status                    text        NOT NULL DEFAULT 'SUBMITTED'
                                          CHECK (status IN ('SUBMITTED', 'ACCEPTED', 'AMENDED', 'REJECTED', 'WITHDRAWN')),
    -- The objection deadline it was filed against, and the company's answer deadline (Art. 72).
    objection_deadline        date        NOT NULL,
    answer_due_on             date        NOT NULL,
    submitted_at              timestamptz NOT NULL DEFAULT now(),
    unanswered_at             timestamptz,
    withdrawn_at              timestamptz,
    decided_at                timestamptz,
    decided_by_membership_id  uuid,
    -- The company's written answer: free text, under RLS, never logged.
    decision_reason           text        CHECK (char_length(decision_reason) BETWEEN 1 AND 2000),
    outcome_amount            bigint      CHECK (outcome_amount BETWEEN 0 AND 100000000000),
    refund_held               bigint      NOT NULL DEFAULT 0 CHECK (refund_held >= 0),
    refund_run_id             uuid,
    refunded_total            bigint      NOT NULL DEFAULT 0 CHECK (refunded_total >= 0),
    created_at                timestamptz NOT NULL DEFAULT now(),
    updated_at                timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    -- One objection per violation (a withdrawn one counts).
    UNIQUE (tenant_id, violation_id),
    CHECK ((status = 'WITHDRAWN') = (withdrawn_at IS NOT NULL)),
    CHECK ((status IN ('ACCEPTED', 'AMENDED', 'REJECTED')) = (decided_at IS NOT NULL)),
    CHECK ((status IN ('ACCEPTED', 'AMENDED', 'REJECTED')) = (decided_by_membership_id IS NOT NULL)),
    CHECK ((status IN ('ACCEPTED', 'AMENDED', 'REJECTED')) = (decision_reason IS NOT NULL)),
    CHECK ((status IN ('ACCEPTED', 'AMENDED')) = (outcome_amount IS NOT NULL)),
    CHECK (status <> 'ACCEPTED' OR outcome_amount = 0),
    CHECK (refund_held = 0 OR (refund_run_id IS NOT NULL AND status IN ('ACCEPTED', 'AMENDED'))),
    CONSTRAINT discipline_objections_violation_fk FOREIGN KEY (tenant_id, violation_id)
        REFERENCES discipline_violations (tenant_id, id),
    CONSTRAINT discipline_objections_employee_fk FOREIGN KEY (tenant_id, employee_id)
        REFERENCES employees (tenant_id, id),
    CONSTRAINT discipline_objections_filed_by_fk FOREIGN KEY (tenant_id, filed_by_membership_id)
        REFERENCES user_memberships (tenant_id, id),
    CONSTRAINT discipline_objections_decided_by_fk FOREIGN KEY (tenant_id, decided_by_membership_id)
        REFERENCES user_memberships (tenant_id, id),
    CONSTRAINT discipline_objections_refund_run_fk FOREIGN KEY (tenant_id, refund_run_id)
        REFERENCES payroll_runs (tenant_id, id)
);
CREATE INDEX discipline_objections_open ON discipline_objections (tenant_id, status, answer_due_on);
CREATE INDEX discipline_objections_employee ON discipline_objections (tenant_id, employee_id, submitted_at DESC);
CREATE INDEX discipline_objections_refund_run ON discipline_objections (tenant_id, refund_run_id)
    WHERE refund_run_id IS NOT NULL;
CREATE TRIGGER discipline_objections_updated_at BEFORE UPDATE ON discipline_objections
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE discipline_objections IS
    'Tenant-owned. The employee''s written objection to an approved penalty, its answer and the payroll refund (T-0142).';

-- SUBMITTED → ACCEPTED / AMENDED / REJECTED / WITHDRAWN; nothing else moves. The filing and the decision never change;
-- the unanswered mark is set once; refunds only grow.
CREATE FUNCTION discipline_objections_check() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF NEW.status IS DISTINCT FROM OLD.status
       AND NOT (OLD.status = 'SUBMITTED' AND NEW.status IN ('ACCEPTED', 'AMENDED', 'REJECTED', 'WITHDRAWN')) THEN
        RAISE EXCEPTION 'objection status cannot move from % to %', OLD.status, NEW.status USING ERRCODE = '23514';
    END IF;
    IF (NEW.violation_id, NEW.employee_id, NEW.filed_by_membership_id, NEW.text, NEW.objection_deadline,
        NEW.answer_due_on, NEW.submitted_at)
       IS DISTINCT FROM
       (OLD.violation_id, OLD.employee_id, OLD.filed_by_membership_id, OLD.text, OLD.objection_deadline,
        OLD.answer_due_on, OLD.submitted_at) THEN
        RAISE EXCEPTION 'a filed objection cannot change' USING ERRCODE = '23514';
    END IF;
    IF OLD.status <> 'SUBMITTED'
       AND (NEW.decided_at, NEW.decided_by_membership_id, NEW.decision_reason, NEW.outcome_amount, NEW.withdrawn_at)
           IS DISTINCT FROM
           (OLD.decided_at, OLD.decided_by_membership_id, OLD.decision_reason, OLD.outcome_amount, OLD.withdrawn_at) THEN
        RAISE EXCEPTION 'a closed objection cannot change its decision' USING ERRCODE = '23514';
    END IF;
    IF OLD.unanswered_at IS NOT NULL AND NEW.unanswered_at IS DISTINCT FROM OLD.unanswered_at THEN
        RAISE EXCEPTION 'the unanswered mark cannot change' USING ERRCODE = '23514';
    END IF;
    IF NEW.refunded_total < OLD.refunded_total THEN
        RAISE EXCEPTION 'a refunded amount cannot be undone' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION discipline_objections_check() FROM PUBLIC;
CREATE TRIGGER discipline_objections_check BEFORE UPDATE ON discipline_objections
    FOR EACH ROW EXECUTE FUNCTION discipline_objections_check();

-- RLS -------------------------------------------------------------------------------------------

ALTER TABLE discipline_violation_responses ENABLE ROW LEVEL SECURITY;
ALTER TABLE discipline_violation_responses FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON discipline_violation_responses
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE discipline_objections ENABLE ROW LEVEL SECURITY;
ALTER TABLE discipline_objections FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON discipline_objections
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- Grants ----------------------------------------------------------------------------------------
-- Nothing is deleted: a statement / acknowledgement is written once, an objection is closed by status.

GRANT SELECT ON discipline_violation_responses, discipline_objections TO app_user, app_worker;

GRANT INSERT (tenant_id, violation_id, employee_id, statement, statement_at, acknowledged_at)
    ON discipline_violation_responses TO app_user, app_worker;
GRANT UPDATE (statement, statement_at, acknowledged_at) ON discipline_violation_responses TO app_user, app_worker;

GRANT INSERT (tenant_id, violation_id, employee_id, filed_by_membership_id, text, objection_deadline, answer_due_on)
    ON discipline_objections TO app_user, app_worker;
GRANT UPDATE (status, unanswered_at, withdrawn_at, decided_at, decided_by_membership_id, decision_reason, outcome_amount,
              refund_held, refund_run_id, refunded_total)
    ON discipline_objections TO app_user, app_worker;

-- Permission catalog (global, no runtime grant): the code the discipline crate checks to decide an objection.
INSERT INTO permissions (code, module, description)
VALUES ('discipline.objection.decide', 'discipline',
        'Decide the objections of people in scope to approved penalties (never one''s own, never as the recorder)')
ON CONFLICT (code) DO NOTHING;
