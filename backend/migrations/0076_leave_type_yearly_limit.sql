-- 0076 — T-0248 S2 (first part): a yearly limit per leave type, and the later versions of the four types that T-0178
-- upgraded. Who may ask for a company type (`audience`) and the company type code come with the second part.
--
-- leave_types (per version, like every other column of the table):
--   max_days_per_year  at most this many counted days of the type per calendar year, PENDING and APPROVED requests
--                      together (1–366); NULL = no yearly limit. A statutory type grants its leave per event (death,
--                      birth, marriage ...), never per year, so only `unpaid` (Art. 116: the employer agrees to each
--                      one) may have it: `research/2026-12-24_T-0248_statutory-leave-limits.md` (ai-workspace).
--
-- Runtime roles get UPDATE of event_rule, event_window_days, min_notice_days and law_ref: `leave::ensure_setup` gives a
-- version made before T-0178 that is not in force yet the event rule of the law in place (T-0248 q592-4). The api
-- touches only such versions (law_ref NULL, start today or later, created before the first version of the code with a
-- law reference); every other change of a type is still a new version.
--
-- Works with the code of the release before it: a nullable column without default (no table rewrite), no row written,
-- every existing row satisfies the new checks (NULL limit); the old code never
-- names the new columns. The table already has RLS + FORCE and its tenant_isolation policy (0017).
--
-- Idempotent: `ADD COLUMN IF NOT EXISTS`, and every constraint checks the catalog first; a second run changes nothing.
-- Written by claude-backend (card T-0248 S2; number = the next free one when the PR opened), claude-db sign-off.

ALTER TABLE leave_types
    ADD COLUMN IF NOT EXISTS max_days_per_year integer;

DO $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint
                   WHERE conrelid = 'public.leave_types'::regclass AND conname = 'leave_types_max_days_per_year_check') THEN
        ALTER TABLE leave_types ADD CONSTRAINT leave_types_max_days_per_year_check
            CHECK (max_days_per_year BETWEEN 1 AND 366);
    END IF;
    IF NOT EXISTS (SELECT 1 FROM pg_constraint
                   WHERE conrelid = 'public.leave_types'::regclass AND conname = 'leave_types_yearly_limit_statutory') THEN
        ALTER TABLE leave_types ADD CONSTRAINT leave_types_yearly_limit_statutory
            CHECK (origin = 'COMPANY' OR code = 'unpaid' OR max_days_per_year IS NULL);
    END IF;
END
$$;

COMMENT ON COLUMN leave_types.max_days_per_year IS
    'At most this many counted days per calendar year, PENDING and APPROVED together; NULL = none. Statutory: unpaid only (T-0248).';

GRANT INSERT (max_days_per_year) ON leave_types TO app_user, app_worker;
GRANT UPDATE (event_rule, event_window_days, min_notice_days, law_ref) ON leave_types TO app_user, app_worker;
