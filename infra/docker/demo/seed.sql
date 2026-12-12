-- SYNTHETIC demo company (T-0115). Invented names and numbers only: no real person, no real company, e-mails on the
-- reserved `.test` domain. Run by scripts/demo-up.sh inside the demo `db` container:
--
--   psql -U postgres -d datropix -v issuer=<OIDC issuer> -v admin_sub=<KC id> -v employee_sub=<KC id> -f /demo/seed.sql
--
-- Same pattern as infra/monitoring/restore-drill/synthetic-seed.sql: global rows as app_migrator (owner, no RLS on
-- global tables), tenant rows as app_user inside one transaction with the tenant context set (RLS WITH CHECK runs).
-- Idempotent: if the demo tenant exists, nothing is written (reset = scripts/demo-down.sh, then demo-up.sh).
--
-- Default roles + their permissions mirror the code registry (access::registry::DefaultRole and each crate's
-- PERMISSIONS: tenancy, access, audit). OWNER holds every code. If a module adds a permission, add it here too
-- (the demo smoke test fails on a 403 of the company screen otherwise).

\set ON_ERROR_STOP on
\set tenant '''d3000000-0000-4000-a000-000000000001'''
\set admin_user '''d3000000-0000-4000-b000-000000000001'''
\set employee_user '''d3000000-0000-4000-b000-000000000002'''

\connect datropix app_migrator
SELECT EXISTS (SELECT 1 FROM tenants WHERE id = :tenant::uuid) AS already_seeded \gset
\if :already_seeded
  \echo 'demo seed: already present, nothing written'
  \quit
\endif

BEGIN;
INSERT INTO tenants (id, name_ar, name_en)
VALUES (:tenant::uuid, 'شركة داتروبكس التجريبية', 'Datropix Demo Company');

-- Linked to the Keycloak accounts created by keycloak-setup.mjs (issuer + subject, set once).
INSERT INTO users (id, email, kc_issuer, kc_subject)
VALUES (:admin_user::uuid, 'tenant.admin@demo.example.test', :'issuer', :'admin_sub'),
       (:employee_user::uuid, 'employee.demo@demo.example.test', :'issuer', :'employee_sub');

-- Global permission catalog (codes registered by the api today).
INSERT INTO permissions (code, module, description)
VALUES ('platform.company.read', 'platform', 'View the company profile and legal entities'),
       ('platform.company.update', 'platform', 'Edit the company profile and create or edit legal entities'),
       ('platform.settings.read', 'platform', 'View company settings and feature flags'),
       ('platform.settings.update', 'platform', 'Change company settings'),
       ('platform.role.read', 'platform', 'View roles and the permission catalog'),
       ('platform.role.assign', 'platform', 'Assign and remove roles of users (only roles within the caller''s own permissions)'),
       ('platform.user.read', 'platform', 'View the company''s users and their roles'),
       ('platform.audit.read', 'platform', 'View the company''s audit log')
ON CONFLICT (code) DO NOTHING;

-- Memberships: only the owner role (or the invite-accept door) may insert them, never a runtime role.
SELECT set_config('app.tenant_id', :tenant, true) AS tenant_context \gset
INSERT INTO user_memberships (tenant_id, user_id)
VALUES (:tenant::uuid, :admin_user::uuid),
       (:tenant::uuid, :employee_user::uuid);
COMMIT;

\connect datropix app_user
BEGIN;
SELECT set_config('app.tenant_id', :tenant, true) AS tenant_context \gset

INSERT INTO roles (tenant_id, code, name_ar, name_en, is_system)
VALUES (:tenant::uuid, 'owner', 'مالك الشركة', 'Owner', true),
       (:tenant::uuid, 'hr_admin', 'مدير الموارد البشرية', 'HR administrator', true),
       (:tenant::uuid, 'hr_officer', 'أخصائي الموارد البشرية', 'HR officer', true),
       (:tenant::uuid, 'manager', 'مدير مباشر', 'Manager', true),
       (:tenant::uuid, 'employee', 'موظف', 'Employee', true);

