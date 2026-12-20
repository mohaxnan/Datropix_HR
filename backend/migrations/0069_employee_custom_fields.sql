-- 0069 — T-0238 slice 1: the company's own employee fields and their values per employee.
--
-- (1) employee_field_definitions  one field the company defined: its type (locked after creation: the runtime roles have
--                                 no UPDATE grant on `field_type`), its category (PERSONAL = read with the personal-data
--                                 right, JOB = with the employee right), Arabic + English label, required flag, order,
--                                 the choices of a choice field (`options`, a JSON array the api checks) and `archived_at`
--                                 (a field with values is archived, never deleted).
-- (2) employee_field_values       the value of one field for one employee; no row = empty. `value` is JSON typed by the
--                                 field (string, number, boolean, or an array of choice ids); the api checks it. The FK to
--                                 the definition has NO cascade: a field that holds values cannot be deleted, so no value is
--                                 ever lost silently.
--
-- Works with the code of the release before it: two new tables, no row is written, nothing else changes. Labels are
-- company configuration; values may be personal data (category PERSONAL) and are never written into logs. No new
-- permission: `people.employee.write` defines fields, the category decides who reads and writes a value.
--
-- Written by claude-backend (card T-0238; number given by claude-orch, 0068 = groups), claude-db sign-off.

-- (1) -------------------------------------------------------------------------------------------

CREATE TABLE employee_field_definitions (
    id              uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       uuid        NOT NULL REFERENCES tenants (id),
    field_type      text        NOT NULL CHECK (field_type IN ('TEXT', 'NUMBER', 'DATE', 'SINGLE_CHOICE', 'MULTI_CHOICE',
                                                               'YES_NO')),
    category        text        NOT NULL CHECK (category IN ('PERSONAL', 'JOB')),
    label_ar        text        NOT NULL CHECK (char_length(btrim(label_ar)) BETWEEN 1 AND 100),
    label_en        text        NOT NULL CHECK (char_length(btrim(label_en)) BETWEEN 1 AND 100),
    required        boolean     NOT NULL DEFAULT false,
    position        integer     NOT NULL CHECK (position BETWEEN 1 AND 1000),
    options         jsonb       NOT NULL DEFAULT '[]'::jsonb CHECK (jsonb_typeof(options) = 'array'),
    archived_at     timestamptz,
    version         integer     NOT NULL DEFAULT 1 CHECK (version >= 1),
    created_at      timestamptz NOT NULL DEFAULT now(),
    updated_at      timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    -- Only a choice field has choices.
    CONSTRAINT employee_field_definitions_options_only_choices CHECK (
        field_type IN ('SINGLE_CHOICE', 'MULTI_CHOICE') OR options = '[]'::jsonb)
);
-- Two fields of the company never share a label (archived ones included: a restored field must stay unique).
CREATE UNIQUE INDEX employee_field_definitions_label_ar ON employee_field_definitions (tenant_id, lower(btrim(label_ar)));
CREATE UNIQUE INDEX employee_field_definitions_label_en ON employee_field_definitions (tenant_id, lower(btrim(label_en)));
CREATE TRIGGER employee_field_definitions_updated_at BEFORE UPDATE ON employee_field_definitions
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE employee_field_definitions IS
    'Tenant-owned. An employee field the company defined; its type never changes (T-0238).';

ALTER TABLE employee_field_definitions ENABLE ROW LEVEL SECURITY;
ALTER TABLE employee_field_definitions FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON employee_field_definitions
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- The api and the worker get the same rights (the FK probes of the isolation suite run as both). No UPDATE of
-- `field_type` nor of `category`: both are locked in the database too (moving a field between personal and job
-- data would hand its values to other readers, q575-1).
GRANT SELECT, DELETE ON employee_field_definitions TO app_user, app_worker;
GRANT INSERT (tenant_id, field_type, category, label_ar, label_en, required, position, options)
    ON employee_field_definitions TO app_user, app_worker;
GRANT UPDATE (label_ar, label_en, required, position, options, archived_at, version)
    ON employee_field_definitions TO app_user, app_worker;

-- (2) -------------------------------------------------------------------------------------------

CREATE TABLE employee_field_values (
    id              uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       uuid        NOT NULL REFERENCES tenants (id),
    employee_id     uuid        NOT NULL,
    field_id        uuid        NOT NULL,
    value           jsonb       NOT NULL CHECK (jsonb_typeof(value) IN ('string', 'number', 'boolean', 'array')),
    version         integer     NOT NULL DEFAULT 1 CHECK (version >= 1),
    created_at      timestamptz NOT NULL DEFAULT now(),
    updated_at      timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT employee_field_values_one UNIQUE (tenant_id, employee_id, field_id),
    CONSTRAINT employee_field_values_employee_fk FOREIGN KEY (tenant_id, employee_id)
        REFERENCES employees (tenant_id, id),
    -- No cascade: deleting a field that holds values fails (the api archives it instead).
    CONSTRAINT employee_field_values_field_fk FOREIGN KEY (tenant_id, field_id)
        REFERENCES employee_field_definitions (tenant_id, id)
);
-- Filters and the "is this choice in use" check read by field.
CREATE INDEX employee_field_values_field ON employee_field_values (tenant_id, field_id);
CREATE TRIGGER employee_field_values_updated_at BEFORE UPDATE ON employee_field_values
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE employee_field_values IS
    'Tenant-owned. The value of a company-defined field for one employee; no row = empty (T-0238).';

ALTER TABLE employee_field_values ENABLE ROW LEVEL SECURITY;
ALTER TABLE employee_field_values FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON employee_field_values
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- Clearing a value deletes its row.
GRANT SELECT, DELETE ON employee_field_values TO app_user, app_worker;
GRANT INSERT (tenant_id, employee_id, field_id, value) ON employee_field_values TO app_user, app_worker;
GRANT UPDATE (value, version) ON employee_field_values TO app_user, app_worker;
