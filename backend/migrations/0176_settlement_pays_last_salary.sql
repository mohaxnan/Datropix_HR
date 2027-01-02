-- 0176 — T-0290 S-F1: the final settlement pays the salary up to the last working day that no payroll run has paid.
--
-- (1) eos_settlements: `salary_to_pay` and `salary_to_take`, the sums of the months this settlement pays (a month whose deductions are above
--     its pay is taken). The rule of the net counts them, and a sent settlement cannot change them. Each month with its lines stands in
--     `calculation`, which is frozen with them.
-- (2) payroll_settled_days (new): the days whose salary a settlement pays, one row for each day, written when it is sent. At most one row of a
--     person and a day stands, so a day is in one settlement only. Back to DRAFT, a trigger ends the rows (`ended_at`), whoever sends it
--     back: also the release before, which does not know them. A draft holds no day, so a cancelled one holds none either.
--     The row, the settlement and the day belong to one person: one foreign key over the settlement and its person, for which eos_settlements gets a key.
--     A settlement with such sums cannot be sent without its days.
-- (3) payroll_runs_settled_days (new trigger): a run is not locked while it has a payslip of somebody whose days of its month stand there, for the
--     salary would be paid twice. The module leaves him out and looks again; this also stops the release before.
-- (4) discipline_violations: `deducted_by_settlement_id`, the settlement that took the penalty, or the last part of it. A penalty is now deducted by a run or by
--     a settlement; until now only by a run.
-- (5) A skipped month is calculated for the settlement in a savepoint that is undone, with its run open there. 0110 refuses that at once when
--     the pay group has a run of a later month. That refusal now comes at the end of the transaction (constraint trigger
--     `payroll_runs_skip_kept`), which an undone savepoint never reaches; whoever keeps the change is refused as before, and the api still answers
--     first. Skipping a month is judged at once, as before. app_worker may write the two columns of a skip, for the same calculation at the approval.
--
-- Expand only. Every settlement keeps its amounts to the halala: both sums are 0. The release before neither reads nor writes the new columns and
-- table. If it recalculates a draft that pays a salary, its net does not meet the new rule and the statement is refused: no wrong amount is
-- stored. If its worker confirms one, the penalties and custody charges of those months stay open; so a settlement with a salary is sent only once api
-- and worker run the release.
-- Rollback: put `payroll_runs_check_skip` of 0110 back and drop the constraint trigger of (5) with its function. Recalculate or cancel drafts with
-- such sums. Then drop the triggers of (2) and (3), their functions, the table, the key and the two columns, and restore the rule and the function
-- of 0174. The column of (4) and its rule stay while a penalty names a settlement.
--
-- Written by claude-backend (card T-0290; 0176 given by claude-orch: 0175 belongs to an open branch, so the gapless test stays red until it
-- merges). The sign-off stands on the card.

-- (1) ---------------------------------------------------------------------------------------------------------------

ALTER TABLE eos_settlements
    ADD COLUMN salary_to_pay  bigint NOT NULL DEFAULT 0,
    ADD COLUMN salary_to_take bigint NOT NULL DEFAULT 0,
    ADD CONSTRAINT eos_settlements_salary_to_pay CHECK (salary_to_pay BETWEEN 0 AND 100000000000),
    ADD CONSTRAINT eos_settlements_salary_to_take CHECK (salary_to_take BETWEEN 0 AND 100000000000),
    ADD CONSTRAINT eos_settlements_person_key UNIQUE (tenant_id, id, employee_id),
    DROP CONSTRAINT eos_settlements_net_check,
    ADD CONSTRAINT eos_settlements_net_check
        CHECK (net_amount = award_amount + leave_encashment + notice_pay + compensation + additions_total + attendance_to_pay + salary_to_pay
                            - loan_deduction - custody_deduction - notice_owed - deductions_total - attendance_to_take - salary_to_take);

