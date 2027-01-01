-- 0139 — T-0280 S3h (ADR-0018 amendment 1, rows 6 and 9): what an hour of overtime and a day of a disciplinary penalty are priced from,
-- for the company or one pay group.
--
-- payroll_item_settings.formula may now also stand on the ADDITION OVERTIME and on the DEDUCTION DISCIPLINARY_DEDUCTION: the whole
-- formula, the frame of the program around the chosen base, as in 0135. No row is written here: without one overtime is priced from
-- the full wage and a penalty from the basic salary, as before.
--
-- Widens one CHECK. The release before runs on it and states no such row; it does not know these two either, so the first one is
-- saved after the last api and worker of that release are gone.
--
-- Written by claude-backend (card T-0280 S3h; 0139 given by claude-orch), claude-db sign-off pending.

ALTER TABLE payroll_item_settings
    DROP CONSTRAINT payroll_item_settings_formula_kind,
    ADD CONSTRAINT payroll_item_settings_formula_kind CHECK (
        formula IS NULL OR item_kind = 'ALLOWANCE'
        OR (item_kind = 'DEDUCTION'
            AND item_code IN ('UNPAID_LEAVE', 'SICK_LEAVE_REDUCED', 'ABSENCE', 'LATE', 'EARLY_LEAVE', 'SHORT_HOURS',
                              'MISSING_PUNCH', 'DISCIPLINARY_DEDUCTION'))
        OR (item_kind = 'ADDITION' AND item_code = 'OVERTIME'));
