-- 0039 — T-0149 part 1: the monthly attendance sheet, confirmed before payroll (spec ux/15 §18).
--
-- (1) time_sheets             one sheet per legal entity and month. `current_version_id` IS the status: NULL = open,
--                             set = confirmed by that version. One column, so a month never has two current versions.
-- (2) time_sheet_versions     what one confirmation stored: who, when, up to which day, and the policy used.
-- (3) time_sheet_days         the confirmed days of a version, one per employee and day; payroll reads these.
-- (4) time_sheet_decisions    HR's decision on one exception (absence, missing punch, overtime, no pattern, waiver).
-- (5) time_sheet_opinions     the manager's answer on an absence or on overtime. It never blocks HR.
-- (6) time_sheet_exclusions   an employee left out of the sheet, with a reason.
-- (7) time_sheet_differences  a fact that arrived after the confirmation: was, is; settled once.
-- (8) time_sheet_events       history of the sheet: confirmed, reopened, team reviewed. Insert-only.
-- (9) time_punches.note       optional note of a punch entered by hand (spec 15 §6.1).
-- (10) permissions time.sheet.{review,manage,confirm}.
--
-- A confirmed month never changes:
--   * versions, days and events have no UPDATE and no DELETE grant;
--   * a version is written (version, then its days) while it is number `version_count + 1`. Pointing the sheet at it
--     raises `version_count`; from then on the trigger refuses another day in it, also after a reopening;
--   * reopening sets `current_version_id` to NULL; the next confirmation needs a new version.
-- A confirmation is ONE transaction: lock the sheet row (FOR NO KEY UPDATE), insert the version, insert its days,
-- point the sheet at it. The triggers of decisions, opinions, exclusions and differences take the same row FOR SHARE,
-- so none of them passes a running confirmation or reopening.
--
-- The company settings of spec §8 need no table: they are rows of `tenant_settings` (keys, defaults: tenancy crate).
-- Reasons and notes are free text under RLS: never logged, never in a notification.
--
-- Written by claude-db (card T-0149 part 1; 0037 = T-0168 and 0038 = T-0171, numbers given by claude-orch). Additive.

-- time_sheets -----------------------------------------------------------------------------------

CREATE TABLE time_sheets (
    id                  uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id           uuid        NOT NULL REFERENCES tenants (id),
    legal_entity_id     uuid        NOT NULL,
    -- The first day of the calendar month.
    month               date        NOT NULL CHECK (extract(day FROM month) = 1),
    -- NULL = open; otherwise the confirmed version in force.
    current_version_id  uuid,
    -- The number of the last confirmed version; written by the trigger only (no runtime grant).
    version_count       integer     NOT NULL DEFAULT 0 CHECK (version_count >= 0),
    created_at          timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, legal_entity_id, month),
    CONSTRAINT time_sheets_legal_entity_fk FOREIGN KEY (tenant_id, legal_entity_id)
        REFERENCES legal_entities (tenant_id, id)
);
COMMENT ON TABLE time_sheets IS
    'Tenant-owned. Monthly attendance sheet per legal entity; current_version_id NULL = open, set = confirmed (T-0149).';

-- time_sheet_versions ---------------------------------------------------------------------------