-- As 0174, with the two sums among the amounts that freeze.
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
            NEW.additions_total, NEW.deductions_total, NEW.attendance_to_pay, NEW.attendance_to_take,
            NEW.salary_to_pay, NEW.salary_to_take)
           IS DISTINCT FROM
           (OLD.employee_id, OLD.termination_type, OLD.last_working_day, OLD.service_days, OLD.wage_base,
            OLD.award_amount, OLD.leave_encashment, OLD.loan_deduction, OLD.net_amount, OLD.calculation,
            OLD.custody_deduction, OLD.custody_charges, OLD.custody_override_reason,
            OLD.notice_pay, OLD.notice_owed, OLD.compensation, OLD.notice_owed_confirmed,
            OLD.notice_and_compensation_confirmed, OLD.contract_compensation,
            OLD.additions_total, OLD.deductions_total, OLD.attendance_to_pay, OLD.attendance_to_take,
            OLD.salary_to_pay, OLD.salary_to_take) THEN
        RAISE EXCEPTION 'a submitted settlement cannot change its amounts' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION eos_settlements_check_status() FROM PUBLIC;

GRANT INSERT (salary_to_pay, salary_to_take) ON eos_settlements TO app_user, app_worker;
GRANT UPDATE (salary_to_pay, salary_to_take) ON eos_settlements TO app_user, app_worker;

-- (2) ---------------------------------------------------------------------------------------------------------------

CREATE TABLE payroll_settled_days (
    id            uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id     uuid        NOT NULL REFERENCES tenants (id),
    settlement_id uuid        NOT NULL,
    employee_id   uuid        NOT NULL,
    work_date     date        NOT NULL,
    claimed_at    timestamptz NOT NULL DEFAULT clock_timestamp(),
    ended_at      timestamptz,
    UNIQUE (tenant_id, id),
    CONSTRAINT payroll_settled_days_settlement_fk FOREIGN KEY (tenant_id, settlement_id, employee_id)
        REFERENCES eos_settlements (tenant_id, id, employee_id)
);
CREATE UNIQUE INDEX payroll_settled_days_standing
    ON payroll_settled_days (tenant_id, employee_id, work_date) WHERE ended_at IS NULL;
-- What a run asks for its month.
CREATE INDEX payroll_settled_days_by_day ON payroll_settled_days (tenant_id, work_date) WHERE ended_at IS NULL;
CREATE INDEX payroll_settled_days_settlement ON payroll_settled_days (tenant_id, settlement_id);
COMMENT ON TABLE payroll_settled_days IS
    'Tenant-owned. The days whose salary a final settlement pays, from its sending on; no payroll run pays their months (T-0290).';

-- Written just before the settlement is sent and ended just after it came back: both times it is a DRAFT (0158).
CREATE TRIGGER payroll_settled_days_of_draft AFTER INSERT OR UPDATE ON payroll_settled_days
    FOR EACH ROW EXECUTE FUNCTION eos_settlement_parts_of_draft();

CREATE FUNCTION payroll_settled_days_ended_once() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF OLD.ended_at IS NOT NULL THEN
        RAISE EXCEPTION 'a day a settlement gave back never changes' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION payroll_settled_days_ended_once() FROM PUBLIC;
CREATE TRIGGER payroll_settled_days_ended_once BEFORE UPDATE ON payroll_settled_days
    FOR EACH ROW EXECUTE FUNCTION payroll_settled_days_ended_once();

CREATE FUNCTION eos_settlements_give_back_days() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    UPDATE payroll_settled_days SET ended_at = clock_timestamp()
    WHERE tenant_id = NEW.tenant_id AND settlement_id = NEW.id AND ended_at IS NULL;
    RETURN NULL;
END
$fn$;
REVOKE ALL ON FUNCTION eos_settlements_give_back_days() FROM PUBLIC;
CREATE TRIGGER eos_settlements_give_back_days AFTER UPDATE OF status ON eos_settlements
    FOR EACH ROW WHEN (NEW.status = 'DRAFT' AND OLD.status = 'PENDING_APPROVAL')
    EXECUTE FUNCTION eos_settlements_give_back_days();

