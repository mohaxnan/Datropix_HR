-- 0087 — T-0254 S1: the date window of a leave request.
--
-- The company setting (`leave.request_max_past_days`, `leave.request_max_future_days`: rows of `tenant_settings`, no
-- schema change) says how many days before and after today a request may start. A leave type may say otherwise:
--
-- leave_types (per version, like every other column of the table):
--   request_max_past_days    the start date is at most this many days before today; -1 = no limit for this type;
--                            NULL = the company setting (default). 0 = never before today.
--   request_max_future_days  the start date is at most this many days after today; -1 / NULL as above.
--   Both -1 to 3650 (ten years).
--
-- Permission `leave.request.outside_window`: a request for an employee in scope may start outside the window, with a
-- reason (the reason is written in the request's audit entry, not on the row).
--
-- Works with the code of the release before it: nullable columns without default (no table rewrite), no row written,
-- every existing row satisfies the new checks (NULL); the old code never names the new columns. The table already has
-- RLS + FORCE and its tenant_isolation policy (0017). The api and the worker get the same column rights, as on every
-- leave table.
--
-- Idempotent: `ADD COLUMN IF NOT EXISTS`, every constraint checks the catalog first, the permission row ON CONFLICT DO
-- NOTHING; a second run changes nothing.
-- Written by claude-backend (card T-0254 S1; 0087 = the next free number after main's 0086); claude-db sign-off pending.

ALTER TABLE leave_types
    ADD COLUMN IF NOT EXISTS request_max_past_days integer,
    ADD COLUMN IF NOT EXISTS request_max_future_days integer;

DO $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint
                   WHERE conrelid = 'public.leave_types'::regclass
                     AND conname = 'leave_types_request_max_past_days_check') THEN
        ALTER TABLE leave_types ADD CONSTRAINT leave_types_request_max_past_days_check
            CHECK (request_max_past_days BETWEEN -1 AND 3650);
    END IF;
    IF NOT EXISTS (SELECT 1 FROM pg_constraint
                   WHERE conrelid = 'public.leave_types'::regclass
                     AND conname = 'leave_types_request_max_future_days_check') THEN
        ALTER TABLE leave_types ADD CONSTRAINT leave_types_request_max_future_days_check
            CHECK (request_max_future_days BETWEEN -1 AND 3650);
    END IF;
END
$$;

COMMENT ON COLUMN leave_types.request_max_past_days IS
    'A request starts at most this many days before today; -1 = no limit; NULL = the company setting (T-0254).';
COMMENT ON COLUMN leave_types.request_max_future_days IS
    'A request starts at most this many days after today; -1 = no limit; NULL = the company setting (T-0254).';

GRANT INSERT (request_max_past_days, request_max_future_days) ON leave_types TO app_user, app_worker;

-- Permission catalog (global, no runtime grant).
INSERT INTO permissions (code, module, description)
VALUES ('leave.request.outside_window', 'leave',
        'Request leave for an employee in scope with a start date outside the request window, with a reason')
ON CONFLICT (code) DO NOTHING;
