-- 0141 — T-0280 S5: notes of the payroll team on one person in one run.
--
-- payroll_run_notes (new): free text beside the amounts of a person, for whoever reads the run. It is never on a payslip, in a
-- notice or in the audit log, and no amount follows from it. The api writes it only while the run is open (crate::run_notes,
-- under the row lock of the run). `updated_at` NULL = nobody changed it since it was written.
--
-- A note belongs to its run: deleting the run deletes it (ON DELETE CASCADE, so the release before this one can still delete a
-- run that has notes); skipping the run deletes it too (crate::month_order).
--
-- Expand only: one new empty table. Rollback: drop it; lost are the notes, no amount.
--
-- Written by claude-backend (card T-0280 S5; 0141 given by claude-orch: 0136 and 0138 to 0140 belong to open branches, so the
-- gapless test stays red until they merge), claude-db sign-off pending.

CREATE TABLE payroll_run_notes (
    id                       uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                uuid        NOT NULL REFERENCES tenants (id),
    run_id                   uuid        NOT NULL,
    employee_id              uuid        NOT NULL,
    -- Free text about a person: stays under RLS, never logged or published.
    body                     text        NOT NULL CHECK (char_length(body) BETWEEN 1 AND 2000),
    created_by_membership_id uuid        NOT NULL,
    created_at               timestamptz NOT NULL DEFAULT now(),
    updated_by_membership_id uuid,
    updated_at               timestamptz,
    version                  integer     NOT NULL DEFAULT 1 CHECK (version >= 1),
    UNIQUE (tenant_id, id),
    CONSTRAINT payroll_run_notes_changed_by CHECK ((updated_by_membership_id IS NULL) = (updated_at IS NULL)),
    CONSTRAINT payroll_run_notes_run_fk FOREIGN KEY (tenant_id, run_id)
        REFERENCES payroll_runs (tenant_id, id) ON DELETE CASCADE,
    CONSTRAINT payroll_run_notes_employee_fk FOREIGN KEY (tenant_id, employee_id)
        REFERENCES employees (tenant_id, id),
    CONSTRAINT payroll_run_notes_created_by_fk FOREIGN KEY (tenant_id, created_by_membership_id)
        REFERENCES user_memberships (tenant_id, id),
    CONSTRAINT payroll_run_notes_updated_by_fk FOREIGN KEY (tenant_id, updated_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
CREATE INDEX payroll_run_notes_person ON payroll_run_notes (tenant_id, run_id, employee_id, created_at);
CREATE INDEX payroll_run_notes_employee ON payroll_run_notes (tenant_id, employee_id);
COMMENT ON TABLE payroll_run_notes IS
    'Tenant-owned. Notes of the payroll team on one person in one run; the employee never sees them (T-0280 S5).';

ALTER TABLE payroll_run_notes ENABLE ROW LEVEL SECURITY;
ALTER TABLE payroll_run_notes FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON payroll_run_notes
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
GRANT SELECT ON payroll_run_notes TO app_user, app_worker;
GRANT INSERT (tenant_id, run_id, employee_id, body, created_by_membership_id) ON payroll_run_notes TO app_user;
GRANT UPDATE (body, updated_by_membership_id, updated_at, version) ON payroll_run_notes TO app_user;
GRANT DELETE ON payroll_run_notes TO app_user;
