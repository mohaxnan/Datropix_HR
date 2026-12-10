-- T-0090 · Phase 2 schema A, part 2: tables of the `access` crate (spec platform-core §2; domain-model §1).
--   permissions        GLOBAL catalog of permission codes (ADR-0002 A1.1 lists the `permissions` catalog)
--   roles              per-tenant roles; the defaults (owner, hr_admin, hr_officer, manager, employee) are
--                      seeded per tenant by the access crate (T-0094) through the normal runtime grants
--   role_permissions   which codes a role grants
--   membership_roles   (existing, 0003) gains role_id + data scope (ALL / LEGAL_ENTITY / ORG_UNIT / TEAM / SELF)
-- Expand only (backend/migrations/README.md rule 2): role_code stays and stays required; role_id is
-- optional for now and, when given, must name a role of the same tenant WITH the same code.
-- role_code itself must name an existing role of the same tenant (composite FK promised in the 0003
-- header; claude-security PR #173 R1): no assignment to a role that does not exist, and a role
-- cannot be deleted while any assignment (with or without role_id) still names it — otherwise a
-- re-created role with the same code would silently inherit the old assignments. No production
-- data exists yet (nothing applied to AWS), so the FK is created VALID.

-- Global permission catalog. No tenant data, no runtime grant (catalog guard: global tables have no
-- direct privileges). Codes are written by migrations of the crate that declares them; the FK from
-- role_permissions checks them (RI checks do not need a privilege of the runtime role).
CREATE TABLE permissions (
    code         text        PRIMARY KEY
                             CHECK (char_length(code) <= 100
                                    AND code ~ '^[a-z][a-z0-9_]*\.[a-z][a-z0-9_]*\.[a-z][a-z0-9_]*$'),
    module       text        NOT NULL CHECK (module ~ '^[a-z][a-z0-9_]{0,62}$'),
    description  text        NOT NULL CHECK (char_length(description) BETWEEN 1 AND 300),
    created_at   timestamptz NOT NULL DEFAULT now(),
    CHECK (split_part(code, '.', 1) = module)
);
COMMENT ON TABLE permissions IS
    'Global (ADR-0002 A1.1). Permission code catalog (module.resource.action). No tenant data; no runtime grants.';

-- Per-tenant roles. code uses the same format as membership_roles.role_code (0003), so an assignment
-- can carry both and the composite FK below checks they agree.
CREATE TABLE roles (
    id          uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id   uuid        NOT NULL REFERENCES tenants (id),
    code        text        NOT NULL CHECK (code ~ '^[a-z][a-z0-9_.]{0,62}$'),
    name_ar     text        NOT NULL CHECK (char_length(name_ar) BETWEEN 1 AND 100),
    name_en     text        NOT NULL CHECK (char_length(name_en) BETWEEN 1 AND 100),
    -- true for the seeded default roles: the access crate refuses to delete or rename them.
    is_system   boolean     NOT NULL DEFAULT false,
    created_at  timestamptz NOT NULL DEFAULT now(),
    updated_at  timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, code),
    UNIQUE (tenant_id, id, code)
);
CREATE TRIGGER roles_updated_at BEFORE UPDATE ON roles
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE roles IS 'Tenant-owned. Roles of one company; defaults seeded per tenant (spec §2).';

CREATE TABLE role_permissions (
    id               uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id        uuid        NOT NULL REFERENCES tenants (id),
    role_id          uuid        NOT NULL,
    permission_code  text        NOT NULL REFERENCES permissions (code),
    created_at       timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, role_id, permission_code),
    FOREIGN KEY (tenant_id, role_id) REFERENCES roles (tenant_id, id) ON DELETE CASCADE
);
CREATE INDEX role_permissions_code ON role_permissions (permission_code);
COMMENT ON TABLE role_permissions IS 'Tenant-owned. Permission codes granted by a role.';

-- Data scope on each role assignment. Default SELF: an assignment that names no scope gets the
-- narrowest one (deny by default), never ALL.
--   LEGAL_ENTITY → scope_legal_entity_id (composite FK)
--   ORG_UNIT     → scope_org_unit_id (FK added when org units exist, Phase 4 people schema)
--   ALL / TEAM / SELF → no reference (TEAM = the member's own reports, resolved by the access crate)
ALTER TABLE membership_roles
    ADD COLUMN role_id               uuid,
    ADD COLUMN scope                 text NOT NULL DEFAULT 'SELF'
                                     CHECK (scope IN ('ALL', 'LEGAL_ENTITY', 'ORG_UNIT', 'TEAM', 'SELF')),
    ADD COLUMN scope_legal_entity_id uuid,
    ADD COLUMN scope_org_unit_id     uuid,
    ADD CONSTRAINT membership_roles_scope_legal_entity CHECK ((scope = 'LEGAL_ENTITY') = (scope_legal_entity_id IS NOT NULL)),
    ADD CONSTRAINT membership_roles_scope_org_unit CHECK ((scope = 'ORG_UNIT') = (scope_org_unit_id IS NOT NULL)),
    ADD CONSTRAINT membership_roles_role FOREIGN KEY (tenant_id, role_id, role_code)
        REFERENCES roles (tenant_id, id, code),
    ADD CONSTRAINT membership_roles_role_code FOREIGN KEY (tenant_id, role_code)
        REFERENCES roles (tenant_id, code),
    ADD CONSTRAINT membership_roles_scope_legal_entity_fk FOREIGN KEY (tenant_id, scope_legal_entity_id)
        REFERENCES legal_entities (tenant_id, id),
    ADD CONSTRAINT membership_roles_tenant_id_membership_id_role_id_key UNIQUE (tenant_id, membership_id, role_id);
CREATE INDEX membership_roles_role ON membership_roles (tenant_id, role_id) WHERE role_id IS NOT NULL;
CREATE INDEX membership_roles_role_code ON membership_roles (tenant_id, role_code);
CREATE INDEX membership_roles_scope_legal_entity ON membership_roles (tenant_id, scope_legal_entity_id)
    WHERE scope_legal_entity_id IS NOT NULL;

-- RLS -------------------------------------------------------------------------------------------

ALTER TABLE roles ENABLE ROW LEVEL SECURITY;
ALTER TABLE roles FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON roles
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE role_permissions ENABLE ROW LEVEL SECURITY;
ALTER TABLE role_permissions FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON role_permissions
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- Grants ----------------------------------------------------------------------------------------
-- A role's code never changes (assignments carry it); a grant or an assignment is changed by
-- DELETE + INSERT, never UPDATE.

GRANT SELECT ON roles, role_permissions TO app_user, app_worker;
GRANT INSERT (tenant_id, code, name_ar, name_en, is_system) ON roles TO app_user, app_worker;
GRANT UPDATE (name_ar, name_en) ON roles TO app_user, app_worker;
GRANT DELETE ON roles TO app_user, app_worker;

GRANT INSERT (tenant_id, role_id, permission_code) ON role_permissions TO app_user, app_worker;
GRANT DELETE ON role_permissions TO app_user, app_worker;

GRANT INSERT (role_id, scope, scope_legal_entity_id, scope_org_unit_id) ON membership_roles TO app_user, app_worker;
