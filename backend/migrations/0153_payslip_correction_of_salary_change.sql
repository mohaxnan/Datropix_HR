-- 0153 — T-0280 S7: a salary change dated in a closed month is paid through corrections of its payslips.
--
-- payroll_payslip_corrections + contract_pay_change_id, salary_parts, insurable_wage_before, insurable_wage_now: a raise
-- recorded for a month whose run is LOCKED leaves one correction per closed month (0055), and the next run pays it. The change
-- it comes from is named, so the same change pays a month once: the unique key holds it, also for two requests at once.
-- salary_parts are the lines that run prints ([{code, name_ar, name_en, amount}], amounts in halalas that add up to
-- net_difference); the two insurable wages are what social insurance was counted on before and would be counted on now. They
-- are reported by hand: no share is in any amount here.
--
-- Expand only: four nullable columns without a default, no row written, no function or trigger replaced. The new CHECKs, the
-- keys and the index read a table of few rows once under its lock. The release before this one never writes the columns; it
-- pays such a correction on one line instead of by part, with the same amount. No new table, no new permission.
--
-- Written by claude-backend (card T-0280 S7; 0153 given by claude-orch); the claude-db sign-off and the hash are in AREA.md.

ALTER TABLE payroll_payslip_corrections
    ADD COLUMN contract_pay_change_id uuid,
    ADD COLUMN salary_parts           jsonb,
    ADD COLUMN insurable_wage_before  bigint,
    ADD COLUMN insurable_wage_now     bigint;
ALTER TABLE payroll_payslip_corrections
    ADD CONSTRAINT payroll_payslip_corrections_salary_parts CHECK (
        (contract_pay_change_id IS NULL) = (salary_parts IS NULL)
        AND (salary_parts IS NULL OR (jsonb_typeof(salary_parts) = 'array' AND octet_length(salary_parts::text) <= 65536))),
    -- A salary change takes nothing back from a closed month.
    ADD CONSTRAINT payroll_payslip_corrections_salary_raise CHECK (contract_pay_change_id IS NULL OR net_difference >= 0),
    ADD CONSTRAINT payroll_payslip_corrections_insurable CHECK (
        (contract_pay_change_id IS NOT NULL OR (insurable_wage_before IS NULL AND insurable_wage_now IS NULL))
        AND insurable_wage_before >= 0 AND insurable_wage_now >= 0),
    ADD CONSTRAINT payroll_payslip_corrections_pay_change_fk FOREIGN KEY (tenant_id, contract_pay_change_id)
        REFERENCES contract_pay_changes (tenant_id, id),
    -- A change belongs to one person, so a run has one payslip of his. Also the index of the foreign key.
    ADD CONSTRAINT payroll_payslip_corrections_pay_change_once UNIQUE (tenant_id, contract_pay_change_id, run_id);
COMMENT ON COLUMN payroll_payslip_corrections.contract_pay_change_id IS
    'The salary change that left this difference for a closed month (T-0280); NULL = corrected by hand. Once per change and run.';
COMMENT ON COLUMN payroll_payslip_corrections.salary_parts IS
    'The lines the paying run prints for the difference of a salary change; together net_difference (T-0280).';

GRANT INSERT (contract_pay_change_id, salary_parts, insurable_wage_before, insurable_wage_now)
    ON payroll_payslip_corrections TO app_user, app_worker;
