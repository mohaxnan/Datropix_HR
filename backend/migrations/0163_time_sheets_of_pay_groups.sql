-- 0163 — T-0288 S2: the attendance sheet of a pay group with a cut-off day.
--
-- Until now a sheet was one legal entity and one calendar month. A pay group that counts other days (0154: from one cut-off day to
-- the next) now has a sheet of its own for each month, on which the people it pays stand with these days. Everybody else stays on
-- the sheet of the legal entity. No row of today changes: `pay_group_id` NULL is the sheet of the legal entity.
--
-- (1) time_sheets.pay_group_id         whose sheet it is. One sheet per legal entity, month and pay group.
-- (2) time_sheet_versions.counted_from the first day the confirmed sheet judges, when it is before its month.
-- (3) time_sheet_people                where a person stands in a confirmed version, when it is not simply the days of the month the legal
--                                      entity employed him. Written with the version and never changed, so a confirmed day keeps its sheet
--                                      whatever the pay group chooses later.
-- (4) the triggers of 0039, 0042, 0065 and 0084 look at these days and no longer only at the calendar month. Each of them keeps every check it had.
-- (5) payroll_pay_groups: the cut-off day no longer needs the source LIVE or NONE (the check of 0154 goes).
--
-- DEPLOY: 1. the release with S1 (T-0288) on every api and worker first: a release before it names the unique key that goes here in
-- ON CONFLICT and then fails on every decision, ready mark and confirmation, also of a sheet that exists. 2. this file. 3. the
-- release with S2 on every api and worker. Only then may a pay group get a cut-off day: the release before does not know its sheet.
-- ROLLBACK: with no row that has a pay_group_id: drop the two indexes of (1), add UNIQUE (tenant_id, legal_entity_id, month) again, put
-- the functions of (4) back as the migrations they name have them, drop the table of (3) and the columns of (1) and (2).

-- (1) ------------------------------------------------------------------------------------------------------------------
ALTER TABLE time_sheets
    ADD COLUMN pay_group_id uuid,
    ADD CONSTRAINT time_sheets_pay_group_fk FOREIGN KEY (tenant_id, legal_entity_id, pay_group_id)
        REFERENCES payroll_pay_groups (tenant_id, legal_entity_id, id),
    DROP CONSTRAINT time_sheets_tenant_id_legal_entity_id_month_key;
COMMENT ON COLUMN time_sheets.pay_group_id IS
    'The pay group whose people stand on this sheet with the days it counts (T-0288 S2); NULL = the sheet of the legal entity.';
CREATE UNIQUE INDEX time_sheets_one_of_an_entity ON time_sheets (tenant_id, legal_entity_id, month) WHERE pay_group_id IS NULL;
CREATE UNIQUE INDEX time_sheets_one_of_a_group ON time_sheets (tenant_id, pay_group_id, month) WHERE pay_group_id IS NOT NULL;
GRANT INSERT (pay_group_id) ON time_sheets TO app_user, app_worker;

-- (2) ------------------------------------------------------------------------------------------------------------------
ALTER TABLE time_sheet_versions ADD COLUMN counted_from date;
COMMENT ON COLUMN time_sheet_versions.counted_from IS
    'The first judged day when it is before the month of the sheet (T-0288 S2); NULL = the first of the month.';
GRANT INSERT (counted_from) ON time_sheet_versions TO app_user, app_worker;

-- (3) ------------------------------------------------------------------------------------------------------------------
CREATE TABLE time_sheet_people (
    id           uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id    uuid        NOT NULL REFERENCES tenants (id),
    version_id   uuid        NOT NULL,
    employee_id  uuid        NOT NULL,
    first_day    date,
    last_day     date,
    created_at   timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT time_sheet_people_one UNIQUE (tenant_id, version_id, employee_id),
    CONSTRAINT time_sheet_people_days CHECK ((first_day IS NULL) = (last_day IS NULL) AND first_day <= last_day),
    CONSTRAINT time_sheet_people_version_fk FOREIGN KEY (tenant_id, version_id) REFERENCES time_sheet_versions (tenant_id, id),
    CONSTRAINT time_sheet_people_employee_fk FOREIGN KEY (tenant_id, employee_id) REFERENCES employees (tenant_id, id)
);
COMMENT ON TABLE time_sheet_people IS
    'Tenant-owned. The days of a person on a confirmed sheet; without days = all of them stand on another sheet; insert-only (T-0288 S2).';
CREATE INDEX time_sheet_people_employee ON time_sheet_people (tenant_id, employee_id);

ALTER TABLE time_sheet_people ENABLE ROW LEVEL SECURITY;
ALTER TABLE time_sheet_people FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON time_sheet_people
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
GRANT SELECT, INSERT (tenant_id, version_id, employee_id, first_day, last_day) ON time_sheet_people TO app_user, app_worker;

CREATE FUNCTION time_sheet_people_check_version() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
DECLARE
    target record;
