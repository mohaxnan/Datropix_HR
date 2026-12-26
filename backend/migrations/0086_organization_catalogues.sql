-- 0086 — T-0249 slice 1: the company's own business units and grades, as dated job fields of an employee.
--
-- business_units  the company's business units: names ar / en, optional code (unique in the company), an optional
--                 manager (an employee of the SAME company: composite FK) and on / off. A unit that is switched off
--                 stays on the files that have it and is not offered for new ones; a unit in use is never deleted (FK).
-- grades          the company's grades: names ar / en, optional code (unique in the company), `sort_order` (the place
--                 in the company's own ladder, 1–999, ties allowed) and on / off, as above.
-- employees       + business_unit_id, grade_id: composite FKs, NULL = none. Set when the employee is created and then
--                 moved only through a dated employment change, like unit, position, manager and work location.
-- employment_changes  + business_unit_id, grade_id (composite FKs); the two CHECKs on `fields` are re-made with
--                 BUSINESS_UNIT and GRADE (at most 6 fields). Every row written by the old code still passes.
--
-- Works with the code of the release before it: two new tables, nullable columns without a default (no rewrite), and
-- wider CHECKs; no row is written and the old code never names the new columns. No new permission: the catalogues are
-- read with `people.employee.read` and changed with `people.employee.write`, like positions and work locations.
-- Names and codes are company configuration, no personal data; the manager is an id. The api and the worker get the
-- same rights, as on every people table.
--
-- Written by claude-backend (card T-0249 S1; 0086 = the next free number, checked against main (0083) and the open
-- branches task/T-0256-s1 (0084) and hardening/leave-year-end-followups (0085)); claude-db sign-off pending.

-- business_units --------------------------------------------------------------------------------

CREATE TABLE business_units (
    id                   uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id            uuid        NOT NULL REFERENCES tenants (id),
    code                 text        CHECK (code ~ '^[A-Za-z0-9_-]{1,30}$'),
    name_ar              text        NOT NULL CHECK (char_length(name_ar) BETWEEN 1 AND 200),
    name_en              text        NOT NULL CHECK (char_length(name_en) BETWEEN 1 AND 200),
    manager_employee_id  uuid,
    active               boolean     NOT NULL DEFAULT true,
    created_at           timestamptz NOT NULL DEFAULT now(),
    updated_at           timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT business_units_code_key UNIQUE (tenant_id, code),
    CONSTRAINT business_units_manager_fk
        FOREIGN KEY (tenant_id, manager_employee_id) REFERENCES employees (tenant_id, id)
);
CREATE INDEX business_units_manager ON business_units (tenant_id, manager_employee_id)
    WHERE manager_employee_id IS NOT NULL;
CREATE TRIGGER business_units_updated_at BEFORE UPDATE ON business_units
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE business_units IS
    'Tenant-owned. Business units the company defines (T-0249 S1); switched off, never deleted while in use.';
COMMENT ON COLUMN business_units.manager_employee_id IS
    'Manager of the unit: an employee of the same company (composite FK); NULL = none.';

-- grades ----------------------------------------------------------------------------------------

CREATE TABLE grades (
    id          uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id   uuid        NOT NULL REFERENCES tenants (id),
    code        text        CHECK (code ~ '^[A-Za-z0-9_-]{1,30}$'),
    name_ar     text        NOT NULL CHECK (char_length(name_ar) BETWEEN 1 AND 200),
    name_en     text        NOT NULL CHECK (char_length(name_en) BETWEEN 1 AND 200),
    sort_order  integer     NOT NULL CHECK (sort_order BETWEEN 1 AND 999),
    active      boolean     NOT NULL DEFAULT true,
    created_at  timestamptz NOT NULL DEFAULT now(),
    updated_at  timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT grades_code_key UNIQUE (tenant_id, code)
);
CREATE TRIGGER grades_updated_at BEFORE UPDATE ON grades
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE grades IS
    'Tenant-owned. Grades the company defines, in its own order (T-0249 S1); switched off, never deleted while in use.';

