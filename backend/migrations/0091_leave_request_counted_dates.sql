-- 0091 — T-0254 S2: the dates a leave request was counted from.
--
-- A type counted in working days counts the employee's own work days (his published schedule; a date no schedule
-- covers follows the company weekend; holidays never count). The api stores the dates behind `days` on the request
-- when it is sent, so a later roster or pattern change never changes a sent request:
--
-- leave_requests:
--   counted_dates  the counted dates, in order; as many as `days`, each inside start_date..end_date, no NULL element.
--                  NULL = a request sent before this column (its basis was not kept).
--
-- Nothing rewrites `days` after the insert (no UPDATE grant on it), so the check holds for the life of a row.
--
-- Works with the code of the release before it: one nullable column without default (no table rewrite), no row
-- written, every existing row satisfies the new check (NULL); the old code never names the column. The table already
-- has RLS + FORCE and its tenant_isolation policy (0017). The api and the worker get the same column rights, as on
-- every leave table.
--
-- Idempotent: `ADD COLUMN IF NOT EXISTS`, the constraint checks the catalog first; a second run changes nothing.
-- Written by claude-backend (card T-0254 S2; 0091 reserved by claude-orch: 0090 is T-0264 S1, PR #720);
-- claude-db sign-off pending.

ALTER TABLE leave_requests
    ADD COLUMN IF NOT EXISTS counted_dates date[];

DO $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint
                   WHERE conrelid = 'public.leave_requests'::regclass
                     AND conname = 'leave_requests_counted_dates_check') THEN
        ALTER TABLE leave_requests ADD CONSTRAINT leave_requests_counted_dates_check
            CHECK (counted_dates IS NULL
                   OR (cardinality(counted_dates) = days
                       AND array_position(counted_dates, NULL) IS NULL
                       AND start_date <= ALL (counted_dates)
                       AND end_date >= ALL (counted_dates)));
    END IF;
END
$$;

COMMENT ON COLUMN leave_requests.counted_dates IS
    'The dates days was counted from at submit (T-0254); NULL = sent before the basis was kept.';

GRANT INSERT (counted_dates) ON leave_requests TO app_user, app_worker;
