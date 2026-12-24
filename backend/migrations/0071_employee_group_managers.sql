-- 0071 — T-0240: the extra managers of an employee group.
--
-- (1) employee_group_managers  an employee of the company who manages the group beside its main manager
--                              (`employee_groups.manager_employee_id`, 0068). The api allows 0–10 per group, each
--                              once, never the main manager, and only when the group has a main manager.
--
-- Managers are stored only: no approver is assumed. They matter where a workflow step or a role scope names them
-- (none does yet). Deleting a group deletes its managers (cascade); an employee who manages a group cannot be
-- deleted (no cascade on the employee).
--
-- Works with the code of the release before it: one new table, no row is written, nothing else changes. Ids only,
-- no personal data. No new permission: `people.employee.write` changes groups, `people.employee.read` reads them.
-- The api and the worker get the same rights (the worker evaluates groups too).
--
-- Written by claude-backend (card T-0240; number 0071 given by claude-orch, 0070 = employee list views, which
-- merges first); sign-off of claude-db pending.

CREATE TABLE employee_group_managers (
    id           uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id    uuid        NOT NULL REFERENCES tenants (id),
    group_id     uuid        NOT NULL,
    employee_id  uuid        NOT NULL,
    created_at   timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    -- A person manages one group once.
    CONSTRAINT employee_group_managers_unique UNIQUE (tenant_id, group_id, employee_id),
    CONSTRAINT employee_group_managers_group_fk FOREIGN KEY (tenant_id, group_id)
        REFERENCES employee_groups (tenant_id, id) ON DELETE CASCADE,
    CONSTRAINT employee_group_managers_employee_fk FOREIGN KEY (tenant_id, employee_id)
        REFERENCES employees (tenant_id, id)
);
-- "Which groups does this employee manage" (a future role scope reads it).
CREATE INDEX employee_group_managers_employee ON employee_group_managers (tenant_id, employee_id);
COMMENT ON TABLE employee_group_managers IS
    'Tenant-owned. An extra manager of an employee group, beside its main manager (T-0240).';

ALTER TABLE employee_group_managers ENABLE ROW LEVEL SECURITY;
ALTER TABLE employee_group_managers FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON employee_group_managers
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- A change of the managers replaces them.
GRANT SELECT, DELETE ON employee_group_managers TO app_user, app_worker;
GRANT INSERT (tenant_id, group_id, employee_id) ON employee_group_managers TO app_user, app_worker;
