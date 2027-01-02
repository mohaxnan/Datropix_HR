-- 0175 — T-0290: the final settlement takes the attendance differences of a leaver whom no later run covers.
--
-- (1) eos_settlements: `attendance_to_pay` and `attendance_to_take`, the sums of the differences that this settlement pays and takes. The
--     rule of the net counts them, and a sent settlement cannot change them. Each difference with its day, cause and amount stands in
--     `calculation`, which is frozen with them.
-- (2) payroll_settlement_differences (new): what a settlement does with one difference (`time_sheet_differences`).
--     TAKE: it pays or takes it, with the overtime HR accepted when some was waiting. LEAVE_OUT: it does not, with a reason.
--     A row in a DRAFT is only a choice. `claimed_at` is set when the settlement is sent: from then on no payroll run takes the difference
--     and nobody decides it on its sheet. Back to DRAFT empties it again. Another choice ends the row (`ended_at`) and keeps it; so
--     does cancelling the settlement, by a trigger. At most one row of a difference stands, so it is in one settlement only.
--     This is a claim, not the decision: at the confirmation `time_sheet_differences` gets its final status as before (SETTLED_OUTSIDE, or
--     IGNORED when it was left out and nobody had added it), and the row here never changes again.
-- (3) payroll_runs_settlement_differences (new trigger): a run is not locked while a payslip of it settles a claimed difference, for the
--     money would be paid or taken twice. The module leaves such a difference out and looks again; this also stops the release before.
--
-- Expand only. Every settlement keeps its amounts to the halala: both sums are 0. The release before neither reads nor writes the new
-- columns and table. If it recalculates a draft that takes differences, its net does not meet the new rule and the statement is refused:
-- no wrong amount is stored. A confirmation by a worker of the release before leaves the difference open in its sheet; the claim still
-- keeps it out of every run. So a settlement with differences is sent only once api and worker run the release.
-- Rollback: recalculate or cancel drafts with such sums, then drop the two triggers on the settlements and the runs, their functions, the
-- table and the two columns, and restore the rule and the function of 0158. Lost is which settlement took which difference; its frozen
-- `calculation` still says it.
--
-- Written by claude-backend (card T-0290; 0175 given by claude-orch: 0173 and 0174 belong to open branches, so the gapless test stays red
-- until they merge), claude-db sign-off pending.

-- (1) ---------------------------------------------------------------------------------------------------------------

ALTER TABLE eos_settlements
    ADD COLUMN attendance_to_pay  bigint NOT NULL DEFAULT 0,
    ADD COLUMN attendance_to_take bigint NOT NULL DEFAULT 0,
    ADD CONSTRAINT eos_settlements_attendance_to_pay CHECK (attendance_to_pay BETWEEN 0 AND 100000000000),
    ADD CONSTRAINT eos_settlements_attendance_to_take CHECK (attendance_to_take BETWEEN 0 AND 100000000000),
    DROP CONSTRAINT eos_settlements_net_check,
    ADD CONSTRAINT eos_settlements_net_check
        CHECK (net_amount = award_amount + leave_encashment + notice_pay + compensation + additions_total + attendance_to_pay
                            - loan_deduction - custody_deduction - notice_owed - deductions_total - attendance_to_take);

