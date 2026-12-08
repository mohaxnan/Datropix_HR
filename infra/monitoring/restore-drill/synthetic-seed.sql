-- SYNTHETIC data for the restore drill. Generated values only (no export, no real person).
-- Mirrors the shape that matters for a restore: roles, RLS with FORCE, policies, sequences, FKs.

CREATE ROLE app_user LOGIN NOSUPERUSER NOBYPASSRLS;

CREATE TABLE tenants (
    id   bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    name text NOT NULL
);

CREATE TABLE employees (
    id          bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    tenant_id   bigint NOT NULL REFERENCES tenants (id),
    full_name   text   NOT NULL,
    salary_hal  bigint NOT NULL,           -- money in integer halalas
    hired_on    date   NOT NULL,
    created_at  timestamptz NOT NULL DEFAULT now()
);

ALTER TABLE employees ENABLE ROW LEVEL SECURITY;
ALTER TABLE employees FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON employees
    USING (tenant_id = current_setting('app.tenant_id', true)::bigint)
    WITH CHECK (tenant_id = current_setting('app.tenant_id', true)::bigint);
GRANT SELECT, INSERT, UPDATE, DELETE ON employees TO app_user;
GRANT SELECT ON tenants TO app_user;

INSERT INTO tenants (name) SELECT 'Synthetic Co ' || g FROM generate_series(1, 3) AS g;

INSERT INTO employees (tenant_id, full_name, salary_hal, hired_on, created_at)
SELECT (g % 3) + 1,
       'Employee ' || lpad(g::text, 5, '0'),
       400000 + (g * 137) % 2500000,
       date '2015-01-01' + (g % 3650),
       timestamptz '2026-01-01 00:00:00+00' + g * interval '1 minute'
FROM generate_series(1, 5000) AS g;
