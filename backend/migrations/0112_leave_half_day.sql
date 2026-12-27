-- 0112 — T-0253 S1: half-day leave.
--
-- The company switch is a setting (`leave.half_day_enabled`: a row of `tenant_settings`, no schema change). A leave
-- type says whether it may be taken as a half day, and a request of one day may be for its first or second half:
--
-- leave_types (per version, like every other column of the table):
--   half_day_allowed  true = a request of this type may be for half a day. Never for a type with pay tiers.
--
-- leave_requests:
--   day_part    NULL = whole days (every request before this file); FIRST_HALF / SECOND_HALF = half of ONE day
--               (start_date = end_date, days = 1: `days` stays the number of counted dates).
--   part_start_minute  the clock window of that half, in minutes from the midnight that starts start_date (local
--   part_end_minute    time of the shift): read from the employee's shift of the day when the request is sent and
--                      kept (a later roster change never moves a sent request). 0 <= start < end <= 2880: a night
--                      shift's half may end, or lie wholly, on the next day. Both set exactly when day_part is set.
--   days_x100   what the request takes from a balance, in hundredths of a day: 50 for a half day, else days * 100.
--               GENERATED from day_part and days, so no writer can store a figure that disagrees with them, and a
--               recount of `days` (0093) moves it in the same statement. Every sum of leave days reads this column.
--
-- One half of one day is held by at most one PENDING / APPROVED request of an employee (`leave_requests_one_half`);
-- the api refuses a half against a whole-day request under its per-employee lock, as it refuses every other overlap.
--
-- Works with the code of the release before it: it never names the new columns; `half_day_allowed` has a constant
-- default and the three request columns are nullable (no row written). `days_x100` is a STORED generated column:
-- adding it rewrites `leave_requests` once under the ACCESS EXCLUSIVE lock of this statement (each existing row gets
-- days * 100: whole numbers of days, nothing is rounded). The table holds one row per leave request, so the rewrite
-- is short; a generated column is chosen over a backfill + trigger because it cannot drift from `days`.
-- The tables already have RLS + FORCE and their tenant_isolation policies (0017); SELECT is granted on the whole
-- tables there, and a generated column takes no INSERT / UPDATE grant.
--
-- Idempotent: `ADD COLUMN IF NOT EXISTS`, every constraint checks the catalog first, `CREATE UNIQUE INDEX IF NOT
-- EXISTS`; a second run changes nothing.
-- Written by claude-backend (card T-0253 S1; 0112 given by claude-orch: 0111 is T-0237 slice 2, an open PR, and the
-- gapless test stays red until it merges); claude-db sign-off pending.

ALTER TABLE leave_types
    ADD COLUMN IF NOT EXISTS half_day_allowed boolean NOT NULL DEFAULT false;

ALTER TABLE leave_requests
    ADD COLUMN IF NOT EXISTS day_part text,
    ADD COLUMN IF NOT EXISTS part_start_minute integer,
    ADD COLUMN IF NOT EXISTS part_end_minute integer;

ALTER TABLE leave_requests
    ADD COLUMN IF NOT EXISTS days_x100 integer
        GENERATED ALWAYS AS (CASE WHEN day_part IS NULL THEN days * 100 ELSE 50 END) STORED;

DO $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint
                   WHERE conrelid = 'public.leave_types'::regclass
                     AND conname = 'leave_types_half_day_check') THEN
        ALTER TABLE leave_types ADD CONSTRAINT leave_types_half_day_check
            CHECK (NOT half_day_allowed OR pay_tiers IS NULL);
    END IF;
    IF NOT EXISTS (SELECT 1 FROM pg_constraint
                   WHERE conrelid = 'public.leave_requests'::regclass
                     AND conname = 'leave_requests_day_part_check') THEN
        ALTER TABLE leave_requests ADD CONSTRAINT leave_requests_day_part_check
            CHECK (CASE WHEN day_part IS NULL THEN part_start_minute IS NULL AND part_end_minute IS NULL
                        ELSE day_part IN ('FIRST_HALF', 'SECOND_HALF')
                             AND start_date = end_date AND days = 1
                             AND part_start_minute IS NOT NULL AND part_end_minute IS NOT NULL
                             AND part_start_minute >= 0 AND part_start_minute < part_end_minute
                             AND part_end_minute <= 2880
                   END);
    END IF;
END
$$;

CREATE UNIQUE INDEX IF NOT EXISTS leave_requests_one_half
    ON leave_requests (tenant_id, employee_id, start_date, day_part)
    WHERE day_part IS NOT NULL AND status IN ('PENDING', 'APPROVED');

COMMENT ON COLUMN leave_types.half_day_allowed IS
    'A request of this type may be for half a day, when the company setting leave.half_day_enabled is on (T-0253).';
COMMENT ON COLUMN leave_requests.day_part IS
    'NULL = whole days; FIRST_HALF / SECOND_HALF = half of the one day start_date (T-0253).';
COMMENT ON COLUMN leave_requests.part_start_minute IS
    'The half starts this many minutes after the midnight that starts start_date, from the shift at submit (T-0253).';
COMMENT ON COLUMN leave_requests.part_end_minute IS
    'The half ends this many minutes after that midnight; above 1440 = on the next day (T-0253).';
COMMENT ON COLUMN leave_requests.days_x100 IS
    'Hundredths of a day the request takes from a balance: 50 for a half day, else days * 100 (generated, T-0253).';

GRANT INSERT (half_day_allowed) ON leave_types TO app_user, app_worker;
GRANT INSERT (day_part, part_start_minute, part_end_minute) ON leave_requests TO app_user, app_worker;
