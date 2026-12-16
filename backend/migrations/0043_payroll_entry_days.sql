-- 0043 — T-0198d: HR adds or takes off work days in a payroll run, with the reason.
--
-- payroll_run_entries + days: an ADDITION or DEDUCTION may say a number of whole days instead of an amount. The amount is
-- NOT stored with the entry: every calculation turns the days into money at the daily wage then in force, so a
-- corrected wage corrects the difference too. The amount that was paid stands on the payslip line, frozen with the payslip.
-- The note is required: such a difference has no other record of its reason.
--
-- version + UPDATE grant: T-0198 item 3 (HR corrects an entry of an open run) needs no migration of its own. The version lets
-- the API refuse a correction made on an old state, as access roles do (0031). app_user only. Employee,
-- run, kind, idempotency key and author have no grant, so they stay. The trigger payroll_run_entries_check_open (0020)
-- already fires on UPDATE: an entry of a run that is no longer DRAFT or CALCULATED is refused, as for INSERT and DELETE.
--
-- Additive: old rows and the code of the release before are untouched. That older code reads a row with days as an
-- entry without an amount and would pay nothing for it, so calculate a run again after a rollback.
-- Written by claude-backend (card T-0198d; 0043 reserved by claude-orch).

ALTER TABLE payroll_run_entries
    ADD COLUMN days integer CHECK (days BETWEEN 1 AND 31),
    ADD COLUMN version integer NOT NULL DEFAULT 1 CHECK (version >= 1),
    -- 0020: ((kind = 'OVERTIME') = (amount IS NULL)), the second unnamed CHECK of the table.
    DROP CONSTRAINT payroll_run_entries_check1,
    ADD CONSTRAINT payroll_run_entries_amount CHECK (
        (amount IS NULL) = (kind = 'OVERTIME' OR days IS NOT NULL)),
    ADD CONSTRAINT payroll_run_entries_days CHECK (
        days IS NULL OR (kind <> 'OVERTIME' AND name_ar IS NULL AND note IS NOT NULL AND btrim(note) <> ''));
COMMENT ON COLUMN payroll_run_entries.days IS
    'ADDITION / DEDUCTION in whole work days instead of an amount (T-0198d); the calculation sets the amount.';
COMMENT ON COLUMN payroll_run_entries.version IS 'Raised by every correction of the entry (T-0198 item 3).';
GRANT INSERT (days) ON payroll_run_entries TO app_user;
GRANT UPDATE (code, name_ar, name_en, amount, overtime_minutes, note, days, version) ON payroll_run_entries TO app_user;
