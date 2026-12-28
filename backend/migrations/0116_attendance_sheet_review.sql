-- 0116 — T-0244 S6 (server): the monthly attendance sheet confirmed through the company's approval chain.
--
-- With the company setting `time.sheet_review_by_chain` on, confirming a sheet writes its version as before and sends an
-- approval request of the built-in kind `attendance_review` in the same transaction. Until that request is approved the
-- sheet keeps its numbers (nobody changes a day under review) but pay does not read it as confirmed.
--
-- (1) time_sheet_versions + review_request_id: the request that reviews this version. Written with the version, never
--     changed (versions are insert-only: no UPDATE grant exists). NULL = confirmed without a chain, as every version
--     from before this file. It stays after the decision, so the request always finds its record.
-- (2) time_sheets + review_pending: the version in force still waits for its review. The api sets it together with the
--     version; the worker clears it when the request is approved, and clears it together with the version when the
--     request is returned, rejected or cancelled (the sheet is open again). Guards: it is true only while a version is
--     in force (CHECK), and only when that version carries a review request (trigger).
--
-- Works with the code of the release before it: that code never sets either column (false / NULL), and reads a sheet
-- by `current_version_id` alone, which is what it meant before. No new table, policy or permission; both tables keep
-- RLS + FORCE and their tenant_isolation policy. The request kind itself is data of the api (`ensure_builtin_type`),
-- not of this file.
--
-- Idempotent: every step checks the catalog or uses IF NOT EXISTS / OR REPLACE; a second run changes nothing.
-- Written by claude-backend (card T-0244 S6; 0116 given by claude-orch: 0112-0115 belong to PRs #865, #867, #868 and
-- T-0257); claude-db sign-off pending.

-- (1) -------------------------------------------------------------------------------------------

ALTER TABLE time_sheet_versions ADD COLUMN IF NOT EXISTS review_request_id uuid;
COMMENT ON COLUMN time_sheet_versions.review_request_id IS
    'The approval request that reviews this version (T-0244 S6); NULL = confirmed without a chain.';

DO $do$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint
         WHERE conrelid = 'public.time_sheet_versions'::regclass
           AND conname = 'time_sheet_versions_review_request_fk'
    ) THEN
        ALTER TABLE public.time_sheet_versions
            ADD CONSTRAINT time_sheet_versions_review_request_fk FOREIGN KEY (tenant_id, review_request_id)
                REFERENCES public.approval_requests (tenant_id, id);
    END IF;
END
$do$;

-- One request reviews one version.
CREATE UNIQUE INDEX IF NOT EXISTS time_sheet_versions_review_request
    ON time_sheet_versions (tenant_id, review_request_id) WHERE review_request_id IS NOT NULL;

-- Both roles, as the other INSERT columns of this table in 0039. Only the api code writes it: it sends a sheet for
-- review; the worker never inserts a version.
GRANT INSERT (review_request_id) ON time_sheet_versions TO app_user, app_worker;

-- (2) -------------------------------------------------------------------------------------------

ALTER TABLE time_sheets ADD COLUMN IF NOT EXISTS review_pending boolean NOT NULL DEFAULT false;
COMMENT ON COLUMN time_sheets.review_pending IS
    'The version in force waits for its approval chain (T-0244 S6): pay does not read the sheet as confirmed yet.';

DO $do$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint
         WHERE conrelid = 'public.time_sheets'::regclass AND conname = 'time_sheets_review_needs_version'
    ) THEN
        ALTER TABLE public.time_sheets
            ADD CONSTRAINT time_sheets_review_needs_version
                CHECK (NOT review_pending OR current_version_id IS NOT NULL);
    END IF;
END
$do$;

GRANT UPDATE (review_pending) ON time_sheets TO app_user, app_worker;

-- A row the caller cannot see (another company, or a wrong id) is left to RLS and to the foreign key, as in 0039.
CREATE OR REPLACE FUNCTION time_sheets_check_review() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM time_sheet_versions
         WHERE tenant_id = NEW.tenant_id AND sheet_id = NEW.id AND id = NEW.current_version_id
           AND review_request_id IS NOT NULL
    ) THEN
        RAISE EXCEPTION 'an attendance sheet waits only for the review of its version in force'
            USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION time_sheets_check_review() FROM PUBLIC;

DROP TRIGGER IF EXISTS time_sheets_check_review ON time_sheets;
CREATE TRIGGER time_sheets_check_review BEFORE UPDATE ON time_sheets
    FOR EACH ROW WHEN (NEW.review_pending AND (NOT OLD.review_pending
                                               OR NEW.current_version_id IS DISTINCT FROM OLD.current_version_id))
    EXECUTE FUNCTION time_sheets_check_review();