BEGIN
    SELECT v.version_no, v.closed_through, COALESCE(v.counted_from, s.month) AS counted_from, s.version_count INTO target
    FROM time_sheet_versions v JOIN time_sheets s ON s.tenant_id = v.tenant_id AND s.id = v.sheet_id
    WHERE v.tenant_id = NEW.tenant_id AND v.id = NEW.version_id FOR SHARE OF s;
    IF NOT FOUND THEN
        RETURN NEW; -- the foreign key answers
    END IF;
    IF target.version_no <= target.version_count THEN
        RAISE EXCEPTION 'a confirmed attendance sheet version cannot change' USING ERRCODE = '23514';
    END IF;
    IF NEW.first_day < target.counted_from THEN
        RAISE EXCEPTION 'the days of a person are outside the days of the sheet' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION time_sheet_people_check_version() FROM PUBLIC;
CREATE TRIGGER time_sheet_people_check_version BEFORE INSERT ON time_sheet_people
    FOR EACH ROW EXECUTE FUNCTION time_sheet_people_check_version();

-- (4) ------------------------------------------------------------------------------------------------------------------
-- As in 0039, and: the first judged day is before the month, and at most two months before its end.
CREATE OR REPLACE FUNCTION time_sheet_versions_check_next() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
DECLARE
    sheet record;
BEGIN
    SELECT month, current_version_id, version_count INTO sheet FROM time_sheets
    WHERE tenant_id = NEW.tenant_id AND id = NEW.sheet_id FOR NO KEY UPDATE;
    IF NOT FOUND THEN
        RETURN NEW;
    END IF;
    IF sheet.current_version_id IS NOT NULL THEN
        RAISE EXCEPTION 'the attendance sheet is already confirmed' USING ERRCODE = '23514';
    END IF;
    IF NEW.version_no <> sheet.version_count + 1 THEN
        RAISE EXCEPTION 'attendance sheet versions are numbered without gaps' USING ERRCODE = '23514';
    END IF;
    IF NEW.closed_through < sheet.month OR NEW.closed_through >= sheet.month + interval '1 month' THEN
        RAISE EXCEPTION 'the closing day is outside the month of the sheet' USING ERRCODE = '23514';
    END IF;
    IF NEW.counted_from >= sheet.month OR NEW.counted_from < sheet.month - interval '1 month' THEN
        RAISE EXCEPTION 'the first day of the sheet is not in the month before it' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;

-- As in 0042, from the first judged day on.
CREATE OR REPLACE FUNCTION time_sheet_days_check_version() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
DECLARE
    target record;
BEGIN
    SELECT v.version_no, v.closed_through, s.version_count, COALESCE(v.counted_from, s.month) AS counted_from INTO target
    FROM time_sheet_versions v JOIN time_sheets s ON s.tenant_id = v.tenant_id AND s.id = v.sheet_id
    WHERE v.tenant_id = NEW.tenant_id AND v.id = NEW.version_id FOR SHARE OF s;
    IF NOT FOUND THEN
        RETURN NEW;
    END IF;
    IF target.version_no <= target.version_count THEN
        RAISE EXCEPTION 'a confirmed attendance sheet version cannot change' USING ERRCODE = '23514';
    END IF;
    IF NEW.work_date < target.counted_from OR NEW.work_date > target.closed_through THEN
        RAISE EXCEPTION 'the day is outside the closed days of the sheet' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;

-- As in 0065, from the first judged day on. The sheet of a pay group ends on its closing day: a later day is on its next sheet. What a
-- difference is added to is a sheet of a later month than the one it was confirmed on.
CREATE OR REPLACE FUNCTION time_sheet_differences_check() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
DECLARE
    sheet record;
    source record;
    -- What a move or a settlement outside payroll may change.
    moving CONSTANT text[] := ARRAY['status', 'settled_sheet_id', 'reason'];
