-- 0024 — T-0125: end-of-service custody clearance + monthly / total deduction caps in payroll.
--
-- (1) eos_settlements: the un-returned custody of the employee must be resolved before a settlement is sent for
--     confirmation — each item either charged to the employee as a settlement deduction with an HR-entered value
--     (`custody_charges`, summed in `custody_deduction`), or every remaining item waived with an explicit, audited
--     override reason (`custody_override_reason`). net = award + leave − loans − custody.
-- (2) discipline_violations: a money penalty may be deducted over several payroll months (Labour Law Art. 66 caps the
--     penalties of one month at 5 days' wage; Art. 92 caps the deductions at half the wage). `held_amount` is what the
--     calculated run holds, `deducted_total` what locked runs already deducted; `deducted_at` is set once the whole
--     penalty is deducted.
--
-- Written by claude-backend (card T-0125), claude-db sign-off. Additive: existing rows get the defaults.

-- eos_settlements -------------------------------------------------------------------------------

ALTER TABLE eos_settlements
    ADD COLUMN custody_deduction       bigint NOT NULL DEFAULT 0 CHECK (custody_deduction BETWEEN 0 AND 100000000000),
    -- [{assignment_id, amount}] entered by HR, at most 100 items.
    ADD COLUMN custody_charges         jsonb  NOT NULL DEFAULT '[]'
                                              CHECK (jsonb_typeof(custody_charges) = 'array')
                                              CHECK (jsonb_array_length(custody_charges) <= 100),
    -- Free text by HR: stays under RLS, never logged or published.
    ADD COLUMN custody_override_reason text   CHECK (char_length(custody_override_reason) BETWEEN 10 AND 1000);

-- 0021's unnamed `CHECK (net_amount = award_amount + leave_encashment - loan_deduction)`: found by its definition,
-- not by the generated name.
DO $do$
DECLARE
    found text;
BEGIN
    SELECT conname INTO STRICT found FROM pg_constraint
     WHERE conrelid = 'public.eos_settlements'::regclass AND contype = 'c'
       AND pg_get_constraintdef(oid) LIKE '%net_amount = ((award_amount + leave_encashment) - loan_deduction)%';
    EXECUTE format('ALTER TABLE public.eos_settlements DROP CONSTRAINT %I', found);
END
$do$;
ALTER TABLE eos_settlements
    ADD CONSTRAINT eos_settlements_net_check
        CHECK (net_amount = award_amount + leave_encashment - loan_deduction - custody_deduction);

-- Same state machine as 0021; the custody resolution is frozen with the amounts once submitted.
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
            NEW.custody_deduction, NEW.custody_charges, NEW.custody_override_reason)
           IS DISTINCT FROM
           (OLD.employee_id, OLD.termination_type, OLD.last_working_day, OLD.service_days, OLD.wage_base,
            OLD.award_amount, OLD.leave_encashment, OLD.loan_deduction, OLD.net_amount, OLD.calculation,
            OLD.custody_deduction, OLD.custody_charges, OLD.custody_override_reason) THEN
        RAISE EXCEPTION 'a submitted settlement cannot change its amounts' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION eos_settlements_check_status() FROM PUBLIC;

GRANT INSERT (custody_deduction, custody_charges, custody_override_reason) ON eos_settlements TO app_user, app_worker;
GRANT UPDATE (custody_deduction, custody_charges, custody_override_reason) ON eos_settlements TO app_user, app_worker;

-- discipline_violations -------------------------------------------------------------------------

ALTER TABLE discipline_violations
    ADD COLUMN held_amount    bigint NOT NULL DEFAULT 0 CHECK (held_amount >= 0),
    ADD COLUMN deducted_total bigint NOT NULL DEFAULT 0 CHECK (deducted_total >= 0),
    ADD CONSTRAINT discipline_violations_deduction_parts
        CHECK (held_amount + deducted_total <= deduction_amount),
    ADD CONSTRAINT discipline_violations_held_run CHECK (held_amount = 0 OR payroll_run_id IS NOT NULL),
    ADD CONSTRAINT discipline_violations_deducted_whole CHECK (deducted_at IS NULL OR held_amount = 0);

-- Rows of 0022 (T-0124, local / demo data only): a deducted row took its whole amount in one run (closed rows never
-- change, so it keeps deducted_total = 0 and the code reads `deducted_at IS NOT NULL` as "whole amount deducted"); a
-- held row holds its whole amount (best effort under RLS).
UPDATE discipline_violations SET held_amount = deduction_amount
 WHERE payroll_run_id IS NOT NULL AND deducted_at IS NULL AND deducted_total = 0;

-- 0022's rules, plus: `deducted_total` only grows, and only while the row is APPROVED.
CREATE OR REPLACE FUNCTION discipline_violations_check_status() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF OLD.status IN ('REJECTED', 'CANCELLED') OR OLD.deducted_at IS NOT NULL THEN
        RAISE EXCEPTION 'a closed violation cannot change' USING ERRCODE = '23514';
    END IF;
    IF NEW.status IS DISTINCT FROM OLD.status
       AND NOT (OLD.status = 'PENDING_APPROVAL' AND NEW.status IN ('APPROVED', 'REJECTED', 'CANCELLED')) THEN
        RAISE EXCEPTION 'violation status cannot move from % to %', OLD.status, NEW.status USING ERRCODE = '23514';
    END IF;
    IF (NEW.employee_id, NEW.violation_code, NEW.occurred_on, NEW.discovered_on, NEW.prior_count, NEW.occurrence,
        NEW.penalty_kind, NEW.deduction_bp, NEW.suspension_days, NEW.daily_wage, NEW.deduction_amount,
        NEW.investigation_notes)
       IS DISTINCT FROM
       (OLD.employee_id, OLD.violation_code, OLD.occurred_on, OLD.discovered_on, OLD.prior_count, OLD.occurrence,
        OLD.penalty_kind, OLD.deduction_bp, OLD.suspension_days, OLD.daily_wage, OLD.deduction_amount,
        OLD.investigation_notes) THEN
        RAISE EXCEPTION 'the facts and penalty of a violation cannot change' USING ERRCODE = '23514';
    END IF;
    IF NEW.deducted_total < OLD.deducted_total
       OR (NEW.deducted_total <> OLD.deducted_total AND NEW.status <> 'APPROVED') THEN
        RAISE EXCEPTION 'a deducted amount cannot be undone' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION discipline_violations_check_status() FROM PUBLIC;

GRANT UPDATE (held_amount, deducted_total) ON discipline_violations TO app_user, app_worker;