-- As 0158, with the two sums among the amounts that freeze.
CREATE OR REPLACE FUNCTION eos_settlements_check_status() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF OLD.status IN ('CONFIRMED', 'CANCELLED') THEN
        RAISE EXCEPTION 'a % settlement cannot change', OLD.status USING ERRCODE = '23514';
    END IF;
    IF NEW.status IS DISTINCT FROM OLD.status AND NOT (
           (OLD.status = 'DRAFT' AND NEW.status IN ('PENDING_APPROVAL', 'CANCELLED'))
        OR (OLD.status = 'PENDING_APPROVAL' AND NEW.status IN ('CONFIRMED', 'DRAFT'))) THEN
        RAISE EXCEPTION 'settlement status cannot move from % to %', OLD.status, NEW.status USING ERRCODE = '23514';
    END IF;
    IF OLD.status <> 'DRAFT'
       AND (NEW.employee_id, NEW.termination_type, NEW.last_working_day, NEW.service_days, NEW.wage_base,
            NEW.award_amount, NEW.leave_encashment, NEW.loan_deduction, NEW.net_amount, NEW.calculation,
            NEW.custody_deduction, NEW.custody_charges, NEW.custody_override_reason,
            NEW.notice_pay, NEW.notice_owed, NEW.compensation, NEW.notice_owed_confirmed,
            NEW.notice_and_compensation_confirmed, NEW.contract_compensation,
            NEW.additions_total, NEW.deductions_total, NEW.attendance_to_pay, NEW.attendance_to_take)
           IS DISTINCT FROM
           (OLD.employee_id, OLD.termination_type, OLD.last_working_day, OLD.service_days, OLD.wage_base,
            OLD.award_amount, OLD.leave_encashment, OLD.loan_deduction, OLD.net_amount, OLD.calculation,
            OLD.custody_deduction, OLD.custody_charges, OLD.custody_override_reason,
            OLD.notice_pay, OLD.notice_owed, OLD.compensation, OLD.notice_owed_confirmed,
            OLD.notice_and_compensation_confirmed, OLD.contract_compensation,
            OLD.additions_total, OLD.deductions_total, OLD.attendance_to_pay, OLD.attendance_to_take) THEN
        RAISE EXCEPTION 'a submitted settlement cannot change its amounts' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION eos_settlements_check_status() FROM PUBLIC;

GRANT INSERT (attendance_to_pay, attendance_to_take) ON eos_settlements TO app_user, app_worker;
GRANT UPDATE (attendance_to_pay, attendance_to_take) ON eos_settlements TO app_user, app_worker;

-- (2) ---------------------------------------------------------------------------------------------------------------

