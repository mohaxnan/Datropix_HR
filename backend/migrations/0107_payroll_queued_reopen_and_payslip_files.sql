-- 0107 — T-0244 slice 4 follow-ups: the reopening of a locked run and the payslip files of a run as queued operations.
--
-- (1) The worker now reopens a locked payroll run for the member who asked (`payroll.run.reopen` queued with an
--     Idempotency-Key, payroll::run_operations). The reopening sets `reopen_count` (the trigger of 0097 sets
--     `reopened_at` with it), so app_worker gets the column right the api already has. The worker never exports a
--     bank file: `wps_exported_at` stays app_user's only.
-- (2) payroll_payslip_files  one PDF file per employee of a run, made by the queued operation `payroll.run.payslip_files`.
--     The bytes are in the `files` store (0040: object storage, encrypted with the tenant's own key, opened only
--     through a short-lived link bound to one membership). This row ties the file to its operation, run and
--     employee, and records which calculation of the run it was made from (`run_calculated_at`) and whether the run
--     was locked then: a file of an older calculation is not opened any more, and an employee opens only his own
--     file of a locked run. The file's `owner_id` is this row's `owner_ref` (owner type `payroll_payslip_file`; a
--     random uuid the worker chooses, because runtime roles never write an `id`), so the owner check of every file is
--     per employee. No foreign key to payroll_runs: a run that is not sent can be deleted
--     (0058) and its files then simply expire (the same as async_operations.subject_id). Insert-only for both runtime
--     roles; the files are removed after their lifetime by a job of the worker (files keep their own removal state).
--
-- Works with the code of the release before it: one grant and one new table, nothing else changes.
--
-- Written by claude-backend (card T-0244 S4 follow-ups; number 0107 by claude-orch: 0103-0106 belong to open PRs),
-- claude-db sign-off.

-- (1) -------------------------------------------------------------------------------------------

GRANT UPDATE (reopen_count, reopened_at) ON payroll_runs TO app_worker;

-- (2) -------------------------------------------------------------------------------------------

CREATE TABLE payroll_payslip_files (
    id                  uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id           uuid        NOT NULL REFERENCES tenants (id),
    -- The queued operation that made it.
    operation_id        uuid        NOT NULL,
    -- The payroll run (no foreign key: see the header).
    run_id              uuid        NOT NULL,
    employee_id         uuid        NOT NULL,
    -- As on the payslip, for the order of the list.
    employee_code       text        NOT NULL CHECK (employee_code ~ '^[A-Za-z0-9_-]{1,30}$'),
    file_id             uuid        NOT NULL,
    -- The `owner_id` of the file (owner type payroll_payslip_file).
    owner_ref           uuid        NOT NULL,
    -- The run's calculated_at when the file was made: the version of the payslip in it.
    run_calculated_at   timestamptz NOT NULL,
    -- The run was LOCKED when the file was made (no DRAFT mark in it).
    made_while_locked   boolean     NOT NULL,
    created_at          timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, operation_id, employee_id),
    UNIQUE (tenant_id, file_id),
    UNIQUE (tenant_id, owner_ref),
    CONSTRAINT payroll_payslip_files_operation_fk FOREIGN KEY (tenant_id, operation_id)
        REFERENCES async_operations (tenant_id, id),
    CONSTRAINT payroll_payslip_files_employee_fk FOREIGN KEY (tenant_id, employee_id)
        REFERENCES employees (tenant_id, id),
    CONSTRAINT payroll_payslip_files_file_fk FOREIGN KEY (tenant_id, file_id)
        REFERENCES files (tenant_id, id)
);
CREATE INDEX payroll_payslip_files_run ON payroll_payslip_files (tenant_id, run_id);
COMMENT ON TABLE payroll_payslip_files IS
    'Tenant-owned. One payslip PDF of a run made by a queued operation: operation, employee, file, calculation version (T-0244).';

ALTER TABLE payroll_payslip_files ENABLE ROW LEVEL SECURITY;
ALTER TABLE payroll_payslip_files FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON payroll_payslip_files
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- The worker writes the rows, the api reads them (the list of an operation, the owner check of a file). Both roles get
-- the same INSERT columns: the composite-FK probes of the isolation suite run as both. No UPDATE, no DELETE.
GRANT SELECT ON payroll_payslip_files TO app_user, app_worker;
GRANT INSERT (tenant_id, operation_id, run_id, employee_id, employee_code, file_id, owner_ref, run_calculated_at,
              made_while_locked)
    ON payroll_payslip_files TO app_user, app_worker;
