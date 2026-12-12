-- SYNTHETIC demo company (T-0115, T-0132). Invented names and numbers only: no real person, no real company, e-mails
-- on the reserved `.test` domain. Run by scripts/demo-up.sh inside the demo `db` container:
--
--   psql -U postgres -d datropix -v issuer=<OIDC issuer> -v admin_sub=<KC id> -v employee_sub=<KC id> \
--        -v hr_sub=<KC id> -v payroll_sub=<KC id> -v manager_sub=<KC id> -v employee2_sub=<KC id> -f /demo/seed.sql
--
-- Same pattern as infra/monitoring/restore-drill/synthetic-seed.sql: global rows as app_migrator (owner, no RLS on
-- global tables), tenant rows as app_user inside one transaction with the tenant context set (RLS WITH CHECK runs).
-- Idempotent: if the demo tenant exists, nothing is written (reset = scripts/demo-down.sh, then demo-up.sh).
--
-- Roles and permissions are NOT listed here (T-0132): `demo-seed-access roles` creates the default roles from the
-- code registry (access::roles::sync_system_roles, the same call a new company gets), the custom payroll_officer
-- role and every demo user's assignments (backend/bins/api/src/demo.rs, DEMO_USERS), then fails if a catalog
-- permission reaches nobody. The user ids below are the fixed ids of that file: keep both in step.

\set ON_ERROR_STOP on
\set tenant '''d3000000-0000-4000-a000-000000000001'''
\set admin_user '''d3000000-0000-4000-b000-000000000001'''
\set employee_user '''d3000000-0000-4000-b000-000000000002'''
\set hr_user '''d3000000-0000-4000-b000-000000000003'''
\set payroll_user '''d3000000-0000-4000-b000-000000000004'''
\set manager_user '''d3000000-0000-4000-b000-000000000005'''
\set employee2_user '''d3000000-0000-4000-b000-000000000006'''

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
       (:employee_user::uuid, 'employee.demo@demo.example.test', :'issuer', :'employee_sub'),
       (:hr_user::uuid, 'hr.demo@demo.example.test', :'issuer', :'hr_sub'),
       (:payroll_user::uuid, 'payroll.demo@demo.example.test', :'issuer', :'payroll_sub'),
       (:manager_user::uuid, 'manager.demo@demo.example.test', :'issuer', :'manager_sub'),
       (:employee2_user::uuid, 'employee2.demo@demo.example.test', :'issuer', :'employee2_sub');

-- Global permission catalog rows of the platform codes (later modules add theirs in their own migrations).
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
       (:tenant::uuid, :employee_user::uuid),
       (:tenant::uuid, :hr_user::uuid),
       (:tenant::uuid, :payroll_user::uuid),
       (:tenant::uuid, :manager_user::uuid),
       (:tenant::uuid, :employee2_user::uuid);
COMMIT;

\connect datropix app_user
BEGIN;
SELECT set_config('app.tenant_id', :tenant, true) AS tenant_context \gset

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

\echo 'demo seed: 1 company, 2 legal entities, 6 users (roles next: demo-seed-access roles)'
-- People (40 synthetic employees) are seeded next by scripts/demo-up.sh through the api's
-- demo-seed-people binary, because identity numbers must be encrypted with the tenant keyring.
