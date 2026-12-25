-- 0083 — T-0116 leave hardening (d669-1): HR corrects a written year end with a new line, never an edit.
--
-- leave_year_end_corrections  one correction of a written year end (`leave_year_end_lines`, 0082) of one balance:
--                             the lapsed days that stand from now on, why, and who wrote it. Insert-only: the line and
--                             every correction stay, so the history shows what the job wrote and each change after it.
--                             The newest correction of a year end is the one the balance reads.
--
-- A correction names its year end by (employee, leave type code, year end); the leave crate checks that the line
-- exists before it writes (as `leave_balances` and the lines themselves, the code has no FK to a type version).
-- Works with the code of the release before it: a new table, no row written; the old code never reads it. Day counts,
-- dates, codes and HR's short reason only. No new permission: `leave.type.manage` on the employee writes,
-- `leave.request.read` reads. The api and the worker get the same rights, as on every leave table; nobody may change or
-- delete a correction.
--
-- Written by claude-backend (T-0116 leave batch; 0083 = the next free number on main, checked before writing);
-- claude-db APPROVE on PR #681 (comment 8074831569, records PR #682).

CREATE TABLE leave_year_end_corrections (
    id                          uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                   uuid        NOT NULL REFERENCES tenants (id),
    employee_id                 uuid        NOT NULL,
    leave_type_code             text        NOT NULL CHECK (leave_type_code ~ '^[a-z][a-z0-9_]{0,30}$'),
    -- The year end corrected (the first day of the next leave year), as on its line.
    year_end                    date        NOT NULL,
    lapsed_x100                 bigint      NOT NULL CHECK (lapsed_x100 BETWEEN 0 AND 3660000),
    reason                      text        NOT NULL CHECK (char_length(reason) BETWEEN 3 AND 300),
    corrected_by_membership_id  uuid        NOT NULL,
    -- clock_timestamp(): two corrections in one transaction still keep their order.
    created_at                  timestamptz NOT NULL DEFAULT clock_timestamp(),
    UNIQUE (tenant_id, id),
    CONSTRAINT leave_year_end_corrections_employee_fk FOREIGN KEY (tenant_id, employee_id)
        REFERENCES employees (tenant_id, id),
    CONSTRAINT leave_year_end_corrections_corrected_by_fk FOREIGN KEY (tenant_id, corrected_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
CREATE INDEX leave_year_end_corrections_line_idx
    ON leave_year_end_corrections (tenant_id, employee_id, leave_type_code, year_end, created_at DESC);
COMMENT ON TABLE leave_year_end_corrections IS
    'Tenant-owned, insert-only. HR''s correction of a written leave year end: the lapsed days that stand, why (T-0116 d669-1).';

ALTER TABLE leave_year_end_corrections ENABLE ROW LEVEL SECURITY;
ALTER TABLE leave_year_end_corrections FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON leave_year_end_corrections
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

GRANT SELECT ON leave_year_end_corrections TO app_user, app_worker;
GRANT INSERT (tenant_id, employee_id, leave_type_code, year_end, lapsed_x100, reason, corrected_by_membership_id)
    ON leave_year_end_corrections TO app_user, app_worker;
