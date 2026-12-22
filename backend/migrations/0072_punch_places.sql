-- 0072 — T-0242 slice 1: punch places. Geofences on work locations, the place facts of a punch, the raw position of a
-- punch outside every fence, named groups of locations, the location-policy kind and a per-employee policy override.
--
-- (1) work_locations              + latitude / longitude (WGS84 degrees, numeric(9,6)) and fence_radius_m (50–5000):
--                                  all three set or none. A location without them has no fence and never matches a punch.
-- (2) time_punches                source widened with SELF_WEB / SELF_MOBILE (the employee's own punch, slice 2), and the
--                                  facts of the place check: the matched location, the verdict (INSIDE / OUTSIDE /
--                                  NOT_CHECKED; NULL on older rows reads NOT_CHECKED), the distance to the matched or the
--                                  nearest fence, the reported accuracy, flags, and the device (FK in slice 3).
-- (3) time_punch_positions        the raw point of a punch, rounded to 4 decimals (about 11 m), kept ONLY for a punch not
--                                  inside a fence, deleted after `purge_after` by a job (slice 4). Personal data (PDPL):
--                                  never copied into audit events, logs or exports.
-- (4) time_punch_location_groups  a named list of work locations a location policy can name; with `separate_in_out` one
-- (5) time_punch_location_group_items  list for check-in and another for check-out (items IN / OUT), otherwise one list
--                                  (items BOTH). The api checks that the sides fit the group.
-- (6) time_policies.kind          + PUNCH_LOCATION (T-0237 engine: named, ordered, first by position wins), and
--     time_policies.is_default    the location policy of everybody no policy covers: at most one per company (the api
--                                  keeps exactly one once the kind has rows), PUNCH_LOCATION only.
-- (7) time_punch_policy_overrides one row per employee naming the location policy that applies to him whatever the order.
--
-- Expand only: works with the code of the release before it. New columns are nullable without a default (no table
-- rewrite, no UPDATE); the old code never names them and never writes the new source values. Widened CHECKs and new
-- FKs on existing tables are added NOT VALID and validated after, so the scan does not hold the write lock. No tenant
-- row is written: a company without a PUNCH_LOCATION policy reads the built-in BLOCKED one (nobody self-punches, which
-- is today's behaviour). No new permission: `time.shift.manage` manages groups, policies and overrides;
-- `people.employee.write` edits fences.
--
-- Written by claude-backend (card T-0242 slice 1; number given by claude-orch, merges after 0070 and 0071);
-- claude-db sign-off pending.

-- (1) -------------------------------------------------------------------------------------------

ALTER TABLE work_locations
    ADD COLUMN IF NOT EXISTS latitude       numeric(9,6),
    ADD COLUMN IF NOT EXISTS longitude      numeric(9,6),
    ADD COLUMN IF NOT EXISTS fence_radius_m integer;

ALTER TABLE work_locations
    ADD CONSTRAINT work_locations_fence_check CHECK (
        num_nonnulls(latitude, longitude, fence_radius_m) IN (0, 3)
        AND latitude BETWEEN -90 AND 90
        AND longitude BETWEEN -180 AND 180
        AND fence_radius_m BETWEEN 50 AND 5000);

COMMENT ON COLUMN work_locations.latitude IS 'Fence centre, WGS84 degrees; set with longitude and fence_radius_m (T-0242).';
COMMENT ON COLUMN work_locations.longitude IS 'Fence centre, WGS84 degrees; set with latitude and fence_radius_m (T-0242).';
COMMENT ON COLUMN work_locations.fence_radius_m IS 'Fence radius in metres, 50–5000; NULL = no fence (T-0242).';

GRANT UPDATE (latitude, longitude, fence_radius_m) ON work_locations TO app_user, app_worker;

-- (2) -------------------------------------------------------------------------------------------

ALTER TABLE time_punches DROP CONSTRAINT time_punches_source_check;
ALTER TABLE time_punches ADD CONSTRAINT time_punches_source_check
    CHECK (source IN ('MANUAL', 'IMPORT', 'SELF_WEB', 'SELF_MOBILE')) NOT VALID;
ALTER TABLE time_punches VALIDATE CONSTRAINT time_punches_source_check;

ALTER TABLE time_punches
    ADD COLUMN work_location_id uuid,
    ADD COLUMN location_verdict text CHECK (location_verdict IN ('INSIDE', 'OUTSIDE', 'NOT_CHECKED')),
    ADD COLUMN distance_m       integer CHECK (distance_m >= 0),
    ADD COLUMN accuracy_m       integer CHECK (accuracy_m >= 0),
    ADD COLUMN flags            text[] CHECK (flags <@ ARRAY['OUTSIDE_FENCE', 'LOW_ACCURACY', 'MOCKED_POSITION']),
    ADD COLUMN device_id        uuid;

-- A self-punch is always checked; a punch entered by HR or imported never is. INSIDE names the location it is in.
ALTER TABLE time_punches ADD CONSTRAINT time_punches_verdict_check CHECK (
    CASE WHEN source IN ('SELF_WEB', 'SELF_MOBILE') THEN location_verdict IN ('INSIDE', 'OUTSIDE')
         ELSE location_verdict IS NULL OR location_verdict = 'NOT_CHECKED' END
    AND (location_verdict IS DISTINCT FROM 'INSIDE' OR work_location_id IS NOT NULL)) NOT VALID;
ALTER TABLE time_punches VALIDATE CONSTRAINT time_punches_verdict_check;

ALTER TABLE time_punches ADD CONSTRAINT time_punches_work_location_fk
    FOREIGN KEY (tenant_id, work_location_id) REFERENCES work_locations (tenant_id, id) NOT VALID;
ALTER TABLE time_punches VALIDATE CONSTRAINT time_punches_work_location_fk;

COMMENT ON COLUMN time_punches.work_location_id IS 'The fenced location the punch was inside (T-0242).';
COMMENT ON COLUMN time_punches.location_verdict IS
    'INSIDE / OUTSIDE a fence, or NOT_CHECKED (manual, import); NULL on rows before T-0242 reads NOT_CHECKED.';
COMMENT ON COLUMN time_punches.distance_m IS 'Metres to the centre of the matched fence, or of the nearest one when outside.';
COMMENT ON COLUMN time_punches.accuracy_m IS 'Accuracy the device reported, metres.';
COMMENT ON COLUMN time_punches.flags IS 'OUTSIDE_FENCE / LOW_ACCURACY / MOCKED_POSITION (accepted with a flag, T-0242).';
COMMENT ON COLUMN time_punches.device_id IS 'Bound phone of a SELF_MOBILE punch; FK added with the devices table (T-0242 slice 3).';

GRANT INSERT (work_location_id, location_verdict, distance_m, accuracy_m, flags, device_id)
    ON time_punches TO app_user, app_worker;

-- (3) -------------------------------------------------------------------------------------------

CREATE TABLE time_punch_positions (
    id           uuid         PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id    uuid         NOT NULL REFERENCES tenants (id),
    punch_id     uuid         NOT NULL,
    -- 4 decimals = about 11 m (PDPL note of the card, PR #580): enough to tell where, not which house.
    latitude     numeric(6,4) NOT NULL CHECK (latitude BETWEEN -90 AND 90),
    longitude    numeric(7,4) NOT NULL CHECK (longitude BETWEEN -180 AND 180),
    purge_after  date         NOT NULL,
    created_at   timestamptz  NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT time_punch_positions_punch_key UNIQUE (tenant_id, punch_id),
    CONSTRAINT time_punch_positions_punch_fk FOREIGN KEY (tenant_id, punch_id)
        REFERENCES time_punches (tenant_id, id) ON DELETE CASCADE
);
CREATE INDEX time_punch_positions_purge ON time_punch_positions (purge_after);
COMMENT ON TABLE time_punch_positions IS
    'Tenant-owned. PII: the point of a punch outside every fence, rounded to 4 decimals (~11 m); deleted after purge_after (T-0242).';

ALTER TABLE time_punch_positions ENABLE ROW LEVEL SECURITY;
ALTER TABLE time_punch_positions FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON time_punch_positions
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- Written once with its punch, read, deleted by the retention job; never changed.
GRANT SELECT, DELETE ON time_punch_positions TO app_user, app_worker;
GRANT INSERT (tenant_id, punch_id, latitude, longitude, purge_after) ON time_punch_positions TO app_user, app_worker;

-- (4) -------------------------------------------------------------------------------------------

CREATE TABLE time_punch_location_groups (
    id               uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id        uuid        NOT NULL REFERENCES tenants (id),
    name_ar          text        NOT NULL CHECK (char_length(btrim(name_ar)) BETWEEN 1 AND 100),
    name_en          text        NOT NULL CHECK (char_length(btrim(name_en)) BETWEEN 1 AND 100),
    separate_in_out  boolean     NOT NULL DEFAULT false,
    version          integer     NOT NULL DEFAULT 1 CHECK (version >= 1),
    created_at       timestamptz NOT NULL DEFAULT now(),
    updated_at       timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id)
);
CREATE UNIQUE INDEX time_punch_location_groups_name_ar ON time_punch_location_groups (tenant_id, lower(btrim(name_ar)));
CREATE UNIQUE INDEX time_punch_location_groups_name_en ON time_punch_location_groups (tenant_id, lower(btrim(name_en)));
CREATE TRIGGER time_punch_location_groups_updated_at BEFORE UPDATE ON time_punch_location_groups
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE time_punch_location_groups IS
    'Tenant-owned. A named list of work locations a PUNCH_LOCATION policy can name (T-0242).';

ALTER TABLE time_punch_location_groups ENABLE ROW LEVEL SECURITY;
ALTER TABLE time_punch_location_groups FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON time_punch_location_groups
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

GRANT SELECT, DELETE ON time_punch_location_groups TO app_user, app_worker;
GRANT INSERT (tenant_id, name_ar, name_en, separate_in_out) ON time_punch_location_groups TO app_user, app_worker;
GRANT UPDATE (name_ar, name_en, separate_in_out, version) ON time_punch_location_groups TO app_user, app_worker;

-- (5) -------------------------------------------------------------------------------------------

CREATE TABLE time_punch_location_group_items (
    id                uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id         uuid        NOT NULL REFERENCES tenants (id),
    group_id          uuid        NOT NULL,
    work_location_id  uuid        NOT NULL,
    side              text        NOT NULL CHECK (side IN ('IN', 'OUT', 'BOTH')),
    created_at        timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT time_punch_location_group_items_key UNIQUE (tenant_id, group_id, work_location_id, side),
    CONSTRAINT time_punch_location_group_items_group_fk FOREIGN KEY (tenant_id, group_id)
        REFERENCES time_punch_location_groups (tenant_id, id) ON DELETE CASCADE,
    CONSTRAINT time_punch_location_group_items_work_location_fk FOREIGN KEY (tenant_id, work_location_id)
        REFERENCES work_locations (tenant_id, id)
);
CREATE INDEX time_punch_location_group_items_location ON time_punch_location_group_items (tenant_id, work_location_id);
COMMENT ON TABLE time_punch_location_group_items IS
    'Tenant-owned. A work location of a punch location group, for check-in (IN), check-out (OUT) or both (T-0242).';

ALTER TABLE time_punch_location_group_items ENABLE ROW LEVEL SECURITY;
ALTER TABLE time_punch_location_group_items FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON time_punch_location_group_items
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- A change of a group replaces its items.
GRANT SELECT, DELETE ON time_punch_location_group_items TO app_user, app_worker;
GRANT INSERT (tenant_id, group_id, work_location_id, side) ON time_punch_location_group_items TO app_user, app_worker;

-- (6) -------------------------------------------------------------------------------------------

ALTER TABLE time_policies DROP CONSTRAINT time_policies_kind_check;
ALTER TABLE time_policies ADD CONSTRAINT time_policies_kind_check
    CHECK (kind IN ('OVERTIME', 'EXCUSE', 'PUNCH_CORRECTION', 'PUNCH_LOCATION')) NOT VALID;
ALTER TABLE time_policies VALIDATE CONSTRAINT time_policies_kind_check;

ALTER TABLE time_policies ADD COLUMN is_default boolean NOT NULL DEFAULT false;
ALTER TABLE time_policies ADD CONSTRAINT time_policies_default_kind CHECK (NOT is_default OR kind = 'PUNCH_LOCATION');
CREATE UNIQUE INDEX time_policies_one_default ON time_policies (tenant_id, kind) WHERE is_default;
COMMENT ON COLUMN time_policies.is_default IS
    'PUNCH_LOCATION only: the policy of every employee no policy covers; one per company (T-0242).';
GRANT INSERT (is_default), UPDATE (is_default) ON time_policies TO app_user, app_worker;

-- (7) -------------------------------------------------------------------------------------------

CREATE TABLE time_punch_policy_overrides (
    id                    uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id             uuid        NOT NULL REFERENCES tenants (id),
    employee_id           uuid        NOT NULL,
    policy_id             uuid        NOT NULL,
    set_by_membership_id  uuid        NOT NULL,
    version               integer     NOT NULL DEFAULT 1 CHECK (version >= 1),
    created_at            timestamptz NOT NULL DEFAULT now(),
    updated_at            timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT time_punch_policy_overrides_employee_key UNIQUE (tenant_id, employee_id),
    CONSTRAINT time_punch_policy_overrides_employee_fk FOREIGN KEY (tenant_id, employee_id)
        REFERENCES employees (tenant_id, id),
    -- No cascade: a policy somebody has as his own is not deleted (the api answers 409 IN_USE first).
    CONSTRAINT time_punch_policy_overrides_policy_fk FOREIGN KEY (tenant_id, policy_id)
        REFERENCES time_policies (tenant_id, id),
    CONSTRAINT time_punch_policy_overrides_set_by_fk FOREIGN KEY (tenant_id, set_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
CREATE INDEX time_punch_policy_overrides_policy ON time_punch_policy_overrides (tenant_id, policy_id);
CREATE TRIGGER time_punch_policy_overrides_updated_at BEFORE UPDATE ON time_punch_policy_overrides
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE time_punch_policy_overrides IS
    'Tenant-owned. The PUNCH_LOCATION policy of one employee whatever the order of the policies (T-0242).';

ALTER TABLE time_punch_policy_overrides ENABLE ROW LEVEL SECURITY;
ALTER TABLE time_punch_policy_overrides FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON time_punch_policy_overrides
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

GRANT SELECT, DELETE ON time_punch_policy_overrides TO app_user, app_worker;
GRANT INSERT (tenant_id, employee_id, policy_id, set_by_membership_id) ON time_punch_policy_overrides TO app_user, app_worker;
GRANT UPDATE (policy_id, set_by_membership_id, version) ON time_punch_policy_overrides TO app_user, app_worker;
