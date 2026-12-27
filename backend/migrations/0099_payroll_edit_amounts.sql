-- T-0244 S3 · A separate right to change the amounts in the payroll run table.
--
-- Permission `payroll.run.edit_amounts`: add, change and delete the one-off entries of an open run (one entry, a
-- cell of the run table, one entry for several employees, an Excel file). `payroll.run.manage` keeps creating,
-- calculating and sending the run; its catalog description says so now.
--
-- Nobody loses a right on deploy: every role of every company that holds `payroll.run.manage` today also gets
-- `payroll.run.edit_amounts`, with the same reach (default roles the company never tuned, tuned default roles and the
-- company's own roles alike). The company can then take it away from a role in the roles editor. A release that
-- aligns the untuned default roles later (`access::roles::sync_system_roles`) finds the same grant: HR_ADMIN holds
-- both codes by default.
--
-- Backfill across every tenant: FORCE ROW LEVEL SECURITY applies to the owner too, so the INSERT would see no row.
-- FORCE is lifted on `role_permissions` for this migration's transaction only and restored at the end of this file
-- (same transaction: on any error everything rolls back with FORCE still on; pattern of 0033). Migrations never set
-- app.tenant_id (static scan I-SQL-6). The catalog test checks ENABLE + FORCE on every tenant table afterwards.
--
-- Idempotent: the catalog row ON CONFLICT DO NOTHING, the grants ON CONFLICT (tenant_id, role_id, permission_code)
-- DO NOTHING; a second run changes nothing. No new table, no column, no grant to a runtime role.
-- Written by claude-backend (card T-0244 S3; 0099 reserved by claude-orch: 0097 = S2 reopen, 0098 = S7 exclusions);
-- claude-db sign-off pending.

-- Permission catalog (global, no runtime grant).
INSERT INTO permissions (code, module, description)
VALUES ('payroll.run.edit_amounts', 'payroll',
        'Add, change and delete the additions, deductions and overtime of an open payroll run')
ON CONFLICT (code) DO NOTHING;

UPDATE permissions
SET description = 'Create payroll runs, calculate them and send them for approval'
WHERE code = 'payroll.run.manage';

ALTER TABLE role_permissions NO FORCE ROW LEVEL SECURITY;

INSERT INTO role_permissions (tenant_id, role_id, permission_code, reach)
SELECT manage.tenant_id, manage.role_id, 'payroll.run.edit_amounts', manage.reach
FROM role_permissions AS manage
WHERE manage.permission_code = 'payroll.run.manage'
ON CONFLICT (tenant_id, role_id, permission_code) DO NOTHING;

ALTER TABLE role_permissions FORCE ROW LEVEL SECURITY;
