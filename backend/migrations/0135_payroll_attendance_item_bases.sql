-- 0135 — T-0280 S3d (ADR-0018 amendment 1, rows 4, 7 and 10; T-0251 S2): what a day or an hour taken off is priced from, and
-- whether it is taken, per item, for the company or one pay group.
--
-- (1) payroll_item_settings.formula may now also stand on a DEDUCTION that attendance or leave works out: unpaid leave, sick days
-- below full pay, absence, lateness, early leave and short hours. It holds the WHOLE formula: the frame, which belongs to the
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
-- Widens two CHECKs and adds one column without a default. The release before states no such row. Once one is saved, it prices the
-- item from the full wage and takes every item, as if nothing were stated: a run has to be calculated again after the last api and
-- worker of that release are gone.
--
-- Written by claude-backend (card T-0280 S3d; 0135 given by claude-orch), claude-db sign-off pending.

ALTER TABLE payroll_item_settings
    DROP CONSTRAINT payroll_item_settings_formula_kind,
    DROP CONSTRAINT payroll_item_settings_company_switch,
    ADD CONSTRAINT payroll_item_settings_formula_kind CHECK (
        formula IS NULL OR item_kind = 'ALLOWANCE'
        OR (item_kind = 'DEDUCTION'
            AND item_code IN ('UNPAID_LEAVE', 'SICK_LEAVE_REDUCED', 'ABSENCE', 'LATE', 'EARLY_LEAVE', 'SHORT_HOURS'))),
    ADD CONSTRAINT payroll_item_settings_company_switch CHECK (
        pay_group_id IS NOT NULL OR enabled IS NULL OR (item_kind = 'DEDUCTION' AND item_code = 'ABSENCE'));

COMMENT ON COLUMN payroll_item_settings.formula IS
    'The parts of payroll::formula. For a deduction that attendance or leave works out: the whole formula, its frame around the base the company chose (T-0280).';

ALTER TABLE payroll_runs
    ADD COLUMN item_switches jsonb CONSTRAINT payroll_runs_item_switches CHECK (jsonb_typeof(item_switches) = 'object');
COMMENT ON COLUMN payroll_runs.item_switches IS
    'What payroll stated about the deductions of attendance when this run was last calculated, code -> taken or not (T-0280); NULL = nothing. Kept from sending on.';
GRANT UPDATE (item_switches) ON payroll_runs TO app_user, app_worker;