-- employees: business unit and grade ------------------------------------------------------------

ALTER TABLE employees
    ADD COLUMN business_unit_id uuid,
    ADD COLUMN grade_id         uuid,
    ADD CONSTRAINT employees_business_unit_fk
        FOREIGN KEY (tenant_id, business_unit_id) REFERENCES business_units (tenant_id, id),
    ADD CONSTRAINT employees_grade_fk
        FOREIGN KEY (tenant_id, grade_id) REFERENCES grades (tenant_id, id);
CREATE INDEX employees_business_unit ON employees (tenant_id, business_unit_id) WHERE business_unit_id IS NOT NULL;
CREATE INDEX employees_grade ON employees (tenant_id, grade_id) WHERE grade_id IS NOT NULL;

-- employment_changes: two more dated fields -----------------------------------------------------

ALTER TABLE employment_changes
    ADD COLUMN business_unit_id uuid,
    ADD COLUMN grade_id         uuid,
    ADD CONSTRAINT employment_changes_business_unit_fk
        FOREIGN KEY (tenant_id, business_unit_id) REFERENCES business_units (tenant_id, id),
    ADD CONSTRAINT employment_changes_grade_fk
        FOREIGN KEY (tenant_id, grade_id) REFERENCES grades (tenant_id, id),
    DROP CONSTRAINT employment_changes_fields,
    DROP CONSTRAINT employment_changes_only_listed_values;
ALTER TABLE employment_changes
    ADD CONSTRAINT employment_changes_fields CHECK (
        cardinality(fields) >= 1 AND cardinality(fields) <= 6 AND array_position(fields, NULL) IS NULL
        AND fields <@ ARRAY['ORG_UNIT', 'POSITION', 'MANAGER', 'WORK_LOCATION', 'BUSINESS_UNIT', 'GRADE']),
    ADD CONSTRAINT employment_changes_only_listed_values CHECK (
        (org_unit_id IS NULL OR 'ORG_UNIT' = ANY (fields)) AND (position_id IS NULL OR 'POSITION' = ANY (fields))
        AND (manager_id IS NULL OR 'MANAGER' = ANY (fields))
        AND (work_location_id IS NULL OR 'WORK_LOCATION' = ANY (fields))
        AND (business_unit_id IS NULL OR 'BUSINESS_UNIT' = ANY (fields))
        AND (grade_id IS NULL OR 'GRADE' = ANY (fields)));
CREATE INDEX employment_changes_business_unit ON employment_changes (tenant_id, business_unit_id)
    WHERE business_unit_id IS NOT NULL;
CREATE INDEX employment_changes_grade ON employment_changes (tenant_id, grade_id) WHERE grade_id IS NOT NULL;

-- Row-level security (ADR-0002 template) ---------------------------------------------------------

ALTER TABLE business_units ENABLE ROW LEVEL SECURITY;
ALTER TABLE business_units FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON business_units
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE grades ENABLE ROW LEVEL SECURITY;
ALTER TABLE grades FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON grades
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- Grants (never `id`, never the timestamps the database sets) --------------------------------------

GRANT SELECT, DELETE ON business_units, grades TO app_user, app_worker;
GRANT INSERT (tenant_id, code, name_ar, name_en, manager_employee_id, active) ON business_units TO app_user, app_worker;
GRANT UPDATE (code, name_ar, name_en, manager_employee_id, active) ON business_units TO app_user, app_worker;
GRANT INSERT (tenant_id, code, name_ar, name_en, sort_order, active) ON grades TO app_user, app_worker;
GRANT UPDATE (code, name_ar, name_en, sort_order, active) ON grades TO app_user, app_worker;

GRANT INSERT (business_unit_id, grade_id), UPDATE (business_unit_id, grade_id) ON employees TO app_user, app_worker;
GRANT INSERT (business_unit_id, grade_id) ON employment_changes TO app_user, app_worker;
