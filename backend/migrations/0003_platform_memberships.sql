-- T-0009 · Tenant-owned membership tables. Standard tenant-table pattern (ADR-0002 §1-3, A1.5):
--   tenant_id NOT NULL + FK to tenants · UNIQUE (tenant_id, id) · composite FKs between tenant tables
--   ENABLE + FORCE RLS · policy `tenant_isolation` with the NULLIF expression for USING and WITH CHECK
-- Extra policy `definer_read` lets ONLY app_definer (owner of the auth_* functions) read across tenants.
-- Phase 2 adds the per-tenant `roles` catalog; `role_code` then gets a composite FK to it.

CREATE TABLE user_memberships (
    id          uuid        PRIMARY KEY,
    tenant_id   uuid        NOT NULL REFERENCES tenants (id),
    user_id     uuid        NOT NULL REFERENCES users (id),
    status      text        NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'suspended')),
    created_at  timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, user_id)
);
CREATE INDEX user_memberships_user_id ON user_memberships (user_id);

CREATE TABLE membership_roles (
    id             uuid        PRIMARY KEY,
    tenant_id      uuid        NOT NULL REFERENCES tenants (id),
    membership_id  uuid        NOT NULL,
    role_code      text        NOT NULL CHECK (role_code ~ '^[a-z][a-z0-9_.]{0,62}$'),
    created_at     timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, membership_id, role_code),
    FOREIGN KEY (tenant_id, membership_id) REFERENCES user_memberships (tenant_id, id) ON DELETE CASCADE
);

ALTER TABLE user_memberships ENABLE ROW LEVEL SECURITY;
ALTER TABLE user_memberships FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON user_memberships
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
CREATE POLICY definer_read ON user_memberships FOR SELECT TO app_definer USING (true);

ALTER TABLE membership_roles ENABLE ROW LEVEL SECURITY;
ALTER TABLE membership_roles FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON membership_roles
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
CREATE POLICY definer_read ON membership_roles FOR SELECT TO app_definer USING (true);

GRANT SELECT, INSERT, UPDATE, DELETE ON user_memberships, membership_roles TO app_user, app_worker;
GRANT SELECT ON user_memberships, membership_roles TO app_definer;
