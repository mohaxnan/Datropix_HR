-- 0143 — T-0284: an employee is exempt from attendance deductions alone. His days are judged and his overtime counts; nothing is
-- deducted for lateness, leaving early, short hours, absence or a missing punch.
--
-- time_employee_rules.deduction_exempt (new, false) stands beside punch_exempt, which keeps its meaning: those days are not judged
-- at all. No rule that exists changes. One rule cannot have both; two rules of one employee with both on one day are refused by
-- the program, and if two writers pass each other the days are not judged, which costs him nothing either.
-- time_sheet_days.deduction_exempt (new, false) keeps the answer in a confirmed sheet.
--
-- The release before runs on it: it reads and writes neither column. It does not know the exemption, so it would deduct on such a
-- day: the first rule is saved after the last api and worker of that release are gone.
--
-- Written by claude-backend (card T-0284; 0143 given by claude-orch), claude-db sign-off pending.

ALTER TABLE time_employee_rules ADD COLUMN deduction_exempt boolean NOT NULL DEFAULT false;
COMMENT ON COLUMN time_employee_rules.deduction_exempt IS
    'His days are judged and his overtime counts, and attendance deducts nothing (T-0284). Not together with punch_exempt.';

-- 0033's unnamed CHECK that one of the two is set: found by its definition, not by the generated name.
DO $do$
DECLARE
    found text;
BEGIN
    FOR found IN
        SELECT conname FROM pg_constraint
         WHERE conrelid = 'public.time_employee_rules'::regclass AND contype = 'c'
           AND pg_get_constraintdef(oid) LIKE '%punch_exempt OR ramadan_reduced%'
    LOOP
        EXECUTE format('ALTER TABLE public.time_employee_rules DROP CONSTRAINT %I', found);
    END LOOP;
END
$do$;

ALTER TABLE time_employee_rules
    ADD CONSTRAINT time_employee_rules_something CHECK (punch_exempt OR ramadan_reduced OR deduction_exempt),
    ADD CONSTRAINT time_employee_rules_one_exemption CHECK (NOT (punch_exempt AND deduction_exempt));
GRANT INSERT (deduction_exempt), UPDATE (deduction_exempt) ON time_employee_rules TO app_user, app_worker;

ALTER TABLE time_sheet_days ADD COLUMN deduction_exempt boolean NOT NULL DEFAULT false;
COMMENT ON COLUMN time_sheet_days.deduction_exempt IS
    'The employee was exempt from attendance deductions on this day when the sheet was confirmed (T-0284).';
GRANT INSERT (deduction_exempt) ON time_sheet_days TO app_user, app_worker;
