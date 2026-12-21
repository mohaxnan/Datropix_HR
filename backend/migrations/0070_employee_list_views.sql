-- 0070 — T-0239: saved views of the employee list.
--
-- employee_list_views  a person keeps a set of list columns (codes), filters (the list's own parameters as a JSON
--                      object; never a search text) and a sort under a name. Private to its owner (a membership)
--                      unless `shared`: then every reader of the list in the company sees it (read-only). The api
--                      decides who may share (people.employee.write for the whole company) and answers 404 for
--                      another person's private view; a view never widens what a reader may read, it is applied
--                      through the list with the reader's own reach. `version` +1 on every change; a change names
--                      the version the person saw.
--
-- Works with the code of the release before it: one new table, no row is written, nothing else changes. No personal
-- data: names of views, column codes, ids and codes of filters. No new permission. The api and the worker get the
-- same rights (the isolation probes run as both).
--
-- Written by claude-backend (card T-0239; number 0070 given by claude-orch); sign-off of claude-db pending.

CREATE TABLE employee_list_views (
    id                   uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id            uuid        NOT NULL REFERENCES tenants (id),
    owner_membership_id  uuid        NOT NULL,
    name                 text        NOT NULL CHECK (char_length(btrim(name)) BETWEEN 1 AND 100),
    shared               boolean     NOT NULL DEFAULT false,
    columns              text[]      NOT NULL DEFAULT '{}'
                                     CHECK (cardinality(columns) <= 60 AND array_position(columns, NULL) IS NULL),
    filters              jsonb       NOT NULL DEFAULT '{}'::jsonb
                                     CHECK (jsonb_typeof(filters) = 'object' AND octet_length(filters::text) <= 16384
                                            AND NOT filters ? 'q'),
    sort_column          text        CHECK (sort_column ~ '^[A-Z][A-Z0-9_]{0,62}$'),
    sort_descending      boolean     NOT NULL DEFAULT false,
    version              integer     NOT NULL DEFAULT 1 CHECK (version >= 1),
    created_at           timestamptz NOT NULL DEFAULT now(),
    updated_at           timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT employee_list_views_owner_fk FOREIGN KEY (tenant_id, owner_membership_id)
        REFERENCES user_memberships (tenant_id, id) ON DELETE CASCADE
);
CREATE UNIQUE INDEX employee_list_views_name ON employee_list_views (tenant_id, owner_membership_id, lower(btrim(name)));
CREATE INDEX employee_list_views_shared ON employee_list_views (tenant_id) WHERE shared;
CREATE TRIGGER employee_list_views_updated_at BEFORE UPDATE ON employee_list_views
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE employee_list_views IS
    'Tenant-owned. A saved view of the employee list (columns, filters, sort) of one membership; shared = company-wide, T-0239.';
COMMENT ON COLUMN employee_list_views.filters IS
    'The list''s filter parameters by name (ids, codes, dates); never the search text `q` (T-0239).';

ALTER TABLE employee_list_views ENABLE ROW LEVEL SECURITY;
ALTER TABLE employee_list_views FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON employee_list_views
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

GRANT SELECT, DELETE ON employee_list_views TO app_user, app_worker;
GRANT INSERT (tenant_id, owner_membership_id, name, shared, columns, filters, sort_column, sort_descending)
    ON employee_list_views TO app_user, app_worker;
GRANT UPDATE (name, shared, columns, filters, sort_column, sort_descending, version)
    ON employee_list_views TO app_user, app_worker;