CREATE TABLE time_sheet_versions (
    id                          uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                   uuid        NOT NULL REFERENCES tenants (id),
    sheet_id                    uuid        NOT NULL,
    version_no                  integer     NOT NULL CHECK (version_no >= 1),
    -- The last judged day (month end or the closing day); later days of the month become differences.
    closed_through              date        NOT NULL,
    -- A month without any punch, confirmed with no effect on pay.
    without_effect              boolean     NOT NULL DEFAULT false,
    without_effect_reason       text        CHECK (char_length(without_effect_reason) BETWEEN 3 AND 300),
    -- The policy settings in force at the confirmation (setting key, value); differences are priced with it.
    policy                      jsonb       NOT NULL CHECK (jsonb_typeof(policy) = 'object')
                                                     CHECK (octet_length(policy::text) <= 4096),
    confirmed_by_membership_id  uuid        NOT NULL,
    confirmed_at                timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, sheet_id, id),
    UNIQUE (tenant_id, sheet_id, version_no),
    CHECK (without_effect = (without_effect_reason IS NOT NULL)),
    CONSTRAINT time_sheet_versions_sheet_fk FOREIGN KEY (tenant_id, sheet_id) REFERENCES time_sheets (tenant_id, id),
    CONSTRAINT time_sheet_versions_confirmed_by_fk FOREIGN KEY (tenant_id, confirmed_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
COMMENT ON TABLE time_sheet_versions IS
    'Tenant-owned. One confirmation of an attendance sheet: who, when, through which day, which policy; insert-only (T-0149).';

-- The current version is a version of this very sheet.
ALTER TABLE time_sheets
    ADD CONSTRAINT time_sheets_current_version_fk FOREIGN KEY (tenant_id, id, current_version_id)
        REFERENCES time_sheet_versions (tenant_id, sheet_id, id);

-- In every trigger below, a row the caller cannot see (another company, or a wrong id) is left to RLS and to the
-- foreign key: both cases give the same error, so nothing tells that another company's row exists.
CREATE FUNCTION time_sheets_check_version() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
DECLARE
    new_version integer;
BEGIN
    NEW.version_count := OLD.version_count;
    IF NEW.current_version_id IS NULL OR NEW.current_version_id IS NOT DISTINCT FROM OLD.current_version_id THEN
        RETURN NEW;
    END IF;
    IF OLD.current_version_id IS NOT NULL THEN
        RAISE EXCEPTION 'a confirmed attendance sheet must be reopened first' USING ERRCODE = '23514';
    END IF;
    SELECT version_no INTO new_version FROM time_sheet_versions
    WHERE tenant_id = NEW.tenant_id AND sheet_id = NEW.id AND id = NEW.current_version_id;
    IF NOT FOUND THEN
        RETURN NEW;
    END IF;
    IF new_version <> OLD.version_count + 1 THEN
        RAISE EXCEPTION 'an attendance sheet is confirmed again only with a new version' USING ERRCODE = '23514';
    END IF;
    NEW.version_count := new_version;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION time_sheets_check_version() FROM PUBLIC;
CREATE TRIGGER time_sheets_check_version BEFORE UPDATE ON time_sheets
    FOR EACH ROW EXECUTE FUNCTION time_sheets_check_version();

-- A version starts only on an open sheet, as the next number. The row lock makes two confirmations wait.
CREATE FUNCTION time_sheet_versions_check_next() RETURNS trigger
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
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION time_sheet_versions_check_next() FROM PUBLIC;
CREATE TRIGGER time_sheet_versions_check_next BEFORE INSERT ON time_sheet_versions
    FOR EACH ROW EXECUTE FUNCTION time_sheet_versions_check_next();

-- time_sheet_days -------------------------------------------------------------------------------

CREATE TABLE time_sheet_days (
    id                         uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                  uuid        NOT NULL REFERENCES tenants (id),
    version_id                 uuid        NOT NULL,
    employee_id                uuid        NOT NULL,
    work_date                  date        NOT NULL,
    status                     text        NOT NULL CHECK (status IN ('PRESENT', 'ABSENT', 'ON_LEAVE', 'WEEKEND',
                                                                      'HOLIDAY', 'NOT_SCHEDULED')),
    check_in_at                timestamptz,
    check_out_at               timestamptz,
    missing_punch              boolean     NOT NULL DEFAULT false,
    -- An absence HR excused: the day is paid.
    absence_excused            boolean     NOT NULL DEFAULT false,
    -- HR waived the late, early-leave and short minutes of the day: shown, never deducted.
    minutes_waived             boolean     NOT NULL DEFAULT false,
    worked_minutes             integer     NOT NULL DEFAULT 0 CHECK (worked_minutes BETWEEN 0 AND 1440),
    late_minutes               integer     NOT NULL DEFAULT 0 CHECK (late_minutes BETWEEN 0 AND 1440),
    early_leave_minutes        integer     NOT NULL DEFAULT 0 CHECK (early_leave_minutes BETWEEN 0 AND 1440),
    -- Up to a whole week: an hours-per-week pattern is judged on the last day of its week.
    short_minutes              integer     NOT NULL DEFAULT 0 CHECK (short_minutes BETWEEN 0 AND 10080),
    overtime_accepted_minutes  integer     NOT NULL DEFAULT 0 CHECK (overtime_accepted_minutes BETWEEN 0 AND 1440),
    overtime_refused_minutes   integer     NOT NULL DEFAULT 0 CHECK (overtime_refused_minutes BETWEEN 0 AND 1440),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, version_id, employee_id, work_date),
    CHECK (status = 'ABSENT' OR NOT absence_excused),
    -- An absent day carries the absence only, so none of its minutes is deducted a second time.
    CHECK (status <> 'ABSENT' OR late_minutes + early_leave_minutes + short_minutes = 0),
    CONSTRAINT time_sheet_days_version_fk FOREIGN KEY (tenant_id, version_id)
        REFERENCES time_sheet_versions (tenant_id, id),
    CONSTRAINT time_sheet_days_employee_fk FOREIGN KEY (tenant_id, employee_id) REFERENCES employees (tenant_id, id)
);
COMMENT ON TABLE time_sheet_days IS
    'Tenant-owned. The confirmed days of an attendance sheet version, read by payroll; insert-only (T-0149).';

