-- 0073 — T-0178 slice 1: the missing statutory leave types (maternity, Iddah, a brother's or sister's death, ...), the
-- event a leave is counted from, the statutory floor and the types whose reason is private.
--
-- leave_types (per version, like every other column of the table):
--   origin             STATUTORY = a type of the labour law (seeded by the api from its defaults); COMPANY = the
--                      company's own type (slice 2). Existing rows are all statutory: the default fills them.
--   event_rule         NONE / OPTIONAL / REQUIRED: does a request carry the date of the event the leave belongs to
--                      (date of death, birth, expected birth, marriage, exam)?
--   event_window_days  every day of a request falls within this many days from the event date (paternity: 7);
--                      NULL = no window.
--   self_service       false = only HR (on behalf) records it; the employee does not see it in her list (Iddah).
--   private            the type tells a health or family reason: readers outside the employee and HR see "Leave".
--   min_notice_days    a request the employee sends herself starts at least this many days after the day she sends it
--                      (exam leave: 15, Art. 115).
--   law_ref            the article the type comes from, shown on the page (for example `Art. 151(1)`).
-- leave_requests.event_date  the date of that event (civil date); NULL for a type without one and for every request
--                            made before this release.
--
-- Works with the code of the release before it: only nullable or defaulted columns (constant defaults: no table
-- rewrite, no UPDATE); the old code never names them. No row is written here: the api adds the new statutory types to
-- each company on its next use of leave (`leave::ensure_setup`) and never changes an existing version (a version is
-- an insert). Both tables already have RLS + FORCE and their tenant_isolation policies (0017); runtime roles get INSERT
-- on the new columns only (UPDATE of leave_types stays name / enabled, of leave_requests status and cancellation).
--
-- Idempotent: `ADD COLUMN IF NOT EXISTS`, and every constraint checks the catalog first; a second run changes nothing.
-- Written by claude-backend (card T-0178; number given by claude-orch: 0070–0072 are in flight), claude-db sign-off.

ALTER TABLE leave_types
    ADD COLUMN IF NOT EXISTS origin            text    NOT NULL DEFAULT 'STATUTORY',
    ADD COLUMN IF NOT EXISTS event_rule        text    NOT NULL DEFAULT 'NONE',
    ADD COLUMN IF NOT EXISTS event_window_days integer,
    ADD COLUMN IF NOT EXISTS self_service      boolean NOT NULL DEFAULT true,
    ADD COLUMN IF NOT EXISTS private           boolean NOT NULL DEFAULT false,
    ADD COLUMN IF NOT EXISTS min_notice_days   integer NOT NULL DEFAULT 0,
    ADD COLUMN IF NOT EXISTS law_ref           text;

ALTER TABLE leave_requests
    ADD COLUMN IF NOT EXISTS event_date date;

DO $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint
                   WHERE conrelid = 'public.leave_types'::regclass AND conname = 'leave_types_origin_check') THEN
        ALTER TABLE leave_types ADD CONSTRAINT leave_types_origin_check
            CHECK (origin IN ('STATUTORY', 'COMPANY'));
    END IF;
    IF NOT EXISTS (SELECT 1 FROM pg_constraint
                   WHERE conrelid = 'public.leave_types'::regclass AND conname = 'leave_types_event_rule_check') THEN
        ALTER TABLE leave_types ADD CONSTRAINT leave_types_event_rule_check
            CHECK (event_rule IN ('NONE', 'OPTIONAL', 'REQUIRED'));
    END IF;
    IF NOT EXISTS (SELECT 1 FROM pg_constraint
                   WHERE conrelid = 'public.leave_types'::regclass AND conname = 'leave_types_event_window_days_check') THEN
        ALTER TABLE leave_types ADD CONSTRAINT leave_types_event_window_days_check
            CHECK (event_window_days BETWEEN 1 AND 366);
    END IF;
    IF NOT EXISTS (SELECT 1 FROM pg_constraint
                   WHERE conrelid = 'public.leave_types'::regclass AND conname = 'leave_types_min_notice_days_check') THEN
        ALTER TABLE leave_types ADD CONSTRAINT leave_types_min_notice_days_check
            CHECK (min_notice_days BETWEEN 0 AND 90);
    END IF;
    IF NOT EXISTS (SELECT 1 FROM pg_constraint
                   WHERE conrelid = 'public.leave_types'::regclass AND conname = 'leave_types_law_ref_check') THEN
        ALTER TABLE leave_types ADD CONSTRAINT leave_types_law_ref_check
            CHECK (char_length(law_ref) BETWEEN 1 AND 60);
    END IF;
    IF NOT EXISTS (SELECT 1 FROM pg_constraint
                   WHERE conrelid = 'public.leave_requests'::regclass AND conname = 'leave_requests_event_date_check') THEN
        ALTER TABLE leave_requests ADD CONSTRAINT leave_requests_event_date_check
            CHECK (event_date <= start_date + 366);
    END IF;
END
$$;

COMMENT ON COLUMN leave_types.origin IS
    'STATUTORY = labour-law type seeded by the api; COMPANY = the company''s own type (T-0178).';
COMMENT ON COLUMN leave_types.event_rule IS
    'NONE / OPTIONAL / REQUIRED: a request carries the date of its event (death, birth, marriage, exam) (T-0178).';
COMMENT ON COLUMN leave_types.event_window_days IS
    'Every day of a request falls within this many days from the event date; NULL = no window (T-0178).';
COMMENT ON COLUMN leave_types.self_service IS
    'false = only HR records it on behalf of the employee (T-0178).';
COMMENT ON COLUMN leave_types.private IS
    'The type tells a health or family reason: shown as "Leave" outside the employee and HR (T-0178).';
COMMENT ON COLUMN leave_types.min_notice_days IS
    'A self-sent request starts at least this many days after it is sent (T-0178).';
COMMENT ON COLUMN leave_types.law_ref IS
    'The article the type comes from, shown on the page (T-0178).';
COMMENT ON COLUMN leave_requests.event_date IS
    'The date of the event the leave is counted from (death, birth, marriage, exam); NULL = none (T-0178).';

GRANT INSERT (origin, event_rule, event_window_days, self_service, private, min_notice_days, law_ref)
    ON leave_types TO app_user, app_worker;
GRANT INSERT (event_date) ON leave_requests TO app_user, app_worker;
