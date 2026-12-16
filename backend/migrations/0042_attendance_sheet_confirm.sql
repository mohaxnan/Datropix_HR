-- 0042 — T-0149 part 2b: what confirming, reopening and the later days of a month need from the database.
--
-- (1) No day enters a version after its confirmation, also not from a parallel transaction (q407-1): the days trigger
--     takes the sheet row FOR SHARE, as the other triggers of 0039 do.
-- (2) A version exists only confirmed (q407-2): checked when the transaction commits. Without this, a version left
--     behind would keep its number and block the month.
-- (3) An event says only what happened (q407-3): CONFIRMED only for the version in force, REOPENED only for the last
--     version while the sheet is open, each once per version.
-- (4) A difference is added only to a sheet of the same legal entity (q407-4), and changed or settled only while its own
--     version is in force (d415-2); closing it (VOID) stays possible.
-- (5) time_sheet_days.leave_type_code and no_pattern: the stored day says which leave it was, and that no work pattern
--     applied, so a confirmed sheet is shown without computing anything again.
-- (6) time_sheets.later_days_version_id: the version whose days after the closing day were judged. The days of the
--     month after `closed_through`, and the week that ends in them, become differences exactly once per version. It is
--     set only to the version in force, so it never goes back and never becomes empty (d415-3).
-- (7) One day of a person is in force on one sheet only, whatever legal entities he worked for in the month (q415-1).
--     The application divides the days by the legal entity of each day; this trigger is the guard behind it.
-- (8) A difference may be caused by a changed hire date or end of service: cause EMPLOYMENT (q415-3).
--
-- Written by claude-backend (card T-0149; number given by claude-orch, 0040 and 0041 belong to other cards); sign-off
-- of claude-db pending. Additive. The code of the previous release never confirms a sheet, so it is not affected.

-- (5) -------------------------------------------------------------------------------------------

ALTER TABLE time_sheet_days
    ADD COLUMN leave_type_code text    CHECK (char_length(leave_type_code) BETWEEN 1 AND 64),
    ADD COLUMN no_pattern      boolean NOT NULL DEFAULT false,
    ADD CONSTRAINT time_sheet_days_leave_type_check CHECK (status = 'ON_LEAVE' OR leave_type_code IS NULL),
    ADD CONSTRAINT time_sheet_days_no_pattern_check CHECK (status = 'NOT_SCHEDULED' OR NOT no_pattern);
COMMENT ON COLUMN time_sheet_days.leave_type_code IS 'The leave type of an ON_LEAVE day (T-0149).';
COMMENT ON COLUMN time_sheet_days.no_pattern IS 'No work pattern applied on the day, and he was not exempt (T-0149).';
GRANT INSERT (leave_type_code, no_pattern) ON time_sheet_days TO app_user, app_worker;

-- (6) -------------------------------------------------------------------------------------------

ALTER TABLE time_sheets
    ADD COLUMN later_days_version_id uuid,
    ADD CONSTRAINT time_sheets_later_days_version_fk FOREIGN KEY (tenant_id, id, later_days_version_id)
        REFERENCES time_sheet_versions (tenant_id, sheet_id, id);
COMMENT ON COLUMN time_sheets.later_days_version_id IS
    'The version whose days after the closing day were judged (T-0149); equal to current_version_id = done.';
GRANT UPDATE (later_days_version_id) ON time_sheets TO app_user, app_worker;

CREATE FUNCTION time_sheets_check_later_days() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF NEW.later_days_version_id IS NOT NULL AND NOT EXISTS (
        SELECT 1 FROM time_sheet_versions
        WHERE tenant_id = NEW.tenant_id AND sheet_id = NEW.id AND id = NEW.later_days_version_id) THEN
        RETURN NEW; -- not a version of this sheet: the foreign key answers
    END IF;
    IF NEW.later_days_version_id IS NULL OR NEW.later_days_version_id IS DISTINCT FROM NEW.current_version_id THEN
        RAISE EXCEPTION 'later days are judged only for the version in force' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION time_sheets_check_later_days() FROM PUBLIC;
