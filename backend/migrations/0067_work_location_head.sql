-- 0067 — T-0236 slice 3: the manager of a work location (approval step BRANCH_MANAGER) and a version for its edits.
--
-- work_locations.head_employee_id  the employee who manages the location; NULL = none. The composite FK keeps him in the
--                                  SAME company (the pair (tenant_id, id) must exist), whatever the application sends.
-- work_locations.head_since        civil date since when he manages it; set exactly when the manager is set.
-- work_locations.version           +1 on every change of the location (fields or manager); a change of the manager names
--                                  the version the person saw (409 STALE_VERSION otherwise).
--
-- Same shape as the head of an org unit (0038). Works with the code of the release before it: two nullable columns
-- without a default and one NOT NULL column with a constant default (no table rewrite, no UPDATE); the old code never
-- names them. Who managed a location before is in `audit_events`. The table already has RLS + FORCE and its
-- tenant_isolation policy (0046); runtime roles get UPDATE on the three columns only (a new location starts without a
-- manager at version 1, so no INSERT grant). Whether the manager can approve today (active, has a user) is read when a
-- step becomes active: a person who leaves is not removed here.
--
-- Idempotent: every step checks the catalog first, so a second run changes nothing.
-- Written by claude-backend (card T-0236; number given by claude-orch); sign-off of claude-db pending.

ALTER TABLE work_locations
    ADD COLUMN IF NOT EXISTS head_employee_id uuid,
    ADD COLUMN IF NOT EXISTS head_since       date,
    ADD COLUMN IF NOT EXISTS version          integer NOT NULL DEFAULT 1;

DO $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint
                   WHERE conrelid = 'public.work_locations'::regclass AND conname = 'work_locations_head_since_check') THEN
        ALTER TABLE work_locations ADD CONSTRAINT work_locations_head_since_check
            CHECK ((head_employee_id IS NULL) = (head_since IS NULL));
    END IF;
    IF NOT EXISTS (SELECT 1 FROM pg_constraint
                   WHERE conrelid = 'public.work_locations'::regclass AND conname = 'work_locations_head_employee_fk') THEN
        ALTER TABLE work_locations ADD CONSTRAINT work_locations_head_employee_fk
            FOREIGN KEY (tenant_id, head_employee_id) REFERENCES employees (tenant_id, id);
    END IF;
    IF NOT EXISTS (SELECT 1 FROM pg_constraint
                   WHERE conrelid = 'public.work_locations'::regclass AND conname = 'work_locations_version_check') THEN
        ALTER TABLE work_locations ADD CONSTRAINT work_locations_version_check CHECK (version >= 1);
    END IF;
END
$$;

CREATE INDEX IF NOT EXISTS work_locations_head_employee ON work_locations (tenant_id, head_employee_id)
    WHERE head_employee_id IS NOT NULL;

COMMENT ON COLUMN work_locations.head_employee_id IS
    'Manager of the location: an employee of the same company (composite FK); NULL = none (T-0236).';
COMMENT ON COLUMN work_locations.head_since IS 'Civil date since when head_employee_id manages the location.';
COMMENT ON COLUMN work_locations.version IS '+1 on every change of the location (fields or manager), T-0236.';

GRANT UPDATE (head_employee_id, head_since, version) ON work_locations TO app_user, app_worker;
