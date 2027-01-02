-- 0157 — T-0290 S-D: the right to take the list of settlements out as a file.
--
-- permissions: eos.settlement.export. Every role that holds eos.settlement.manage today gets it, with the same reach; the company can
-- take it away from a role. Pattern of 0099. New companies get it with the default role of the code (`eos::PERMISSIONS`: HR admin; the
-- owner holds every right). No role template holds eos.settlement.manage, so none gets this one.
--
-- No settlement is read or written. Expand only: the release before does not ask for it. Rollback: delete the rows of this code from
-- role_permissions, then from permissions.
--
-- Written by claude-backend (card T-0290 S-D; 0157 given by claude-orch: 0148 to 0156 belong to open branches, so the gapless test
-- stays red until they merge), claude-db sign-off pending.

INSERT INTO permissions (code, module, description)
VALUES ('eos.settlement.export', 'eos', 'Take the list of end-of-service settlements out as an Excel file')
ON CONFLICT (code) DO NOTHING;

-- FORCE RLS would hide every row from the migrator; restored in this transaction (pattern of 0033 and 0099).
ALTER TABLE role_permissions NO FORCE ROW LEVEL SECURITY;
INSERT INTO role_permissions (tenant_id, role_id, permission_code, reach)
SELECT manage.tenant_id, manage.role_id, 'eos.settlement.export', manage.reach
FROM role_permissions AS manage
WHERE manage.permission_code = 'eos.settlement.manage'
ON CONFLICT (tenant_id, role_id, permission_code) DO NOTHING;
ALTER TABLE role_permissions FORCE ROW LEVEL SECURITY;
