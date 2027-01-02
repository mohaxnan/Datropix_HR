-- 0147 — T-0280 S5: the last file of entries that was saved in a run.
--
-- payroll_run_entry_files (new): at most one row per run: when, by whom, how many rows were saved, were there already or were
-- refused, and the refused rows (row number, employee number, reason codes) for whoever corrects them. Never an amount, a name or
-- a note of the file. The next saved file replaces the row; the lock of the run, a reopening and a job 30 days after the file was
-- saved empty `refused_rows` and keep the counts. The worker empties them too: a queued lock and that job run as app_worker.
--
-- It belongs to its run: deleting the run deletes it (ON DELETE CASCADE, so the release before this one can still delete a run
-- that has one); skipping the run deletes it too (crate::month_order).
--
-- Expand only: one new empty table. The release before neither reads nor writes it; a run it locks keeps the refused rows, which
-- nobody can read any more (the api answers them for an open run only). Rollback: drop it; lost is what the last file said.
--
-- Written by claude-backend (card T-0280 S5; 0147 given by claude-orch); the claude-db sign-off and the hash are in AREA.md.

CREATE TABLE payroll_run_entry_files (
    id                     uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id              uuid        NOT NULL REFERENCES tenants (id),
    run_id                 uuid        NOT NULL,
    saved_by_membership_id uuid        NOT NULL,
    saved_at               timestamptz NOT NULL DEFAULT clock_timestamp(),
    saved                  integer     NOT NULL CHECK (saved >= 0),
    already_saved          integer     NOT NULL CHECK (already_saved >= 0),
    refused                integer     NOT NULL CHECK (refused >= 0),
    -- [{"row": 3, "employee_code": "E1", "problems": [{"field": "amount", "code": "REQUIRED"}]}]
    refused_rows           jsonb       NOT NULL DEFAULT '[]'
        CONSTRAINT payroll_run_entry_files_rows CHECK (jsonb_typeof(refused_rows) = 'array'),
    UNIQUE (tenant_id, id),
    CONSTRAINT payroll_run_entry_files_one_per_run UNIQUE (tenant_id, run_id),
    CONSTRAINT payroll_run_entry_files_run_fk FOREIGN KEY (tenant_id, run_id)
        REFERENCES payroll_runs (tenant_id, id) ON DELETE CASCADE,
    CONSTRAINT payroll_run_entry_files_saved_by_fk FOREIGN KEY (tenant_id, saved_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
COMMENT ON TABLE payroll_run_entry_files IS
    'Tenant-owned. The last file of entries saved in a run: counts and refused rows, no amounts and no names (T-0280 S5).';

ALTER TABLE payroll_run_entry_files ENABLE ROW LEVEL SECURITY;
ALTER TABLE payroll_run_entry_files FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON payroll_run_entry_files
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
GRANT SELECT ON payroll_run_entry_files TO app_user, app_worker;
GRANT INSERT (tenant_id, run_id, saved_by_membership_id, saved, already_saved, refused, refused_rows)
    ON payroll_run_entry_files TO app_user;
GRANT UPDATE (saved_by_membership_id, saved_at, saved, already_saved, refused, refused_rows)
    ON payroll_run_entry_files TO app_user;
GRANT DELETE ON payroll_run_entry_files TO app_user;
GRANT UPDATE (refused_rows) ON payroll_run_entry_files TO app_worker;