CREATE TRIGGER time_sheets_check_later_days BEFORE UPDATE ON time_sheets
    FOR EACH ROW WHEN (NEW.later_days_version_id IS DISTINCT FROM OLD.later_days_version_id)
    EXECUTE FUNCTION time_sheets_check_later_days();

-- (1) -------------------------------------------------------------------------------------------

CREATE OR REPLACE FUNCTION time_sheet_days_check_version() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
DECLARE
    target record;
BEGIN
    SELECT v.version_no, v.closed_through, s.version_count, s.month INTO target
    FROM time_sheet_versions v JOIN time_sheets s ON s.tenant_id = v.tenant_id AND s.id = v.sheet_id
    WHERE v.tenant_id = NEW.tenant_id AND v.id = NEW.version_id FOR SHARE OF s;
    IF NOT FOUND THEN
        RETURN NEW;
    END IF;
    IF target.version_no <= target.version_count THEN
        RAISE EXCEPTION 'a confirmed attendance sheet version cannot change' USING ERRCODE = '23514';
    END IF;
    IF NEW.work_date < target.month OR NEW.work_date > target.closed_through THEN
        RAISE EXCEPTION 'the day is outside the closed days of the sheet' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION time_sheet_days_check_version() FROM PUBLIC;

-- (2) -------------------------------------------------------------------------------------------

CREATE FUNCTION time_sheet_versions_check_confirmed() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
DECLARE
    confirmed integer;
BEGIN
    SELECT version_count INTO confirmed FROM time_sheets WHERE tenant_id = NEW.tenant_id AND id = NEW.sheet_id;
    IF confirmed < NEW.version_no THEN
        RAISE EXCEPTION 'an attendance sheet version is written and confirmed in one transaction'
            USING ERRCODE = '23514';
    END IF;
    RETURN NULL;
END
$fn$;
REVOKE ALL ON FUNCTION time_sheet_versions_check_confirmed() FROM PUBLIC;
CREATE CONSTRAINT TRIGGER time_sheet_versions_check_confirmed AFTER INSERT ON time_sheet_versions
    DEFERRABLE INITIALLY DEFERRED
    FOR EACH ROW EXECUTE FUNCTION time_sheet_versions_check_confirmed();

-- (3) -------------------------------------------------------------------------------------------

CREATE UNIQUE INDEX time_sheet_events_once ON time_sheet_events (tenant_id, version_id, kind)
    WHERE version_id IS NOT NULL;

CREATE FUNCTION time_sheet_events_check() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
DECLARE
    sheet record;
BEGIN
    SELECT s.current_version_id, s.version_count, v.version_no INTO sheet
    FROM time_sheets s JOIN time_sheet_versions v ON v.tenant_id = s.tenant_id AND v.sheet_id = s.id
    WHERE s.tenant_id = NEW.tenant_id AND s.id = NEW.sheet_id AND v.id = NEW.version_id FOR SHARE OF s;
    IF NOT FOUND THEN
        RETURN NEW;
    END IF;
    IF (NEW.kind = 'CONFIRMED' AND sheet.current_version_id IS DISTINCT FROM NEW.version_id)
        OR (NEW.kind = 'REOPENED'
            AND (sheet.current_version_id IS NOT NULL OR sheet.version_no <> sheet.version_count)) THEN
        RAISE EXCEPTION 'the history of an attendance sheet says only what happened' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION time_sheet_events_check() FROM PUBLIC;
CREATE TRIGGER time_sheet_events_check BEFORE INSERT ON time_sheet_events
    FOR EACH ROW WHEN (NEW.version_id IS NOT NULL) EXECUTE FUNCTION time_sheet_events_check();

-- (4) -------------------------------------------------------------------------------------------

CREATE OR REPLACE FUNCTION time_sheet_differences_check() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
DECLARE
    sheet record;
    source record;
