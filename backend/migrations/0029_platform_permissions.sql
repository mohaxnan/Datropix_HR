-- 0029 — T-0135: the permission codes of the platform crates (tenancy, access, audit).
--
-- These 8 codes were registered by the crates since Phase 2 but no migration inserted them: only the
-- demo seed and the test fixture (access::testing::seed_catalog) did. On a database built from
-- migrations only, roles::sync_system_roles failed on the role_permissions -> permissions FK, so no
-- real company could get its default roles. Rows equal the crates' PermissionDef (code, module =
-- first segment, description); the test bins/api/tests/permission_catalog.rs keeps the whole
-- registry and the migrated catalog equal from now on.
--
-- Number 0028 belongs to PR #334 (notifications). Written by claude-db (card T-0135). Additive,
-- idempotent (a demo or test database that already has the rows keeps them).

-- Permission catalog (global, no runtime grant): the codes the tenancy, access and audit crates check.
INSERT INTO permissions (code, module, description)
VALUES ('platform.company.read', 'platform', 'View the company profile and legal entities'),
       ('platform.company.update', 'platform', 'Edit the company profile and create or edit legal entities'),
       ('platform.settings.read', 'platform', 'View company settings and feature flags'),
       ('platform.settings.update', 'platform', 'Change company settings'),
       ('platform.role.read', 'platform', 'View roles and the permission catalog'),
       ('platform.role.assign', 'platform',
        'Assign and remove roles of users (only roles within the caller''s own permissions)'),
       ('platform.user.read', 'platform', 'View the company''s users and their roles'),
       ('platform.audit.read', 'platform', 'View the company''s audit log')
ON CONFLICT (code) DO NOTHING;