INSERT INTO role_permissions (tenant_id, role_id, permission_code)
SELECT r.tenant_id, r.id, g.code
FROM roles AS r
JOIN (VALUES ('owner', 'platform.company.read'), ('owner', 'platform.company.update'),
             ('owner', 'platform.settings.read'), ('owner', 'platform.settings.update'),
             ('owner', 'platform.role.read'), ('owner', 'platform.role.assign'),
             ('owner', 'platform.user.read'), ('owner', 'platform.audit.read'),
             ('hr_admin', 'platform.company.read'), ('hr_admin', 'platform.company.update'),
             ('hr_admin', 'platform.settings.read'), ('hr_admin', 'platform.role.read'),
             ('hr_admin', 'platform.user.read'), ('hr_admin', 'platform.audit.read'),
             ('hr_officer', 'platform.company.read'), ('hr_officer', 'platform.settings.read'),
             -- T-0117 people (codes in the catalog from migration 0016).
             ('owner', 'people.employee.read'), ('owner', 'people.employee.write'),
             ('hr_admin', 'people.employee.read'), ('hr_admin', 'people.employee.write'),
             ('hr_officer', 'people.employee.read'), ('hr_officer', 'people.employee.write'),
             -- T-0113 approvals + T-0118 leave (catalog rows from migrations 0016 / 0017), as the code
             -- registry declares them (approvals::PERMISSIONS, leave::PERMISSIONS).
             ('owner', 'approvals.type.read'), ('owner', 'approvals.type.manage'),
             ('owner', 'approvals.request.submit'), ('owner', 'approvals.request.submit_on_behalf'),
             ('owner', 'approvals.request.read'), ('owner', 'approvals.request.cancel_any'),
             ('owner', 'approvals.delegation.manage_own'), ('owner', 'approvals.delegation.manage'),
             ('owner', 'leave.request.read'), ('owner', 'leave.request.submit'),
             ('owner', 'leave.request.submit_on_behalf'), ('owner', 'leave.type.manage'),
             ('hr_admin', 'approvals.type.read'), ('hr_admin', 'approvals.type.manage'),
             ('hr_admin', 'approvals.request.submit'), ('hr_admin', 'approvals.request.submit_on_behalf'),
             ('hr_admin', 'approvals.request.read'), ('hr_admin', 'approvals.request.cancel_any'),
             ('hr_admin', 'approvals.delegation.manage_own'), ('hr_admin', 'approvals.delegation.manage'),
             ('hr_admin', 'leave.request.read'), ('hr_admin', 'leave.request.submit'),
             ('hr_admin', 'leave.request.submit_on_behalf'), ('hr_admin', 'leave.type.manage'),
             ('hr_officer', 'approvals.type.read'), ('hr_officer', 'approvals.request.submit'),
             ('hr_officer', 'approvals.request.submit_on_behalf'), ('hr_officer', 'approvals.request.read'),
             ('hr_officer', 'approvals.delegation.manage_own'),
             ('hr_officer', 'leave.request.read'), ('hr_officer', 'leave.request.submit'),
             ('hr_officer', 'leave.request.submit_on_behalf'),
             ('manager', 'approvals.type.read'), ('manager', 'approvals.request.submit'),
             ('manager', 'approvals.delegation.manage_own'),
             ('manager', 'leave.request.read'), ('manager', 'leave.request.submit'),
             ('employee', 'approvals.type.read'), ('employee', 'approvals.request.submit'),
             ('employee', 'approvals.delegation.manage_own'),
             ('employee', 'leave.request.read'), ('employee', 'leave.request.submit'),
             -- T-0120 attendance (catalog rows from migration 0019), as attendance::PERMISSIONS declares them.
             ('owner', 'time.attendance.read'), ('owner', 'time.punch.manage'), ('owner', 'time.shift.manage'),
             ('owner', 'time.correction.submit'), ('owner', 'time.correction.submit_on_behalf'),
             ('hr_admin', 'time.attendance.read'), ('hr_admin', 'time.punch.manage'), ('hr_admin', 'time.shift.manage'),
             ('hr_admin', 'time.correction.submit'), ('hr_admin', 'time.correction.submit_on_behalf'),
             ('hr_officer', 'time.attendance.read'), ('hr_officer', 'time.punch.manage'),
             ('hr_officer', 'time.correction.submit'), ('hr_officer', 'time.correction.submit_on_behalf'),
             ('manager', 'time.attendance.read'), ('manager', 'time.correction.submit'),
             ('employee', 'time.attendance.read'), ('employee', 'time.correction.submit'),
             -- T-0121 payroll (catalog rows from migration 0020), as payroll::PERMISSIONS declares them.
             ('owner', 'payroll.run.read'), ('owner', 'payroll.run.manage'), ('owner', 'payroll.run.lock'),
             ('owner', 'payroll.run.export'), ('owner', 'payroll.component.manage'),
             ('hr_admin', 'payroll.run.read'), ('hr_admin', 'payroll.run.manage'), ('hr_admin', 'payroll.run.lock'),
             ('hr_admin', 'payroll.run.export'), ('hr_admin', 'payroll.component.manage'),
             ('hr_officer', 'payroll.run.read'),
             -- T-0122 loans + end of service (catalog rows from migration 0021), as loans::PERMISSIONS and
             -- eos::PERMISSIONS declare them.
             ('owner', 'loans.loan.read'), ('owner', 'loans.loan.request'), ('owner', 'loans.loan.request_on_behalf'),
             ('owner', 'loans.loan.manage'), ('owner', 'eos.settlement.read'), ('owner', 'eos.settlement.manage'),
             ('owner', 'eos.rule.manage'),
             ('hr_admin', 'loans.loan.read'), ('hr_admin', 'loans.loan.request'),
             ('hr_admin', 'loans.loan.request_on_behalf'), ('hr_admin', 'loans.loan.manage'),
             ('hr_admin', 'eos.settlement.read'), ('hr_admin', 'eos.settlement.manage'), ('hr_admin', 'eos.rule.manage'),
             ('hr_officer', 'loans.loan.read'), ('hr_officer', 'loans.loan.request'),
             ('hr_officer', 'loans.loan.request_on_behalf'), ('hr_officer', 'eos.settlement.read'),
             ('manager', 'loans.loan.read'), ('manager', 'loans.loan.request'),
             ('employee', 'loans.loan.read'), ('employee', 'loans.loan.request'),
             -- T-0124 custody + discipline (catalog rows from migration 0022), as custody::PERMISSIONS and
             -- discipline::PERMISSIONS declare them.
             ('owner', 'custody.asset.read'), ('owner', 'custody.asset.manage'), ('owner', 'custody.assignment.read'),
             ('owner', 'custody.assignment.manage'), ('owner', 'discipline.violation.read'),
             ('owner', 'discipline.violation.record'), ('owner', 'discipline.rule.manage'),
             ('hr_admin', 'custody.asset.read'), ('hr_admin', 'custody.asset.manage'),
             ('hr_admin', 'custody.assignment.read'), ('hr_admin', 'custody.assignment.manage'),
             ('hr_admin', 'discipline.violation.read'), ('hr_admin', 'discipline.violation.record'),
             ('hr_admin', 'discipline.rule.manage'),
             ('hr_officer', 'custody.asset.read'), ('hr_officer', 'custody.asset.manage'),
             ('hr_officer', 'custody.assignment.read'), ('hr_officer', 'custody.assignment.manage'),
             ('hr_officer', 'discipline.violation.read'), ('hr_officer', 'discipline.violation.record'),
             ('manager', 'custody.assignment.read'), ('manager', 'discipline.violation.read'),
             ('employee', 'custody.assignment.read'), ('employee', 'discipline.violation.read'))
  AS g(role_code, code) ON g.role_code = r.code;