CREATE FUNCTION time_sheet_days_check_version() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
DECLARE
    target record;
BEGIN
    SELECT v.version_no, v.closed_through, s.version_count, s.month INTO target
    FROM time_sheet_versions v JOIN time_sheets s ON s.tenant_id = v.tenant_id AND s.id = v.sheet_id
    WHERE v.tenant_id = NEW.tenant_id AND v.id = NEW.version_id;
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
CREATE TRIGGER time_sheet_days_check_version BEFORE INSERT ON time_sheet_days
    FOR EACH ROW EXECUTE FUNCTION time_sheet_days_check_version();

-- time_sheet_decisions --------------------------------------------------------------------------

CREATE TABLE time_sheet_decisions (
    id                        uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                 uuid        NOT NULL REFERENCES tenants (id),
    sheet_id                  uuid        NOT NULL,
    employee_id               uuid        NOT NULL,
    work_date                 date        NOT NULL,
    -- POLICY = the late, early-leave and short minutes the company policy settles by itself.
    item                      text        NOT NULL CHECK (item IN ('ABSENCE', 'MISSING_PUNCH', 'OVERTIME', 'NO_PATTERN',
                                                                   'POLICY')),
    decision                  text        NOT NULL,
    -- OVERTIME only: the computed minutes; the accepted ones may be fewer.
    computed_minutes          integer     CHECK (computed_minutes BETWEEN 1 AND 1440),
    accepted_minutes          integer     CHECK (accepted_minutes >= 1),
    -- The day as it was when decided (in, out, minutes). If the day changes, the decision no longer counts.
    facts                     jsonb       NOT NULL CHECK (jsonb_typeof(facts) = 'object')
                                                   CHECK (octet_length(facts::text) <= 1024),
    -- Free text, shown to the employee; under RLS, never logged.
    reason                    text        CHECK (char_length(reason) BETWEEN 3 AND 300),
    decided_by_membership_id  uuid        NOT NULL,
    decided_at                timestamptz NOT NULL DEFAULT now(),
    -- Undone, or replaced after the day changed: the row stays as history.
    ended_by_membership_id    uuid,
    ended_at                  timestamptz,
    UNIQUE (tenant_id, id),
    CHECK (CASE item
        WHEN 'ABSENCE'       THEN decision IN ('CONFIRMED', 'EXCUSED')
        WHEN 'MISSING_PUNCH' THEN decision = 'KEPT'
        WHEN 'OVERTIME'      THEN decision IN ('ACCEPTED', 'REFUSED')
        WHEN 'NO_PATTERN'    THEN decision = 'NOT_A_WORK_DAY'
        WHEN 'POLICY'        THEN decision = 'WAIVED'
        ELSE false
    END),
    CHECK ((item = 'OVERTIME') = (computed_minutes IS NOT NULL)),
    CHECK ((decision = 'ACCEPTED') = (accepted_minutes IS NOT NULL)),
    CHECK (accepted_minutes <= computed_minutes),
    CHECK (reason IS NOT NULL OR decision IN ('CONFIRMED', 'KEPT', 'ACCEPTED')),
    -- Accepting only a part needs a reason too.
    CHECK (reason IS NOT NULL OR accepted_minutes IS NULL OR accepted_minutes = computed_minutes),
    CHECK ((ended_at IS NULL) = (ended_by_membership_id IS NULL)),
    CONSTRAINT time_sheet_decisions_sheet_fk FOREIGN KEY (tenant_id, sheet_id) REFERENCES time_sheets (tenant_id, id),
    CONSTRAINT time_sheet_decisions_employee_fk FOREIGN KEY (tenant_id, employee_id)
        REFERENCES employees (tenant_id, id),
    CONSTRAINT time_sheet_decisions_decided_by_fk FOREIGN KEY (tenant_id, decided_by_membership_id)
        REFERENCES user_memberships (tenant_id, id),
    CONSTRAINT time_sheet_decisions_ended_by_fk FOREIGN KEY (tenant_id, ended_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
-- One decision in force per exception.
CREATE UNIQUE INDEX time_sheet_decisions_in_force
    ON time_sheet_decisions (tenant_id, sheet_id, employee_id, work_date, item) WHERE ended_at IS NULL;
COMMENT ON TABLE time_sheet_decisions IS
    'Tenant-owned. HR decisions on the exceptions of an open attendance sheet; ended, never deleted (T-0149).';

-- time_sheet_opinions ---------------------------------------------------------------------------

CREATE TABLE time_sheet_opinions (
    id                      uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id               uuid        NOT NULL REFERENCES tenants (id),
    sheet_id                uuid        NOT NULL,
    employee_id             uuid        NOT NULL,
    work_date               date        NOT NULL,
    item                    text        NOT NULL CHECK (item IN ('ABSENCE', 'OVERTIME')),
    opinion                 text        NOT NULL,
    -- Free text of the manager, under RLS, never logged.
    note                    text        CHECK (char_length(note) BETWEEN 1 AND 300),
    given_by_membership_id  uuid        NOT NULL,
    created_at              timestamptz NOT NULL DEFAULT now(),
    updated_at              timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    -- One answer per exception; the manager changes it in place while the sheet is open.
    UNIQUE (tenant_id, sheet_id, employee_id, work_date, item),
    CHECK (CASE item
        WHEN 'ABSENCE'  THEN opinion IN ('DID_NOT_ATTEND', 'WORKED_OR_EXCUSED')
        WHEN 'OVERTIME' THEN opinion IN ('ASSIGNED', 'NOT_ASSIGNED')
        ELSE false
    END),
    CONSTRAINT time_sheet_opinions_sheet_fk FOREIGN KEY (tenant_id, sheet_id) REFERENCES time_sheets (tenant_id, id),
    CONSTRAINT time_sheet_opinions_employee_fk FOREIGN KEY (tenant_id, employee_id)
        REFERENCES employees (tenant_id, id),
    CONSTRAINT time_sheet_opinions_given_by_fk FOREIGN KEY (tenant_id, given_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
CREATE TRIGGER time_sheet_opinions_updated_at BEFORE UPDATE ON time_sheet_opinions
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE time_sheet_opinions IS
    'Tenant-owned. The manager''s answer on an absence or overtime of an open attendance sheet (T-0149).';

-- time_sheet_exclusions -------------------------------------------------------------------------

CREATE TABLE time_sheet_exclusions (
    id                         uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                  uuid        NOT NULL REFERENCES tenants (id),
    sheet_id                   uuid        NOT NULL,
    employee_id                uuid        NOT NULL,
    reason                     text        NOT NULL CHECK (char_length(reason) BETWEEN 3 AND 300),
    excluded_by_membership_id  uuid        NOT NULL,
    excluded_at                timestamptz NOT NULL DEFAULT now(),
    -- Undone while the sheet is open: the row stays as history.
    ended_by_membership_id     uuid,
    ended_at                   timestamptz,
    UNIQUE (tenant_id, id),
    CHECK ((ended_at IS NULL) = (ended_by_membership_id IS NULL)),
    CONSTRAINT time_sheet_exclusions_sheet_fk FOREIGN KEY (tenant_id, sheet_id) REFERENCES time_sheets (tenant_id, id),
    CONSTRAINT time_sheet_exclusions_employee_fk FOREIGN KEY (tenant_id, employee_id)
        REFERENCES employees (tenant_id, id),
    CONSTRAINT time_sheet_exclusions_excluded_by_fk FOREIGN KEY (tenant_id, excluded_by_membership_id)
        REFERENCES user_memberships (tenant_id, id),
    CONSTRAINT time_sheet_exclusions_ended_by_fk FOREIGN KEY (tenant_id, ended_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
CREATE UNIQUE INDEX time_sheet_exclusions_in_force ON time_sheet_exclusions (tenant_id, sheet_id, employee_id)
    WHERE ended_at IS NULL;
COMMENT ON TABLE time_sheet_exclusions IS
    'Tenant-owned. Employees left out of an attendance sheet, with a reason; ended, never deleted (T-0149).';

-- Decisions, opinions and exclusions change only while the sheet is open. FOR SHARE waits for a running confirmation.
CREATE FUNCTION time_sheet_children_check_open() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
DECLARE
    current_version uuid;
BEGIN
    IF TG_OP = 'UPDATE' AND NEW IS NOT DISTINCT FROM OLD THEN
        RETURN NEW;
    END IF;
    SELECT current_version_id INTO current_version FROM time_sheets
    WHERE tenant_id = NEW.tenant_id AND id = NEW.sheet_id FOR SHARE;
    IF current_version IS NOT NULL THEN
        RAISE EXCEPTION 'the attendance sheet is confirmed and cannot change' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION time_sheet_children_check_open() FROM PUBLIC;
CREATE TRIGGER time_sheet_decisions_check_open BEFORE INSERT OR UPDATE ON time_sheet_decisions
    FOR EACH ROW EXECUTE FUNCTION time_sheet_children_check_open();
CREATE TRIGGER time_sheet_opinions_check_open BEFORE INSERT OR UPDATE ON time_sheet_opinions
    FOR EACH ROW EXECUTE FUNCTION time_sheet_children_check_open();
CREATE TRIGGER time_sheet_exclusions_check_open BEFORE INSERT OR UPDATE ON time_sheet_exclusions
    FOR EACH ROW EXECUTE FUNCTION time_sheet_children_check_open();

-- An undone decision or exclusion never comes back: a new row is written.
CREATE FUNCTION time_sheet_refuse_ended() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    RAISE EXCEPTION 'an undone row of an attendance sheet cannot change' USING ERRCODE = '23514';
END
$fn$;
REVOKE ALL ON FUNCTION time_sheet_refuse_ended() FROM PUBLIC;
CREATE TRIGGER time_sheet_decisions_refuse_ended BEFORE UPDATE ON time_sheet_decisions
    FOR EACH ROW WHEN (OLD.ended_at IS NOT NULL) EXECUTE FUNCTION time_sheet_refuse_ended();
CREATE TRIGGER time_sheet_exclusions_refuse_ended BEFORE UPDATE ON time_sheet_exclusions
    FOR EACH ROW WHEN (OLD.ended_at IS NOT NULL) EXECUTE FUNCTION time_sheet_refuse_ended();

-- time_sheet_differences ------------------------------------------------------------------------

CREATE TABLE time_sheet_differences (
    id                        uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                 uuid        NOT NULL REFERENCES tenants (id),
    -- The confirmed version the day belongs to: it gives the month and the policy.
    version_id                uuid        NOT NULL,
    employee_id               uuid        NOT NULL,
    work_date                 date        NOT NULL,
    -- What caused it: a late fact, a day after the closing day, or a day of an excluded employee.
    cause                     text        NOT NULL CHECK (cause IN ('PUNCH', 'CORRECTION', 'LEAVE', 'HOLIDAY',
                                                                    'AFTER_CLOSE', 'EXCLUSION')),
    -- The day as paid (NULL = paid with no effect from attendance) and as it is now: codes, times, minutes only.
    day_before                jsonb       CHECK (jsonb_typeof(day_before) = 'object')
                                          CHECK (octet_length(day_before::text) <= 1024),
    day_after                 jsonb       NOT NULL CHECK (jsonb_typeof(day_after) = 'object')
                                                   CHECK (octet_length(day_after::text) <= 1024),
    -- ADDED = goes into the sheet `settled_sheet_id`. VOID = the day went back to what was paid, or its sheet was
    -- reopened.
    status                    text        NOT NULL DEFAULT 'PENDING'
                                          CHECK (status IN ('PENDING', 'ADDED', 'IGNORED', 'SETTLED_OUTSIDE', 'VOID')),
    settled_sheet_id          uuid,
    reason                    text        CHECK (char_length(reason) BETWEEN 3 AND 300),
    -- NULL on a VOID row: the system closed it.
    decided_by_membership_id  uuid,
    decided_at                timestamptz,
    created_at                timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CHECK ((status = 'PENDING') = (decided_at IS NULL)),
    CHECK ((status = 'ADDED') = (settled_sheet_id IS NOT NULL)),
    CHECK ((status IN ('PENDING', 'VOID')) = (decided_by_membership_id IS NULL)),
    CHECK (reason IS NOT NULL OR status NOT IN ('IGNORED', 'SETTLED_OUTSIDE')),
    CONSTRAINT time_sheet_differences_version_fk FOREIGN KEY (tenant_id, version_id)
        REFERENCES time_sheet_versions (tenant_id, id),
    CONSTRAINT time_sheet_differences_employee_fk FOREIGN KEY (tenant_id, employee_id)
        REFERENCES employees (tenant_id, id),
    CONSTRAINT time_sheet_differences_settled_sheet_fk FOREIGN KEY (tenant_id, settled_sheet_id)
        REFERENCES time_sheets (tenant_id, id),
    CONSTRAINT time_sheet_differences_decided_by_fk FOREIGN KEY (tenant_id, decided_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
-- One open difference per day: another late fact about the same day updates its `day_after`.
CREATE UNIQUE INDEX time_sheet_differences_pending ON time_sheet_differences (tenant_id, employee_id, work_date)
    WHERE status = 'PENDING';
CREATE INDEX time_sheet_differences_version ON time_sheet_differences (tenant_id, version_id);
CREATE INDEX time_sheet_differences_settled ON time_sheet_differences (tenant_id, settled_sheet_id)
    WHERE settled_sheet_id IS NOT NULL;
COMMENT ON TABLE time_sheet_differences IS
    'Tenant-owned. A day that changed after its attendance sheet was confirmed (was, is), settled once (T-0149).';

-- A difference starts against the version in force and is settled once; ADDED needs an open sheet of a later month.
CREATE FUNCTION time_sheet_differences_check() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
DECLARE
    sheet record;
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
    IF NEW.settled_sheet_id IS NOT NULL THEN
        SELECT month, current_version_id INTO sheet FROM time_sheets
        WHERE tenant_id = NEW.tenant_id AND id = NEW.settled_sheet_id FOR SHARE;
        IF NOT FOUND THEN
            RETURN NEW;
        END IF;
        IF sheet.current_version_id IS NOT NULL OR sheet.month <= NEW.work_date THEN
            RAISE EXCEPTION 'a difference is added to an open sheet of a later month' USING ERRCODE = '23514';
        END IF;
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION time_sheet_differences_check() FROM PUBLIC;
CREATE TRIGGER time_sheet_differences_check BEFORE INSERT OR UPDATE ON time_sheet_differences
    FOR EACH ROW EXECUTE FUNCTION time_sheet_differences_check();

-- time_sheet_events -----------------------------------------------------------------------------

CREATE TABLE time_sheet_events (
    id                   uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id            uuid        NOT NULL REFERENCES tenants (id),
    sheet_id             uuid        NOT NULL,
    -- TEAM_REVIEWED = the actor (a manager) finished reviewing the team.
    kind                 text        NOT NULL CHECK (kind IN ('CONFIRMED', 'REOPENED', 'TEAM_REVIEWED')),
    version_id           uuid,
    -- Why it was reopened: under RLS, never logged.
    reason               text        CHECK (char_length(reason) BETWEEN 10 AND 300),
    actor_membership_id  uuid        NOT NULL,
    at                   timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CHECK ((kind = 'TEAM_REVIEWED') = (version_id IS NULL)),
    CHECK ((kind = 'REOPENED') = (reason IS NOT NULL)),
    CONSTRAINT time_sheet_events_sheet_fk FOREIGN KEY (tenant_id, sheet_id) REFERENCES time_sheets (tenant_id, id),
    CONSTRAINT time_sheet_events_version_fk FOREIGN KEY (tenant_id, sheet_id, version_id)
        REFERENCES time_sheet_versions (tenant_id, sheet_id, id),
    CONSTRAINT time_sheet_events_actor_fk FOREIGN KEY (tenant_id, actor_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
CREATE INDEX time_sheet_events_sheet ON time_sheet_events (tenant_id, sheet_id, at);
COMMENT ON TABLE time_sheet_events IS
    'Tenant-owned. History of an attendance sheet: confirmed, reopened, team reviewed; insert-only (T-0149).';

-- time_punches ----------------------------------------------------------------------------------

-- Why HR entered a punch by hand: under RLS, never logged.
ALTER TABLE time_punches ADD COLUMN note text CHECK (char_length(note) BETWEEN 3 AND 300);
GRANT INSERT (note) ON time_punches TO app_user, app_worker;

-- RLS -------------------------------------------------------------------------------------------

ALTER TABLE time_sheets ENABLE ROW LEVEL SECURITY;
ALTER TABLE time_sheets FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON time_sheets
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE time_sheet_versions ENABLE ROW LEVEL SECURITY;
ALTER TABLE time_sheet_versions FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON time_sheet_versions
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE time_sheet_days ENABLE ROW LEVEL SECURITY;
ALTER TABLE time_sheet_days FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON time_sheet_days
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE time_sheet_decisions ENABLE ROW LEVEL SECURITY;
ALTER TABLE time_sheet_decisions FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON time_sheet_decisions
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE time_sheet_opinions ENABLE ROW LEVEL SECURITY;
ALTER TABLE time_sheet_opinions FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON time_sheet_opinions
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE time_sheet_exclusions ENABLE ROW LEVEL SECURITY;
ALTER TABLE time_sheet_exclusions FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON time_sheet_exclusions
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE time_sheet_differences ENABLE ROW LEVEL SECURITY;
ALTER TABLE time_sheet_differences FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON time_sheet_differences
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE time_sheet_events ENABLE ROW LEVEL SECURITY;
ALTER TABLE time_sheet_events FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON time_sheet_events
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- Grants ----------------------------------------------------------------------------------------
-- Nothing is deleted. Versions, days and events are insert-only. The worker has the same rights: it applies approved
-- corrections, and a late fact writes its difference in the same transaction.

GRANT SELECT ON time_sheets, time_sheet_versions, time_sheet_days, time_sheet_decisions, time_sheet_opinions,
    time_sheet_exclusions, time_sheet_differences, time_sheet_events TO app_user, app_worker;

GRANT INSERT (tenant_id, legal_entity_id, month) ON time_sheets TO app_user, app_worker;
GRANT UPDATE (current_version_id) ON time_sheets TO app_user, app_worker;

GRANT INSERT (tenant_id, sheet_id, version_no, closed_through, without_effect, without_effect_reason, policy,
              confirmed_by_membership_id)
    ON time_sheet_versions TO app_user, app_worker;

GRANT INSERT (tenant_id, version_id, employee_id, work_date, status, check_in_at, check_out_at, missing_punch,
              absence_excused, minutes_waived, worked_minutes, late_minutes, early_leave_minutes, short_minutes,
              overtime_accepted_minutes, overtime_refused_minutes)
    ON time_sheet_days TO app_user, app_worker;

GRANT INSERT (tenant_id, sheet_id, employee_id, work_date, item, decision, computed_minutes, accepted_minutes, facts,
              reason, decided_by_membership_id)
    ON time_sheet_decisions TO app_user, app_worker;
GRANT UPDATE (ended_by_membership_id, ended_at) ON time_sheet_decisions TO app_user, app_worker;

GRANT INSERT (tenant_id, sheet_id, employee_id, work_date, item, opinion, note, given_by_membership_id)
    ON time_sheet_opinions TO app_user, app_worker;
GRANT UPDATE (opinion, note, given_by_membership_id) ON time_sheet_opinions TO app_user, app_worker;

GRANT INSERT (tenant_id, sheet_id, employee_id, reason, excluded_by_membership_id)
    ON time_sheet_exclusions TO app_user, app_worker;
GRANT UPDATE (ended_by_membership_id, ended_at) ON time_sheet_exclusions TO app_user, app_worker;

GRANT INSERT (tenant_id, version_id, employee_id, work_date, cause, day_before, day_after)
    ON time_sheet_differences TO app_user, app_worker;
GRANT UPDATE (cause, day_after, status, settled_sheet_id, reason, decided_by_membership_id, decided_at)
    ON time_sheet_differences TO app_user, app_worker;

GRANT INSERT (tenant_id, sheet_id, kind, version_id, reason, actor_membership_id)
    ON time_sheet_events TO app_user, app_worker;

-- Permission catalog (global, no runtime grant) -------------------------------------------------

INSERT INTO permissions (code, module, description)
VALUES ('time.sheet.review', 'time', 'Give an opinion on the monthly attendance sheet for people in scope'),
       ('time.sheet.manage', 'time', 'Decide exceptions and differences of the monthly attendance sheet for people in scope'),
       ('time.sheet.confirm', 'time', 'Confirm and reopen the monthly attendance sheet')
ON CONFLICT (code) DO NOTHING;
