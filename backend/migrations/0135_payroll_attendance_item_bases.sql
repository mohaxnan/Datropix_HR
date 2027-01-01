-- 0135 — T-0280 S3d (ADR-0018 amendment 1, rows 4, 7 and 10; T-0251 S2): what a day or an hour taken off is priced from, and
-- whether it is taken, per item, for the company or one pay group.
--
-- (1) payroll_item_settings.formula may now also stand on a DEDUCTION that attendance or leave works out: unpaid leave, sick days
-- below full pay, absence, lateness, early leave, short hours and a missing punch. It holds the WHOLE formula: the frame, which belongs to the
-- program, with the base the company chose inside it. Every other addition or deduction is an amount somebody enters and still
-- has none. No row is written here: without one an item is priced from the full wage, as before.
--
-- The trigger of 0131 that keeps an allowance named by a formula from being deleted or switched off reads every row, these too.
-- payroll_runs.item_rules keeps these formulas beside those of the allowances, under the code of their line; no allowance can
-- have such a code.
--
-- (2) payroll_item_settings.enabled may now be stated by the company too, for absence alone: no other table has that switch. Of the
-- minutes the company's switch stays the company setting. NULL = on, as before. A pay group could state one since 0131.
-- (3) payroll_runs.item_switches (new, NULL): what the run was last calculated with, code of the line -> taken or not. NULL =
-- nothing stated by payroll. Kept like item_rules.
--
-- (4) time_sheet_decisions: a missing punch may also be settled as NOT_WORKED, with a reason (the CHECK of 0039 on reasons asks for
-- it already). time_sheet_days.missing_punch_not_worked (new, false) keeps the answer in a confirmed sheet. Only such a day is
-- ever deducted for a missing punch, and only where the company setting payroll.missing_punch_deduction = DAY_RATE or the pay
-- group says so; an open case costs nothing.
--
-- Widens three CHECKs and adds two columns. The release before states no such row. Once one is saved, it prices the
-- item from the full wage and takes every item, as if nothing were stated: a run has to be calculated again after the last api and
-- worker of that release are gone. It does not know NOT_WORKED and DAY_RATE either and cannot read a sheet that has one (an error,
-- no wrong amount): both are first used after those programs are gone.
--
-- Written by claude-backend (card T-0280 S3d; 0135 given by claude-orch), claude-db sign-off pending.

ALTER TABLE payroll_item_settings
    DROP CONSTRAINT payroll_item_settings_formula_kind,
    DROP CONSTRAINT payroll_item_settings_company_switch,
    ADD CONSTRAINT payroll_item_settings_formula_kind CHECK (
        formula IS NULL OR item_kind = 'ALLOWANCE'
        OR (item_kind = 'DEDUCTION'
            AND item_code IN ('UNPAID_LEAVE', 'SICK_LEAVE_REDUCED', 'ABSENCE', 'LATE', 'EARLY_LEAVE', 'SHORT_HOURS',
                              'MISSING_PUNCH'))),
    ADD CONSTRAINT payroll_item_settings_company_switch CHECK (
        pay_group_id IS NOT NULL OR enabled IS NULL OR (item_kind = 'DEDUCTION' AND item_code = 'ABSENCE'));

COMMENT ON COLUMN payroll_item_settings.formula IS
    'The parts of payroll::formula. For a deduction that attendance or leave works out: the whole formula, its frame around the base the company chose (T-0280).';

ALTER TABLE payroll_runs
    ADD COLUMN item_switches jsonb CONSTRAINT payroll_runs_item_switches CHECK (jsonb_typeof(item_switches) = 'object');
COMMENT ON COLUMN payroll_runs.item_switches IS
    'What payroll stated about the deductions of attendance when this run was last calculated, code -> taken or not (T-0280); NULL = nothing. Kept from sending on.';
GRANT UPDATE (item_switches) ON payroll_runs TO app_user, app_worker;

-- The CHECK of 0039 on (item, decision) has no name of its own.
DO $$
DECLARE
    found text;
BEGIN
    SELECT conname INTO STRICT found FROM pg_constraint
     WHERE conrelid = 'public.time_sheet_decisions'::regclass AND contype = 'c'
       AND pg_get_constraintdef(oid) LIKE '%NOT_A_WORK_DAY%';
    EXECUTE format('ALTER TABLE public.time_sheet_decisions DROP CONSTRAINT %I', found);
END
$$;
ALTER TABLE time_sheet_decisions
    ADD CONSTRAINT time_sheet_decisions_of_item CHECK (CASE item
        WHEN 'ABSENCE'       THEN decision IN ('CONFIRMED', 'EXCUSED')
        WHEN 'MISSING_PUNCH' THEN decision IN ('KEPT', 'NOT_WORKED')
        WHEN 'OVERTIME'      THEN decision IN ('ACCEPTED', 'REFUSED')
        WHEN 'NO_PATTERN'    THEN decision = 'NOT_A_WORK_DAY'
        WHEN 'POLICY'        THEN decision = 'WAIVED'
        ELSE false
    END);

ALTER TABLE time_sheet_days
    ADD COLUMN missing_punch_not_worked boolean NOT NULL DEFAULT false,
    ADD CONSTRAINT time_sheet_days_not_worked CHECK (
        NOT missing_punch_not_worked OR (missing_punch AND status = 'PRESENT'));
COMMENT ON COLUMN time_sheet_days.missing_punch_not_worked IS
    'Somebody settled that the day of this missing punch was not worked (T-0280). It costs the day only where a missing punch is deducted.';
GRANT INSERT (missing_punch_not_worked) ON time_sheet_days TO app_user, app_worker;
