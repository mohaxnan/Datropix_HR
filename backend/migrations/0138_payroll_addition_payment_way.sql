-- 0138 — T-0280 S3f: an addition can be paid outside the payroll run. Which ways an item has is set per item, for the company or
-- one pay group; every entry of a run says which way it takes.
--
-- (1) payroll_item_settings.default_way (new, NULL): with payment_way = BOTH, the way an entry takes when nobody chooses. The
--     CHECK asks for it only with BOTH and lets it stand without: the release before writes payment_way alone, and the value is
--     then not read. Outside the run, or both, only for an ADDITION. Row level security and the version of the row are those
--     of 0131.
-- (2) payroll_run_entries.payment_way (new, IN_RUN): every entry that exists was paid with the run and stays so; no run, payslip
--     or amount is read or written. OUTSIDE_RUN only for an ADDITION with an amount: days are priced by the run.
--     The worker writes neither column.
--
-- Expand only, no backfill; two CHECKs are validated by one scan of their table. The release before runs on it and states no such
-- value. Once one is saved it does not know it and would pay an entry OUTSIDE_RUN with the salary: both values are first used
-- after the last api and worker of that release are gone, and before it is brought back no open run may have such an entry.
--
-- Written by claude-backend (card T-0280 S3f; 0138 given by claude-orch), claude-db sign-off pending.

ALTER TABLE payroll_item_settings
    ADD COLUMN default_way text CONSTRAINT payroll_item_settings_default_way CHECK (default_way IN ('IN_RUN', 'OUTSIDE_RUN')),
    ADD CONSTRAINT payroll_item_settings_default_way_stated CHECK (
        payment_way IS DISTINCT FROM 'BOTH' OR default_way IS NOT NULL),
    ADD CONSTRAINT payroll_item_settings_way_kind CHECK (
        item_kind = 'ADDITION' OR payment_way IS NULL OR payment_way = 'IN_RUN');
COMMENT ON COLUMN payroll_item_settings.default_way IS
    'Read only with payment_way = BOTH: the way an entry takes when none is chosen (T-0280).';
GRANT INSERT (default_way), UPDATE (default_way) ON payroll_item_settings TO app_user;

ALTER TABLE payroll_run_entries
    ADD COLUMN payment_way text NOT NULL DEFAULT 'IN_RUN'
        CONSTRAINT payroll_run_entries_payment_way CHECK (payment_way IN ('IN_RUN', 'OUTSIDE_RUN')),
    ADD CONSTRAINT payroll_run_entries_outside_run CHECK (
        payment_way = 'IN_RUN' OR (kind = 'ADDITION' AND amount IS NOT NULL));
COMMENT ON COLUMN payroll_run_entries.payment_way IS
    'OUTSIDE_RUN: recorded and shown, paid by hand; in no payslip amount, total or bank file of the run (T-0280).';
GRANT INSERT (payment_way), UPDATE (payment_way) ON payroll_run_entries TO app_user;
