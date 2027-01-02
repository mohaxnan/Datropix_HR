-- 0155 — T-0280 S7: what a raise over a closed month prices later, and the overtime it owes by hand.
--
-- payroll_payslip_corrections + attendance_rates: what the days and hours of that month are priced from at the new pay. A day
-- that changes after the raise is settled at it, and the ids of the differences the raise itself priced again are in it
-- (`settled`), so none is paid twice. Wages and formulas of this one month only, as payroll_payslips.facts has them already.
-- + outside_run_minutes, outside_run_before, outside_run_now: his overtime of that month that was paid by hand, in halalas at
-- both pays. The run that pays the correction names the difference among the amounts outside it, and HR pays it by hand.
--
-- Expand only: four nullable columns without a default, no row written, no function or trigger replaced. The new CHECKs read a
-- table of few rows once under its lock. The release before this one never writes the columns and does not read them: it
-- settles such a day at the pay of the payslip and names no hours. No new table, key or permission.
--
-- Written by claude-backend (card T-0280 S7; 0155 given by claude-orch); the claude-db sign-off and the hash are in AREA.md.

ALTER TABLE payroll_payslip_corrections
    ADD COLUMN attendance_rates    jsonb,
    ADD COLUMN outside_run_minutes bigint,
    ADD COLUMN outside_run_before  bigint,
    ADD COLUMN outside_run_now     bigint;
ALTER TABLE payroll_payslip_corrections
    -- Only what a salary change left; the corrections it made before this migration have none.
    ADD CONSTRAINT payroll_payslip_corrections_rates CHECK (
        attendance_rates IS NULL OR (contract_pay_change_id IS NOT NULL
            AND jsonb_typeof(attendance_rates) = 'object' AND octet_length(attendance_rates::text) <= 262144)),
    ADD CONSTRAINT payroll_payslip_corrections_outside_run CHECK (
        num_nonnulls(outside_run_minutes, outside_run_before, outside_run_now) IN (0, 3)
        AND (outside_run_now IS NULL OR contract_pay_change_id IS NOT NULL)
        AND outside_run_minutes >= 0 AND outside_run_before <> outside_run_now);
COMMENT ON COLUMN payroll_payslip_corrections.attendance_rates IS
    'What a changed day of the corrected month is priced from after the salary change, and the differences it settled (T-0280).';
COMMENT ON COLUMN payroll_payslip_corrections.outside_run_now IS
    'Overtime of the corrected month that was paid by hand, at the new pay; HR pays the difference to outside_run_before by hand (T-0280).';

GRANT INSERT (attendance_rates, outside_run_minutes, outside_run_before, outside_run_now)
    ON payroll_payslip_corrections TO app_user, app_worker;
