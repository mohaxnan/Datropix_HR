-- 0146 — T-0280 S3o: overtime can be paid by hand outside the payroll run, as an entered addition can since 0138.
--
-- (1) payroll_run_entries: an OVERTIME entry may have payment_way = OUTSIDE_RUN. It has minutes and no amount, so the CHECK of 0138
-- is widened for it.
-- (2) payroll_runs.sheet_overtime_way: how the overtime of the attendance sheets was paid when the run was last calculated. Written by
-- the calculation; a sent or locked run keeps it. IN_RUN is what every run did until now.
--
-- No row changes. The release before runs on it: it writes neither. It would pay such an entry with the salary, so the first one is
-- saved after the last api and worker of that release are gone.
--
-- Written by claude-backend (card T-0280 S3o; 0146 given by claude-orch), claude-db sign-off pending.

ALTER TABLE payroll_run_entries
    DROP CONSTRAINT payroll_run_entries_outside_run,
    ADD CONSTRAINT payroll_run_entries_outside_run CHECK (
        payment_way = 'IN_RUN' OR (kind = 'ADDITION' AND amount IS NOT NULL) OR kind = 'OVERTIME');

ALTER TABLE payroll_runs
    ADD COLUMN sheet_overtime_way text NOT NULL DEFAULT 'IN_RUN'
        CONSTRAINT payroll_runs_sheet_overtime_way CHECK (sheet_overtime_way IN ('IN_RUN', 'OUTSIDE_RUN'));
COMMENT ON COLUMN payroll_runs.sheet_overtime_way IS
    'How the overtime of the attendance sheets was paid at the last calculation (T-0280).';
-- The worker calculates too (a calculation asked with an Idempotency-Key runs there).
GRANT UPDATE (sheet_overtime_way) ON payroll_runs TO app_user, app_worker;
