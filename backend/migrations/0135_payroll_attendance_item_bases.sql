-- 0135 — T-0280 S3d (ADR-0018 amendment 1, rows 4, 7 and 10): what a day or an hour taken off is priced from, per item, for the
-- company or one pay group.
--
-- payroll_item_settings.formula may now also stand on a DEDUCTION that attendance or leave works out: unpaid leave, sick days
-- below full pay, absence, lateness, early leave and short hours. It holds the WHOLE formula: the frame, which belongs to the
-- program, with the base the company chose inside it. Every other addition or deduction is an amount somebody enters and still
-- has none. No row is written here: without one an item is priced from the full wage, as before.
--
-- The trigger of 0131 that keeps an allowance named by a formula from being deleted or switched off reads every row, these too.
-- payroll_runs.item_rules keeps these formulas beside those of the allowances, under the code of their line; no allowance can
-- have such a code.
--
-- Only widens one CHECK. The release before states no such row. Once one is saved, it prices the item from the full wage, as if
-- nothing were stated: a run has to be calculated again after the last api and worker of that release are gone.
--
-- Written by claude-backend (card T-0280 S3d; 0135 given by claude-orch), claude-db sign-off pending.

ALTER TABLE payroll_item_settings
    DROP CONSTRAINT payroll_item_settings_formula_kind,
    ADD CONSTRAINT payroll_item_settings_formula_kind CHECK (
        formula IS NULL OR item_kind = 'ALLOWANCE'
        OR (item_kind = 'DEDUCTION'
            AND item_code IN ('UNPAID_LEAVE', 'SICK_LEAVE_REDUCED', 'ABSENCE', 'LATE', 'EARLY_LEAVE', 'SHORT_HOURS')));

COMMENT ON COLUMN payroll_item_settings.formula IS
    'The parts of payroll::formula. For a deduction that attendance or leave works out: the whole formula, its frame around the base the company chose (T-0280).';