BEGIN
    IF TG_OP = 'INSERT' THEN
        SELECT s.current_version_id, COALESCE(v.counted_from, s.month) AS counted_from,
               CASE WHEN s.pay_group_id IS NULL THEN (s.month + interval '1 month')::date - 1 ELSE v.closed_through END AS last_day
          INTO sheet
        FROM time_sheets s JOIN time_sheet_versions v ON v.tenant_id = s.tenant_id AND v.sheet_id = s.id
        WHERE v.tenant_id = NEW.tenant_id AND v.id = NEW.version_id FOR SHARE OF s;
        IF NOT FOUND THEN
            RETURN NEW;
        END IF;
        IF sheet.current_version_id IS DISTINCT FROM NEW.version_id THEN
            RAISE EXCEPTION 'a difference needs the confirmed version in force' USING ERRCODE = '23514';
        END IF;
        IF NEW.work_date < sheet.counted_from OR NEW.work_date > sheet.last_day THEN
            RAISE EXCEPTION 'the day is outside the days of the sheet' USING ERRCODE = '23514';
        END IF;
        RETURN NEW;
    END IF;
    IF OLD.status = 'ADDED' THEN
        IF NEW.status NOT IN ('ADDED', 'SETTLED_OUTSIDE')
            OR (to_jsonb(NEW) - moving) IS DISTINCT FROM (to_jsonb(OLD) - moving)
            OR (NEW.status = 'ADDED' AND (NEW.reason IS DISTINCT FROM OLD.reason
                                          OR NEW.settled_sheet_id IS NOT DISTINCT FROM OLD.settled_sheet_id)) THEN
            RAISE EXCEPTION 'an added attendance difference only goes to another salary or is settled outside'
                USING ERRCODE = '23514';
        END IF;
    ELSIF OLD.status <> 'PENDING' THEN
        RAISE EXCEPTION 'a settled attendance difference cannot change' USING ERRCODE = '23514';
    END IF;
    SELECT s.month, s.legal_entity_id, s.current_version_id INTO source
    FROM time_sheets s JOIN time_sheet_versions v ON v.tenant_id = s.tenant_id AND v.sheet_id = s.id
    WHERE v.tenant_id = NEW.tenant_id AND v.id = NEW.version_id FOR SHARE OF s;
    -- The decision of an ADDED row was taken while its version was in force; a move keeps that decision.
    IF OLD.status = 'PENDING' AND NEW.status <> 'VOID' AND source.current_version_id IS DISTINCT FROM NEW.version_id THEN
        RAISE EXCEPTION 'a difference is settled only while its version is in force' USING ERRCODE = '23514';
    END IF;
    IF NEW.settled_sheet_id IS NOT NULL THEN
        SELECT month, current_version_id, legal_entity_id INTO sheet FROM time_sheets
        WHERE tenant_id = NEW.tenant_id AND id = NEW.settled_sheet_id FOR SHARE;
        IF NOT FOUND THEN
            RETURN NEW;
        END IF;
        IF sheet.current_version_id IS NOT NULL OR sheet.month <= source.month THEN
            RAISE EXCEPTION 'a difference is added to an open sheet of a later month' USING ERRCODE = '23514';
        END IF;
        IF source.legal_entity_id IS DISTINCT FROM sheet.legal_entity_id THEN
            RAISE EXCEPTION 'a difference is added to a sheet of the same legal entity' USING ERRCODE = '23514';
        END IF;
    END IF;
    RETURN NEW;
END
$fn$;

-- As in 0042, over all sheets that can hold the same day: a day of the month before may stand on a sheet of this one. So the
-- confirmations of a company wait for each other, not only those of one month.
CREATE OR REPLACE FUNCTION time_sheets_one_sheet_a_day() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    PERFORM pg_advisory_xact_lock(hashtextextended('time_sheet_days:' || NEW.tenant_id, 0));
    IF EXISTS (
        SELECT 1 FROM time_sheets other
        JOIN time_sheet_days theirs ON theirs.tenant_id = other.tenant_id AND theirs.version_id = other.current_version_id
        JOIN time_sheet_days mine ON mine.tenant_id = theirs.tenant_id AND mine.version_id = NEW.current_version_id
            AND mine.employee_id = theirs.employee_id AND mine.work_date = theirs.work_date
        WHERE other.tenant_id = NEW.tenant_id AND other.id <> NEW.id
          AND other.month BETWEEN NEW.month - interval '1 month' AND NEW.month + interval '1 month') THEN
        RAISE EXCEPTION 'a day of a person is confirmed on one attendance sheet only' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;

-- As in 0084, and the month before: the sheet of a pay group has days of it, and the one of a legal entity those somebody brings who left
-- such a group.
CREATE OR REPLACE FUNCTION time_sheet_ready_days_check() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
DECLARE
    current_version uuid;
    sheet_month     date;
BEGIN
    IF TG_OP = 'UPDATE' AND OLD.ended_at IS NOT NULL THEN
        RAISE EXCEPTION 'an ended ready mark cannot change' USING ERRCODE = '23514';
    END IF;
    SELECT current_version_id, month INTO current_version, sheet_month FROM time_sheets
    WHERE tenant_id = NEW.tenant_id AND id = NEW.sheet_id FOR SHARE;
    IF current_version IS NOT NULL THEN
        RAISE EXCEPTION 'the attendance sheet is confirmed and cannot change' USING ERRCODE = '23514';
    END IF;
    -- An unknown sheet is left to the foreign key.
    IF sheet_month IS NOT NULL
        AND date_trunc('month', NEW.work_date)::date NOT IN (sheet_month, (sheet_month - interval '1 month')::date) THEN
        RAISE EXCEPTION 'a ready day must be a day of the sheet''s month or the month before' USING ERRCODE = '23514';
    END IF;
    IF TG_OP = 'UPDATE' AND (NEW.tenant_id, NEW.sheet_id, NEW.work_date, NEW.marked_by_membership_id, NEW.marked_at)
        IS DISTINCT FROM (OLD.tenant_id, OLD.sheet_id, OLD.work_date, OLD.marked_by_membership_id, OLD.marked_at) THEN
        RAISE EXCEPTION 'only the end of a ready mark can change' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;

-- (5) ------------------------------------------------------------------------------------------------------------------
-- A group with a cut-off day can pay from the confirmed sheet now: it has one with its own days. Rollback: no such group, then the
-- check of 0154 again.
ALTER TABLE payroll_pay_groups DROP CONSTRAINT payroll_pay_groups_cutoff_source;