BEGIN
    IF TG_OP = 'INSERT' THEN
        SELECT s.month, s.current_version_id INTO sheet
        FROM time_sheets s JOIN time_sheet_versions v ON v.tenant_id = s.tenant_id AND v.sheet_id = s.id
        WHERE v.tenant_id = NEW.tenant_id AND v.id = NEW.version_id FOR SHARE OF s;
        IF NOT FOUND THEN
            RETURN NEW;
        END IF;
        IF sheet.current_version_id IS DISTINCT FROM NEW.version_id THEN
            RAISE EXCEPTION 'a difference needs the confirmed version in force' USING ERRCODE = '23514';
        END IF;
        IF NEW.work_date < sheet.month OR NEW.work_date >= sheet.month + interval '1 month' THEN
            RAISE EXCEPTION 'the day is outside the month of the sheet' USING ERRCODE = '23514';
        END IF;
        RETURN NEW;
    END IF;
    IF OLD.status <> 'PENDING' THEN
        RAISE EXCEPTION 'a settled attendance difference cannot change' USING ERRCODE = '23514';
    END IF;
    SELECT s.legal_entity_id, s.current_version_id INTO source
    FROM time_sheets s JOIN time_sheet_versions v ON v.tenant_id = s.tenant_id AND v.sheet_id = s.id
    WHERE v.tenant_id = NEW.tenant_id AND v.id = NEW.version_id FOR SHARE OF s;
    IF NEW.status <> 'VOID' AND source.current_version_id IS DISTINCT FROM NEW.version_id THEN
        RAISE EXCEPTION 'a difference is settled only while its version is in force' USING ERRCODE = '23514';
    END IF;
    IF NEW.settled_sheet_id IS NOT NULL THEN
        SELECT month, current_version_id, legal_entity_id INTO sheet FROM time_sheets
        WHERE tenant_id = NEW.tenant_id AND id = NEW.settled_sheet_id FOR SHARE;
        IF NOT FOUND THEN
            RETURN NEW;
        END IF;
        IF sheet.current_version_id IS NOT NULL OR sheet.month <= NEW.work_date THEN
            RAISE EXCEPTION 'a difference is added to an open sheet of a later month' USING ERRCODE = '23514';
        END IF;
        IF source.legal_entity_id IS DISTINCT FROM sheet.legal_entity_id THEN
            RAISE EXCEPTION 'a difference is added to a sheet of the same legal entity' USING ERRCODE = '23514';
        END IF;
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION time_sheet_differences_check() FROM PUBLIC;

-- (7) -------------------------------------------------------------------------------------------

CREATE FUNCTION time_sheets_one_sheet_a_day() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    -- Two sheets of one month are confirmed one after the other, so the second sees the first.
    PERFORM pg_advisory_xact_lock(hashtextextended('time_sheet_month:' || NEW.tenant_id || ':' || NEW.month, 0));
    IF EXISTS (
        SELECT 1 FROM time_sheets other
        JOIN time_sheet_days theirs ON theirs.tenant_id = other.tenant_id AND theirs.version_id = other.current_version_id
        JOIN time_sheet_days mine ON mine.tenant_id = theirs.tenant_id AND mine.version_id = NEW.current_version_id
            AND mine.employee_id = theirs.employee_id AND mine.work_date = theirs.work_date
        WHERE other.tenant_id = NEW.tenant_id AND other.month = NEW.month AND other.id <> NEW.id) THEN
        RAISE EXCEPTION 'a day of a person is confirmed on one attendance sheet only' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION time_sheets_one_sheet_a_day() FROM PUBLIC;
CREATE TRIGGER time_sheets_one_sheet_a_day BEFORE UPDATE ON time_sheets
    FOR EACH ROW WHEN (NEW.current_version_id IS NOT NULL AND NEW.current_version_id IS DISTINCT FROM OLD.current_version_id)
    EXECUTE FUNCTION time_sheets_one_sheet_a_day();

-- (8) -------------------------------------------------------------------------------------------

ALTER TABLE time_sheet_differences
    DROP CONSTRAINT time_sheet_differences_cause_check,
    ADD CONSTRAINT time_sheet_differences_cause_check CHECK (cause IN ('PUNCH', 'CORRECTION', 'LEAVE', 'HOLIDAY',
        'AFTER_CLOSE', 'EXCLUSION', 'EMPLOYMENT'));
