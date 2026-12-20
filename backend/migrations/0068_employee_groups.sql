-- 0068 — T-0172: employee groups that keep their members up to date by themselves.
--
-- (1) employee_groups        one named group of the company. DYNAMIC = its members follow `rules` (include rule sets:
--                            any set whose conditions ALL hold; exclude rule sets: any matching set removes the person).
--                            STATIC = a named list only (`rules` holds no set). `rules` holds ids and codes only; the api
--                            checks its shape (conditions on entity, unit and below, work location, position, direct
--                            manager, contract type, months of service, probation; never nationality, sex, salary or
--                            health). An optional manager (an employee of the same company) answers a future
--                            approval step «group manager». `version` +1 on every change; a change names the version
--                            the person saw.
-- (2) employee_group_people  people named in a group: INCLUDE adds a person whatever the rules say; EXCLUDE removes him
--                            whatever anything else says (exclusion always wins).
--
-- Membership is never stored: it is computed on read from today's employee data, so a new joiner or a move enters or
-- leaves a group without any other step. Where a group is used is read from the settings that name it (the api's list
-- of uses); a group in use is not deleted.
--
-- Works with the code of the release before it: two new tables, no row is written, nothing else changes. Names are
-- company configuration, not personal data. No new permission: `people.employee.write` changes groups,
-- `people.employee.read` reads them. The api and the worker get the same rights (the worker evaluates audiences too).
--
-- Written by claude-backend (card T-0172; number 0068 given by claude-orch); sign-off of claude-db pending.

-- (1) -------------------------------------------------------------------------------------------

CREATE TABLE employee_groups (
    id                   uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id            uuid        NOT NULL REFERENCES tenants (id),
    name_ar              text        NOT NULL CHECK (char_length(btrim(name_ar)) BETWEEN 1 AND 200),
    name_en              text        NOT NULL CHECK (char_length(btrim(name_en)) BETWEEN 1 AND 200),
    description          text        CHECK (char_length(description) BETWEEN 1 AND 1000),
    kind                 text        NOT NULL CHECK (kind IN ('DYNAMIC', 'STATIC')),
    rules                jsonb       NOT NULL DEFAULT '{"include": [], "exclude": []}'::jsonb
                                     CHECK (jsonb_typeof(rules) = 'object' AND octet_length(rules::text) <= 65536),
    manager_employee_id  uuid,
    version              integer     NOT NULL DEFAULT 1 CHECK (version >= 1),
    created_at           timestamptz NOT NULL DEFAULT now(),
    updated_at           timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT employee_groups_manager_employee_fk FOREIGN KEY (tenant_id, manager_employee_id)
        REFERENCES employees (tenant_id, id)
);
CREATE UNIQUE INDEX employee_groups_name_ar ON employee_groups (tenant_id, lower(btrim(name_ar)));
CREATE UNIQUE INDEX employee_groups_name_en ON employee_groups (tenant_id, lower(btrim(name_en)));
CREATE INDEX employee_groups_manager ON employee_groups (tenant_id, manager_employee_id)
    WHERE manager_employee_id IS NOT NULL;
CREATE TRIGGER employee_groups_updated_at BEFORE UPDATE ON employee_groups
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE employee_groups IS
    'Tenant-owned. A named group of employees: DYNAMIC (rule sets, ids and codes only) or STATIC (named list), T-0172.';
COMMENT ON COLUMN employee_groups.manager_employee_id IS
    'Manager of the group: an employee of the same company (composite FK); NULL = none (T-0172).';

ALTER TABLE employee_groups ENABLE ROW LEVEL SECURITY;
ALTER TABLE employee_groups FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON employee_groups
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

GRANT SELECT, DELETE ON employee_groups TO app_user, app_worker;
GRANT INSERT (tenant_id, name_ar, name_en, description, kind, rules, manager_employee_id)
    ON employee_groups TO app_user, app_worker;
GRANT UPDATE (name_ar, name_en, description, kind, rules, manager_employee_id, version)
    ON employee_groups TO app_user, app_worker;

-- (2) -------------------------------------------------------------------------------------------

CREATE TABLE employee_group_people (
    id           uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id    uuid        NOT NULL REFERENCES tenants (id),
    group_id     uuid        NOT NULL,
    employee_id  uuid        NOT NULL,
    mode         text        NOT NULL CHECK (mode IN ('INCLUDE', 'EXCLUDE')),
    created_at   timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    -- A person is named once per group: either added or left out.
    CONSTRAINT employee_group_people_unique UNIQUE (tenant_id, group_id, employee_id),
    CONSTRAINT employee_group_people_group_fk FOREIGN KEY (tenant_id, group_id)
        REFERENCES employee_groups (tenant_id, id) ON DELETE CASCADE,
    CONSTRAINT employee_group_people_employee_fk FOREIGN KEY (tenant_id, employee_id)
        REFERENCES employees (tenant_id, id)
);
CREATE INDEX employee_group_people_employee ON employee_group_people (tenant_id, employee_id);
COMMENT ON TABLE employee_group_people IS
    'Tenant-owned. A person named in an employee group: INCLUDE adds him, EXCLUDE leaves him out (wins), T-0172.';

ALTER TABLE employee_group_people ENABLE ROW LEVEL SECURITY;
ALTER TABLE employee_group_people FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON employee_group_people
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- A change of the named people replaces them.
GRANT SELECT, DELETE ON employee_group_people TO app_user, app_worker;
GRANT INSERT (tenant_id, group_id, employee_id, mode) ON employee_group_people TO app_user, app_worker;