CREATE FUNCTION eos_settlements_need_their_days() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM payroll_settled_days AS d
                   WHERE d.tenant_id = NEW.tenant_id AND d.settlement_id = NEW.id AND d.ended_at IS NULL) THEN
        RAISE EXCEPTION 'a settlement that pays a salary is sent with the days it pays' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION eos_settlements_need_their_days() FROM PUBLIC;
CREATE TRIGGER eos_settlements_need_their_days BEFORE UPDATE OF status ON eos_settlements
    FOR EACH ROW WHEN (NEW.status = 'PENDING_APPROVAL' AND OLD.status = 'DRAFT' AND (NEW.salary_to_pay > 0 OR NEW.salary_to_take > 0))
    EXECUTE FUNCTION eos_settlements_need_their_days();

ALTER TABLE payroll_settled_days ENABLE ROW LEVEL SECURITY;
ALTER TABLE payroll_settled_days FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON payroll_settled_days
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
GRANT SELECT ON payroll_settled_days TO app_user, app_worker;
GRANT INSERT (tenant_id, settlement_id, employee_id, work_date) ON payroll_settled_days TO app_user;
-- Only the trigger on the settlement ends a day; it runs as whoever sends the settlement back.
GRANT UPDATE (ended_at) ON payroll_settled_days TO app_user, app_worker;

-- (3) ---------------------------------------------------------------------------------------------------------------

CREATE FUNCTION payroll_runs_settled_days() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF EXISTS (SELECT 1 FROM payroll_settled_days AS d
               JOIN payroll_payslips AS p ON p.tenant_id = d.tenant_id AND p.run_id = NEW.id AND p.employee_id = d.employee_id
               WHERE d.tenant_id = NEW.tenant_id AND d.ended_at IS NULL
                 AND d.work_date BETWEEN NEW.period_start AND NEW.period_end) THEN
        RAISE EXCEPTION 'a final settlement pays somebody of this run for its month: calculate the run again' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION payroll_runs_settled_days() FROM PUBLIC;
CREATE TRIGGER payroll_runs_settled_days BEFORE UPDATE OF status ON payroll_runs
    FOR EACH ROW WHEN (NEW.status = 'LOCKED' AND OLD.status <> 'LOCKED')
    EXECUTE FUNCTION payroll_runs_settled_days();

-- (4) ---------------------------------------------------------------------------------------------------------------

-- 0022's unnamed `CHECK (deducted_at IS NULL OR (status = 'APPROVED' AND payroll_run_id IS NOT NULL))`: found by its definition, not by the
-- generated name.
DO $do$
DECLARE
    found text;
BEGIN
    SELECT conname INTO STRICT found FROM pg_constraint
     WHERE conrelid = 'public.discipline_violations'::regclass AND contype = 'c'
       AND pg_get_constraintdef(oid) LIKE '%deducted_at IS NULL%payroll_run_id IS NOT NULL%';
    EXECUTE format('ALTER TABLE public.discipline_violations DROP CONSTRAINT %I', found);
END
$do$;
ALTER TABLE discipline_violations
    ADD COLUMN deducted_by_settlement_id uuid,
    ADD CONSTRAINT discipline_violations_deducted_by CHECK (
        deducted_at IS NULL
        OR (status = 'APPROVED' AND (payroll_run_id IS NOT NULL OR deducted_by_settlement_id IS NOT NULL))),
    ADD CONSTRAINT discipline_violations_settlement_fk FOREIGN KEY (tenant_id, deducted_by_settlement_id, employee_id)
        REFERENCES eos_settlements (tenant_id, id, employee_id);
CREATE INDEX discipline_violations_settlement ON discipline_violations (tenant_id, deducted_by_settlement_id)
    WHERE deducted_by_settlement_id IS NOT NULL;
COMMENT ON COLUMN discipline_violations.deducted_by_settlement_id IS
    'The final settlement that took this penalty, or the last part of it, as a part of the last salary (T-0290).';
GRANT UPDATE (deducted_by_settlement_id) ON discipline_violations TO app_user, app_worker;

-- (5) ---------------------------------------------------------------------------------------------------------------

