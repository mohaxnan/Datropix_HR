-- 0031 — T-0145: editable roles (spec ai-workspace/specs/ux/06-roles-permissions.md §8.2, decisions D1–D7).
--   role_permissions.reach   reach of one grant: SELF / TEAM / ASSIGNED. The access crate intersects it with the
--                            assignment scope (membership_roles.scope): effective = overlap, union over roles.
--                            Default ASSIGNED = the scope of the assignment, i.e. exactly today's behaviour.
--   roles                    descriptions, a version for optimistic concurrency, `customized` (a default role the
--                            company changed), `reviewed_codes` (the catalog the editor saw on the last save; codes
--                            outside it are "new"), creator membership.
--   membership_roles         ORG_UNIT scope gets its FK to org_units (0015); the scope of an assignment may be
--                            changed in place (one atomic UPDATE keeps the assignment id).
--   permissions              catalog row for the new code `platform.role.manage` (registered by the access crate).
-- Expand only (backend/migrations/README.md rule 2): every new column is nullable or has a default; existing rows keep
-- their meaning. Number 0030 belongs to T-0142 (orch reservation); until it merges the gapless-number test fails.

-- Grants: reach per grant ------------------------------------------------------------------------------------------
ALTER TABLE role_permissions
    ADD COLUMN reach text NOT NULL DEFAULT 'ASSIGNED' CHECK (reach IN ('SELF', 'TEAM', 'ASSIGNED'));
COMMENT ON COLUMN role_permissions.reach IS
    'Reach of the grant (T-0145): SELF = the holder only, TEAM = his reports, ASSIGNED = the assignment scope.';

GRANT INSERT (reach) ON role_permissions TO app_user, app_worker;
GRANT UPDATE (reach) ON role_permissions TO app_user, app_worker;

-- Roles: editor metadata -------------------------------------------------------------------------------------------
ALTER TABLE roles
    ADD COLUMN description_ar           text CHECK (char_length(description_ar) <= 300),
    ADD COLUMN description_en           text CHECK (char_length(description_en) <= 300),
    ADD COLUMN version                  integer NOT NULL DEFAULT 1 CHECK (version >= 1),
    ADD COLUMN customized               boolean NOT NULL DEFAULT false,
    ADD COLUMN reviewed_codes           text[],
    ADD COLUMN created_by_membership_id uuid,
    ADD CONSTRAINT roles_created_by_membership_fk FOREIGN KEY (tenant_id, created_by_membership_id)
        REFERENCES user_memberships (tenant_id, id);
COMMENT ON COLUMN roles.customized IS 'A default role whose grants the company changed (T-0145 D5/D6).';
COMMENT ON COLUMN roles.reviewed_codes IS
    'Permission codes that existed when the grants were last saved by a user (T-0145 D6); NULL = never saved.';

-- Names are unique per company case-insensitively, checked by the access crate under a per-tenant advisory lock
-- (no unique index: existing fixtures and demo data reuse names for test roles; spec 06 §3).
CREATE INDEX roles_created_by_membership ON roles (tenant_id, created_by_membership_id)
    WHERE created_by_membership_id IS NOT NULL;

GRANT INSERT (description_ar, description_en, customized, reviewed_codes, created_by_membership_id)
    ON roles TO app_user, app_worker;
GRANT UPDATE (description_ar, description_en, version, customized, reviewed_codes) ON roles TO app_user, app_worker;

-- Assignments: ORG_UNIT reference + in-place scope change ------------------------------------------------------------
ALTER TABLE membership_roles
    ADD CONSTRAINT membership_roles_scope_org_unit_fk FOREIGN KEY (tenant_id, scope_org_unit_id)
        REFERENCES org_units (tenant_id, id);
CREATE INDEX membership_roles_scope_org_unit ON membership_roles (tenant_id, scope_org_unit_id)
    WHERE scope_org_unit_id IS NOT NULL;

GRANT UPDATE (scope, scope_legal_entity_id, scope_org_unit_id) ON membership_roles TO app_user, app_worker;

-- Permission catalog (global, no runtime grant) --------------------------------------------------------------------
INSERT INTO permissions (code, module, description)
VALUES ('platform.role.manage', 'platform', 'Create, edit and delete roles and their grants')
ON CONFLICT (code) DO NOTHING;