-- tenant.admin = OWNER over the whole company; employee.demo = EMPLOYEE (own data only).
INSERT INTO membership_roles (tenant_id, membership_id, role_code, role_id, scope)
SELECT m.tenant_id, m.id, r.code, r.id, CASE r.code WHEN 'owner' THEN 'ALL' ELSE 'SELF' END
FROM user_memberships AS m
JOIN roles AS r ON r.code = CASE m.user_id WHEN :admin_user::uuid THEN 'owner' ELSE 'employee' END;

-- Two legal entities (invented numbers in the valid formats; not real establishments).
INSERT INTO legal_entities (tenant_id, name_ar, name_en, unified_number, cr_number, mhrsd_office_code,
                            mhrsd_sequence, gosi_registration_no, address_building_no, address_street,
                            address_district, address_city, address_postal_code, address_additional_no)
VALUES (:tenant::uuid, 'داتروبكس التجريبية - الرياض', 'Datropix Demo - Riyadh', '7000000101', '1010000101',
        '1', '000101', '900000101', '1234', 'شارع تجريبي', 'حي تجريبي', 'الرياض', '12345', '5678'),
       (:tenant::uuid, 'داتروبكس التجريبية - جدة', 'Datropix Demo - Jeddah', '7000000202', '4030000202',
        '2', '000202', '900000202', '4321', 'شارع تجريبي', 'حي تجريبي', 'جدة', '23456', '8765');

-- Company display names (the profile screen reads them from settings, T-0090 D9).
INSERT INTO tenant_settings (tenant_id, key, value_type, value)
VALUES (:tenant::uuid, 'company.display_name_ar', 'string', '"داتروبكس التجريبية"'),
       (:tenant::uuid, 'company.display_name_en', 'string', '"Datropix Demo"');
COMMIT;

\echo 'demo seed: 1 company, 2 legal entities, 2 users (tenant.admin = owner, employee.demo = employee)'
-- People (40 synthetic employees) are seeded next by scripts/demo-up.sh through the api's
-- demo-seed-people binary, because identity numbers must be encrypted with the tenant keyring.