-- As 0110 (its rule per pay group stays); taking a skip back is judged by the trigger below.
CREATE OR REPLACE FUNCTION payroll_runs_check_skip() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF OLD.status = 'SKIPPED' AND NEW.status = 'SKIPPED' THEN
        IF (to_jsonb(NEW) - 'updated_at') IS DISTINCT FROM (to_jsonb(OLD) - 'updated_at') THEN
            RAISE EXCEPTION 'a skipped payroll run cannot change' USING ERRCODE = '23514';
        END IF;
        RETURN NEW;
    END IF;
    IF NOT ((OLD.status IN ('DRAFT', 'CALCULATED') AND NEW.status = 'SKIPPED')
            OR (OLD.status = 'SKIPPED' AND NEW.status = 'DRAFT')) THEN
        RAISE EXCEPTION 'payroll run status cannot move from % to %', OLD.status, NEW.status
            USING ERRCODE = '23514';
    END IF;
    IF (NEW.legal_entity_id, NEW.period_start, NEW.period_end)
       IS DISTINCT FROM (OLD.legal_entity_id, OLD.period_start, OLD.period_end) THEN
        RAISE EXCEPTION 'a payroll run keeps its legal entity and month' USING ERRCODE = '23514';
    END IF;
    IF NEW.status = 'SKIPPED' AND EXISTS (SELECT 1 FROM payroll_runs later
                WHERE later.tenant_id = OLD.tenant_id AND later.legal_entity_id = OLD.legal_entity_id
                  AND later.pay_group_id = OLD.pay_group_id AND later.period_start > OLD.period_start) THEN
        RAISE EXCEPTION 'a payroll month with a later run cannot be skipped' USING ERRCODE = '23514';
    END IF;
    IF NEW.status = 'SKIPPED' THEN
        IF OLD.reviewed_at IS NOT NULL
           OR OLD.approval_request_id IS NOT NULL
           OR NEW.approval_request_id IS NOT NULL
           OR EXISTS (SELECT 1 FROM approval_requests a
                       WHERE a.tenant_id = OLD.tenant_id AND a.entity_ref = OLD.id) THEN
            RAISE EXCEPTION 'a payroll run that was sent for approval is never skipped' USING ERRCODE = '23514';
        END IF;
        IF EXISTS (SELECT 1 FROM payroll_run_entries e WHERE e.tenant_id = OLD.tenant_id AND e.run_id = OLD.id)
           OR EXISTS (SELECT 1 FROM payroll_payslips p WHERE p.tenant_id = OLD.tenant_id AND p.run_id = OLD.id) THEN
            RAISE EXCEPTION 'a payroll run with entries or payslips cannot be skipped' USING ERRCODE = '23514';
        END IF;
        NEW.skipped_at := now();
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION payroll_runs_check_skip() FROM PUBLIC;

CREATE FUNCTION payroll_runs_skip_kept() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF EXISTS (SELECT 1 FROM payroll_runs AS r
               JOIN payroll_runs AS later ON later.tenant_id = r.tenant_id AND later.legal_entity_id = r.legal_entity_id
                                         AND later.pay_group_id = r.pay_group_id AND later.period_start > r.period_start
               WHERE r.tenant_id = NEW.tenant_id AND r.id = NEW.id AND r.status <> 'SKIPPED') THEN
        RAISE EXCEPTION 'a skipped payroll month with a later run cannot be taken back' USING ERRCODE = '23514';
    END IF;
    RETURN NULL;
END
$fn$;
REVOKE ALL ON FUNCTION payroll_runs_skip_kept() FROM PUBLIC;
CREATE CONSTRAINT TRIGGER payroll_runs_skip_kept AFTER UPDATE ON payroll_runs
    DEFERRABLE INITIALLY DEFERRED
    FOR EACH ROW WHEN (OLD.status = 'SKIPPED' AND NEW.status <> 'SKIPPED')
    EXECUTE FUNCTION payroll_runs_skip_kept();

GRANT UPDATE (skipped_at, skip_reason) ON payroll_runs TO app_worker;
