-- 0084_attendance_ready_days.sql — "ready for payroll" marks of the daily attendance board (T-0256 S1).
--
-- (1) time_sheet_ready_days   HR marked one day of an open monthly attendance sheet as reviewed.
--
-- A mark is ended, never deleted (the row stays as history); a new mark is a new row. At most one mark in force per
-- sheet and day. A mark changes only while the sheet is open: the trigger takes the sheet row FOR SHARE (it waits for a
-- running confirmation, like decisions, opinions and exclusions of 0039) and refuses a confirmed sheet; it also refuses
-- a day outside the sheet's month. An ended mark never changes again.
-- The application decides whether a marked day is READY (marked and no open row): nothing here depends on it.
--
-- Written by claude-backend (card T-0256 S1; 0084 given by claude-orch, merges after 0083 = T-0116 leave hardening).
-- Additive: a new table, no data written, no new permission (marking needs time.sheet.manage).

CREATE TABLE time_sheet_ready_days (
    id                       uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                uuid        NOT NULL REFERENCES tenants (id),
    sheet_id                 uuid        NOT NULL,
    work_date                date        NOT NULL,
    marked_by_membership_id  uuid        NOT NULL,
    marked_at                timestamptz NOT NULL DEFAULT now(),
    -- Cleared while the sheet is open: the row stays as history.
    ended_by_membership_id   uuid,
    ended_at                 timestamptz,
    UNIQUE (tenant_id, id),
    CHECK ((ended_at IS NULL) = (ended_by_membership_id IS NULL)),
    CONSTRAINT time_sheet_ready_days_sheet_fk FOREIGN KEY (tenant_id, sheet_id) REFERENCES time_sheets (tenant_id, id),
    CONSTRAINT time_sheet_ready_days_marked_by_fk FOREIGN KEY (tenant_id, marked_by_membership_id)
        REFERENCES user_memberships (tenant_id, id),
    CONSTRAINT time_sheet_ready_days_ended_by_fk FOREIGN KEY (tenant_id, ended_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
CREATE UNIQUE INDEX time_sheet_ready_days_in_force ON time_sheet_ready_days (tenant_id, sheet_id, work_date)
    WHERE ended_at IS NULL;
COMMENT ON TABLE time_sheet_ready_days IS
    'Tenant-owned. Days of an attendance sheet HR marked as ready for payroll; ended, never deleted (T-0256).';

-- A mark changes only while the sheet is open, and only on a day of the sheet's month.
CREATE FUNCTION time_sheet_ready_days_check() RETURNS trigger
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
    IF sheet_month IS NOT NULL AND date_trunc('month', NEW.work_date)::date <> sheet_month THEN
        RAISE EXCEPTION 'a ready day must be a day of the sheet''s month' USING ERRCODE = '23514';
    END IF;
    IF TG_OP = 'UPDATE' AND (NEW.tenant_id, NEW.sheet_id, NEW.work_date, NEW.marked_by_membership_id, NEW.marked_at)
        IS DISTINCT FROM (OLD.tenant_id, OLD.sheet_id, OLD.work_date, OLD.marked_by_membership_id, OLD.marked_at) THEN
        RAISE EXCEPTION 'only the end of a ready mark can change' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION time_sheet_ready_days_check() FROM PUBLIC;
CREATE TRIGGER time_sheet_ready_days_check BEFORE INSERT OR UPDATE ON time_sheet_ready_days
    FOR EACH ROW EXECUTE FUNCTION time_sheet_ready_days_check();

ALTER TABLE time_sheet_ready_days ENABLE ROW LEVEL SECURITY;
ALTER TABLE time_sheet_ready_days FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON time_sheet_ready_days
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- Nothing is deleted. The worker has the same rights as the API (the isolation suite probes both roles).
GRANT SELECT ON time_sheet_ready_days TO app_user, app_worker;
GRANT INSERT (tenant_id, sheet_id, work_date, marked_by_membership_id) ON time_sheet_ready_days TO app_user, app_worker;
GRANT UPDATE (ended_by_membership_id, ended_at) ON time_sheet_ready_days TO app_user, app_worker;
