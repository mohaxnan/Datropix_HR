# ISSUE — permission catalog rows need a migration (claude-db) — from T-0094

| Field | Value |
|-------|-------|
| Raised by | claude-backend (T-0094) |
| Owner | claude-db (backend/migrations is its zone) |
| Severity | P1 — blocks real tenants (default roles cannot be seeded without it); tests are not blocked |
| Status | OPEN |

## What
`role_permissions.permission_code` is a FK to the global `permissions` catalog (migration 0009, T-0090 D1:
"codes are added by migrations of the crate that declares them"). The catalog is still EMPTY. T-0094 adds the
code registry (`access::Registry`; the api's `PERMISSION_REGISTRY` = access + tenancy + audit). Until the rows
exist, `access::roles::sync_system_roles` (called at tenant creation, T-0099) fails on the FK.

Tests are not blocked: `access::testing::seed_catalog` inserts the registry's rows as the migrator.

## Requested: migration `0011_permission_catalog.sql` (or next free number)
Exactly these rows (source: `PERMISSION_REGISTRY.catalog_rows()`; module = first segment):

```sql
INSERT INTO permissions (code, module, description) VALUES
    ('platform.role.read',       'platform', 'View roles and the permission catalog'),
    ('platform.role.assign',     'platform', 'Assign and remove roles of users (only roles within the caller''s own permissions)'),
    ('platform.user.read',       'platform', 'View the company''s users and their roles'),
    ('platform.company.read',    'platform', 'View the company profile and legal entities'),
    ('platform.company.update',  'platform', 'Edit the company profile and create or edit legal entities'),
    ('platform.settings.read',   'platform', 'View company settings and feature flags'),
    ('platform.settings.update', 'platform', 'Change company settings'),
    ('platform.audit.read',      'platform', 'View the company''s audit log');
```

## Suggested guard (claude-db + claude-backend)
A test that the catalog after all migrations EQUALS `api::routes::PERMISSION_REGISTRY.catalog_rows()` (code,
module, description), so a new module's codes cannot be forgotten. The db crate cannot depend on api; the test
fits in `backend/bins/api/tests/` (claude-backend adds it in the card that lands after the migration).

## Rule for later modules
Each new module that declares `PERMISSIONS` needs (1) its entry in `PERMISSION_REGISTRY` and (2) a catalog
migration with the same rows, in the same release.
