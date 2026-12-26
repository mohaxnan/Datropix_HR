-- 0088 — T-0249 slice 2: the company's own areas above its work locations, and the time zone of a work location.
--
-- areas           the company's areas: names ar / en, optional code (unique in the company), the country (ISO 3166-1
--                 alpha-3, the same codes as nationality and the qualification country), an optional area manager (an
--                 employee of the SAME company: composite FK) and on / off. An area that is switched off stays on the
--                 locations that have it and is not offered for new ones; an area in use is never deleted (FK).
-- work_locations  + area_id: composite FK, NULL = none. A work location belongs to at most one area.
--                 + time_zone: IANA id (for example Asia/Dubai); NULL = the company's. Attendance day borders (midnight)
--                 and shift times of the people who work there are read in that zone.
--
-- Works with the code of the release before it: one new table and two nullable columns without a default (no rewrite);
-- no row is written and the old code never names the new columns. No new permission: areas are read with
-- `people.employee.read` and changed with `people.employee.write`, like work locations and business units. Names,
-- codes, countries and zones are company configuration, no personal data; the manager is an id. The api and the worker
-- get the same rights, as on every people table.
--
-- Written by claude-backend (card T-0249 S2; 0088 = the next free number, checked against main (0087) and the open
-- pull requests (none with a migration)); claude-db sign-off pending.

-- areas -----------------------------------------------------------------------------------------

CREATE TABLE areas (
    id                   uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id            uuid        NOT NULL REFERENCES tenants (id),
    code                 text        CHECK (code ~ '^[A-Za-z0-9_-]{1,30}$'),
    name_ar              text        NOT NULL CHECK (char_length(name_ar) BETWEEN 1 AND 200),
    name_en              text        NOT NULL CHECK (char_length(name_en) BETWEEN 1 AND 200),
    country              text        NOT NULL CHECK (country ~ '^[A-Z]{3}$'),
    manager_employee_id  uuid,
    active               boolean     NOT NULL DEFAULT true,
    created_at           timestamptz NOT NULL DEFAULT now(),
    updated_at           timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT areas_code_key UNIQUE (tenant_id, code),
    CONSTRAINT areas_manager_fk
        FOREIGN KEY (tenant_id, manager_employee_id) REFERENCES employees (tenant_id, id)
);
CREATE INDEX areas_manager ON areas (tenant_id, manager_employee_id) WHERE manager_employee_id IS NOT NULL;
CREATE TRIGGER areas_updated_at BEFORE UPDATE ON areas
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE areas IS
    'Tenant-owned. Areas the company defines above its work locations (T-0249 S2); switched off, never deleted while in use.';
COMMENT ON COLUMN areas.country IS 'ISO 3166-1 alpha-3 code of the country of the area.';
COMMENT ON COLUMN areas.manager_employee_id IS
    'Manager of the area: an employee of the same company (composite FK); NULL = none.';

-- work_locations: area and time zone ------------------------------------------------------------

ALTER TABLE work_locations
    ADD COLUMN area_id    uuid,
    ADD COLUMN time_zone  text CHECK (time_zone ~ '^[A-Za-z][A-Za-z0-9_+/-]{0,63}$'),
    ADD CONSTRAINT work_locations_area_fk
        FOREIGN KEY (tenant_id, area_id) REFERENCES areas (tenant_id, id);
CREATE INDEX work_locations_area ON work_locations (tenant_id, area_id) WHERE area_id IS NOT NULL;
COMMENT ON COLUMN work_locations.area_id IS 'The area of the location (T-0249 S2); NULL = none.';
COMMENT ON COLUMN work_locations.time_zone IS
    'IANA time zone of the location; NULL = the company''s. Attendance day borders of its people use it (T-0249 S2).';

-- Row-level security (ADR-0002 template) ---------------------------------------------------------

ALTER TABLE areas ENABLE ROW LEVEL SECURITY;
ALTER TABLE areas FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON areas
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- Grants (never `id`, never the timestamps the database sets) --------------------------------------

GRANT SELECT, DELETE ON areas TO app_user, app_worker;
GRANT INSERT (tenant_id, code, name_ar, name_en, country, manager_employee_id, active) ON areas TO app_user, app_worker;
GRANT UPDATE (code, name_ar, name_en, country, manager_employee_id, active) ON areas TO app_user, app_worker;

GRANT INSERT (area_id, time_zone), UPDATE (area_id, time_zone) ON work_locations TO app_user, app_worker;
