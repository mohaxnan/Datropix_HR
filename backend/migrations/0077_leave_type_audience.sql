-- 0077 — T-0248 S2 part 2: the company's own leave types. Who may ask for one, and the code a company type takes.
--
-- leave_types (per version, like every other column of the table):
--   audience  who may ask for a COMPANY type: the `approvals` audience (legal entities, org units with their sub-units,
--             months of service, roles, employee groups, include / exclude), ids and codes only; a JSON object, NULL =
--             every active employee. A statutory type has none: the law says who may take it.
--   code      a COMPANY type's code starts with `co_` (the api makes the type through `POST /v1/leave/types`), so it
--             never meets a statutory code that a later release adds.
--
-- Works with the code of the release before it: a nullable column without default (no table rewrite), no row written,
-- every existing row satisfies the new checks (all are STATUTORY with NULL audience: COMPANY types are made from this
-- release on); the old code never names the column. The table already has RLS + FORCE and its tenant_isolation policy
-- (0017). Runtime roles get INSERT on the new column only: a change of the audience is a new version.
--
-- Idempotent: `ADD COLUMN IF NOT EXISTS`, and every constraint checks the catalog first; a second run changes nothing.
-- Written by claude-backend (card T-0248 S2 part 2; 0077 = the next free number), claude-db sign-off.

ALTER TABLE leave_types
    ADD COLUMN IF NOT EXISTS audience jsonb;

DO $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint
                   WHERE conrelid = 'public.leave_types'::regclass AND conname = 'leave_types_audience_check') THEN
        ALTER TABLE leave_types ADD CONSTRAINT leave_types_audience_check
            CHECK (audience IS NULL OR jsonb_typeof(audience) = 'object');
    END IF;
    IF NOT EXISTS (SELECT 1 FROM pg_constraint
                   WHERE conrelid = 'public.leave_types'::regclass AND conname = 'leave_types_audience_company') THEN
        ALTER TABLE leave_types ADD CONSTRAINT leave_types_audience_company
            CHECK (origin = 'COMPANY' OR audience IS NULL);
    END IF;
    IF NOT EXISTS (SELECT 1 FROM pg_constraint
                   WHERE conrelid = 'public.leave_types'::regclass AND conname = 'leave_types_company_code') THEN
        ALTER TABLE leave_types ADD CONSTRAINT leave_types_company_code
            CHECK (origin = 'STATUTORY' OR code ~ '^co_[a-z0-9_]{1,27}$');
    END IF;
END
$$;

COMMENT ON COLUMN leave_types.audience IS
    'Who may ask for a COMPANY type (approvals audience JSON object); NULL = every active employee. Statutory: NULL (T-0248).';

GRANT INSERT (audience) ON leave_types TO app_user, app_worker;