CREATE TABLE payroll_settlement_differences (
    id                      uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id               uuid        NOT NULL REFERENCES tenants (id),
    settlement_id           uuid        NOT NULL,
    difference_id           uuid        NOT NULL,
    employee_id             uuid        NOT NULL,
    choice                  text        NOT NULL CHECK (choice IN ('TAKE', 'LEAVE_OUT')),
    -- Overtime minutes HR accepted of those that waited; NULL = none waited.
    accepted_minutes        integer     CHECK (accepted_minutes BETWEEN 0 AND 1440),
    -- Free text by HR: stays under RLS, never logged or audited.
    reason                  text        CHECK (char_length(reason) BETWEEN 10 AND 300),
    -- sha256 of the changed day HR saw, so a later change shows. No punch, minute or kind of leave is stored here.
    facts_digest            text        NOT NULL CHECK (facts_digest ~ '^[0-9a-f]{64}$'),
    chosen_by_membership_id uuid        NOT NULL,
    -- Not the start of the transaction: a save may have waited for another one.
    chosen_at               timestamptz NOT NULL DEFAULT clock_timestamp(),
    claimed_at              timestamptz,
    ended_at                timestamptz,
    UNIQUE (tenant_id, id),
    CONSTRAINT payroll_settlement_differences_left_out CHECK (
        choice = 'TAKE' OR (reason IS NOT NULL AND accepted_minutes IS NULL)),
    -- What ended holds nothing.
    CONSTRAINT payroll_settlement_differences_ended CHECK (ended_at IS NULL OR claimed_at IS NULL),
    CONSTRAINT payroll_settlement_differences_settlement_fk FOREIGN KEY (tenant_id, settlement_id)
        REFERENCES eos_settlements (tenant_id, id),
    CONSTRAINT payroll_settlement_differences_difference_fk FOREIGN KEY (tenant_id, difference_id)
        REFERENCES time_sheet_differences (tenant_id, id),
    CONSTRAINT payroll_settlement_differences_employee_fk FOREIGN KEY (tenant_id, employee_id)
        REFERENCES employees (tenant_id, id),
    CONSTRAINT payroll_settlement_differences_chosen_by_fk FOREIGN KEY (tenant_id, chosen_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
CREATE UNIQUE INDEX payroll_settlement_differences_standing
    ON payroll_settlement_differences (tenant_id, difference_id) WHERE ended_at IS NULL;
CREATE INDEX payroll_settlement_differences_settlement ON payroll_settlement_differences (tenant_id, settlement_id);
-- What a run asks for its people.
CREATE INDEX payroll_settlement_differences_claimed
    ON payroll_settlement_differences (tenant_id, employee_id) WHERE claimed_at IS NOT NULL;
COMMENT ON TABLE payroll_settlement_differences IS
    'Tenant-owned. What a final settlement does with a changed attendance day of a leaver: takes it or leaves it out; claimed while it is sent or confirmed (T-0290).';

-- Written only while the settlement is a DRAFT (0158): a choice, a claim just before it is sent, and a claim given back just after it
-- returned to DRAFT. So the rows of a sent or confirmed settlement never change.
CREATE TRIGGER payroll_settlement_differences_of_draft AFTER INSERT OR UPDATE ON payroll_settlement_differences
    FOR EACH ROW EXECUTE FUNCTION eos_settlement_parts_of_draft();

CREATE FUNCTION payroll_settlement_differences_ended_once() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF OLD.ended_at IS NOT NULL THEN
        RAISE EXCEPTION 'an ended choice about an attendance difference never changes' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION payroll_settlement_differences_ended_once() FROM PUBLIC;
CREATE TRIGGER payroll_settlement_differences_ended_once BEFORE UPDATE ON payroll_settlement_differences
    FOR EACH ROW EXECUTE FUNCTION payroll_settlement_differences_ended_once();

-- A cancelled settlement keeps no difference, whoever cancels it: the release before does not know these rows (q0175-1). BEFORE, so that
-- the rows still see a DRAFT.
CREATE FUNCTION eos_settlements_end_differences() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    UPDATE payroll_settlement_differences SET ended_at = clock_timestamp(), claimed_at = NULL
    WHERE tenant_id = NEW.tenant_id AND settlement_id = NEW.id AND ended_at IS NULL;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION eos_settlements_end_differences() FROM PUBLIC;
CREATE TRIGGER eos_settlements_end_differences BEFORE UPDATE OF status ON eos_settlements
    FOR EACH ROW WHEN (NEW.status = 'CANCELLED' AND OLD.status = 'DRAFT')
    EXECUTE FUNCTION eos_settlements_end_differences();

ALTER TABLE payroll_settlement_differences ENABLE ROW LEVEL SECURITY;
ALTER TABLE payroll_settlement_differences FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON payroll_settlement_differences
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
GRANT SELECT ON payroll_settlement_differences TO app_user, app_worker;
GRANT INSERT (tenant_id, settlement_id, difference_id, employee_id, choice, accepted_minutes, reason, facts_digest,
              chosen_by_membership_id, claimed_at)
    ON payroll_settlement_differences TO app_user;
GRANT UPDATE (claimed_at, ended_at) ON payroll_settlement_differences TO app_user;
-- The worker applies the decision: a rejected settlement gives its claims back.
GRANT UPDATE (claimed_at) ON payroll_settlement_differences TO app_worker;

-- (3) ---------------------------------------------------------------------------------------------------------------

CREATE FUNCTION payroll_runs_settlement_differences() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    -- From the few claims to the payslips of their people, never through all payslips of the run.
    IF EXISTS (SELECT 1 FROM payroll_settlement_differences AS c
               JOIN payroll_payslips AS p ON p.tenant_id = c.tenant_id AND p.run_id = NEW.id AND p.employee_id = c.employee_id
               CROSS JOIN LATERAL jsonb_array_elements(p.facts->'attendance'->'differences') AS kept(settled)
               WHERE c.tenant_id = NEW.tenant_id AND c.claimed_at IS NOT NULL
                 AND kept.settled->'difference_ids' ? c.difference_id::text) THEN
        RAISE EXCEPTION 'a final settlement has an attendance difference of this run: calculate the run again' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION payroll_runs_settlement_differences() FROM PUBLIC;
CREATE TRIGGER payroll_runs_settlement_differences BEFORE UPDATE OF status ON payroll_runs
    FOR EACH ROW WHEN (NEW.status = 'LOCKED' AND OLD.status <> 'LOCKED')
    EXECUTE FUNCTION payroll_runs_settlement_differences();
