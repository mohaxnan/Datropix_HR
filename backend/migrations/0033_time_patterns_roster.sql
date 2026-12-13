-- T-0144 · Shifts & roster (spec ux/07 §9.2): work patterns (multi-period FIXED, OPEN hours-only), tolerances and
-- punch windows, overtime counting, Ramadan times, pattern versions (edits apply from a date, past days keep the old
-- version), standing / temporary / rest-day assignments drafted then published, and per-employee special cases.
-- 0033 reserved by claude-orch (0030 = T-0142, 0031 = T-0145, 0032 = T-0140). Written by claude-backend; claude-db sign-off.
--
-- EXPAND ONLY, no behaviour change on upgrade: every existing shift keeps the T-0120 arithmetic (late and early-leave
-- grace = the old grace_minutes, punch window 4 h before the start to 8 h after the end, no check-in cut-off), every
-- existing assignment becomes STANDING + PUBLISHED. Guard: attendance/tests/roster_db.rs (backfill test).
--
-- Backfill across every tenant: FORCE ROW LEVEL SECURITY applies to the owner too, so the backfill statements would
-- see no row. FORCE is lifted on the two tables for this migration's transaction only and restored at the end of
-- this file (same transaction: on any error everything rolls back with FORCE still on). Migrations never set
-- app.tenant_id (static scan I-SQL-6). The catalog test checks ENABLE + FORCE on every tenant table afterwards.
ALTER TABLE time_shifts NO FORCE ROW LEVEL SECURITY;
ALTER TABLE time_shift_assignments NO FORCE ROW LEVEL SECURITY;

-- time_shifts: pattern settings ---------------------------------------------------------------------------------

ALTER TABLE time_shifts
    ADD COLUMN kind text NOT NULL DEFAULT 'FIXED' CHECK (kind IN ('FIXED', 'OPEN')),
    ADD COLUMN color smallint NOT NULL DEFAULT 1 CHECK (color BETWEEN 1 AND 8),
    ADD COLUMN note text CHECK (char_length(note) <= 300),
    -- Custom times of one temporary assignment, or a frozen version: never listed as a pattern.
    ADD COLUMN is_adhoc boolean NOT NULL DEFAULT false,
    -- Filled from grace_minutes when an insert leaves them out (trigger below): the T-0120 rule.
    ADD COLUMN late_grace_minutes integer CHECK (late_grace_minutes BETWEEN 0 AND 240),
    ADD COLUMN early_leave_grace_minutes integer CHECK (early_leave_grace_minutes BETWEEN 0 AND 240),
    ADD COLUMN late_counts_from text NOT NULL DEFAULT 'PERIOD_START'
        CHECK (late_counts_from IN ('PERIOD_START', 'AFTER_GRACE')),
    -- Column defaults = the T-0120 window (4 h before, 8 h after, no cut-off); the API writes the spec
    -- defaults (60 / 240 / 240) explicitly for new patterns.
    ADD COLUMN check_in_opens_before integer NOT NULL DEFAULT 240 CHECK (check_in_opens_before BETWEEN 0 AND 720),
    -- NULL = no cut-off (the T-0120 rule).
    ADD COLUMN check_in_closes_after integer CHECK (check_in_closes_after BETWEEN 0 AND 720),
    ADD COLUMN check_out_closes_after integer NOT NULL DEFAULT 480 CHECK (check_out_closes_after BETWEEN 0 AND 720),
    ADD COLUMN missing_out_rule text NOT NULL DEFAULT 'INCOMPLETE' CHECK (missing_out_rule IN ('INCOMPLETE', 'UNTIL_END')),
    ADD COLUMN open_mode text CHECK (open_mode IN ('DAILY', 'WEEKLY')),
    ADD COLUMN open_required_minutes integer CHECK (open_required_minutes BETWEEN 1 AND 3600),
    ADD COLUMN open_earliest time,
    ADD COLUMN open_latest time,
    ADD COLUMN ot_mode text NOT NULL DEFAULT 'AFTER_END' CHECK (ot_mode IN ('NONE', 'AFTER_END', 'AFTER_TARGET')),
    ADD COLUMN ot_min_minutes integer NOT NULL DEFAULT 30 CHECK (ot_min_minutes BETWEEN 0 AND 240),
    ADD COLUMN ot_needs_assignment boolean NOT NULL DEFAULT true,
    ADD COLUMN daily_cap_minutes integer NOT NULL DEFAULT 600 CHECK (daily_cap_minutes BETWEEN 60 AND 600),
    ADD COLUMN has_ramadan_times boolean NOT NULL DEFAULT false,
    -- Versions: an edit from date D copies the old pattern into a frozen row (version_of = the pattern,
    -- version_until = D - 1) and sets applies_from = D on the live row.
    ADD COLUMN version_of uuid,
    ADD COLUMN version_until date,
    ADD COLUMN applies_from date,
    -- Deactivated from this date on (days before it keep the pattern); NULL with active = false = the T-0120
    -- meaning (ignored on every day).
    ADD COLUMN deactivated_on date,
    -- Company default history: the live default applies from default_from (NULL = always); a former default
    -- applies up to default_until.
    ADD COLUMN default_from date,
    ADD COLUMN default_until date;

ALTER TABLE time_shifts
    -- Two checks, no nested AND (pg_dump deparse, restore-drill fingerprint).
    ADD CONSTRAINT time_shifts_open_mode CHECK ((kind = 'OPEN') = (open_mode IS NOT NULL)),
    ADD CONSTRAINT time_shifts_open_required CHECK ((open_mode IS NULL) = (open_required_minutes IS NULL)),
    ADD CONSTRAINT time_shifts_version_pair CHECK ((version_of IS NULL) = (version_until IS NULL)),
    ADD CONSTRAINT time_shifts_version_adhoc CHECK (version_of IS NULL OR is_adhoc),
    ADD CONSTRAINT time_shifts_adhoc_not_default CHECK (NOT (is_adhoc AND is_default));

-- Backfill: the T-0120 rule exactly (one grace for both sides, 4 h / 8 h window, no cut-off — the column
-- defaults above).
UPDATE time_shifts SET late_grace_minutes = grace_minutes, early_leave_grace_minutes = grace_minutes;
ALTER TABLE time_shifts ALTER COLUMN late_grace_minutes SET NOT NULL;
ALTER TABLE time_shifts ALTER COLUMN early_leave_grace_minutes SET NOT NULL;

-- An insert that leaves the two graces out (seeds, fixtures written before T-0144) gets grace_minutes for
-- both, as in T-0120. Runs before the NOT NULL check.
CREATE FUNCTION time_shifts_default_graces() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    NEW.late_grace_minutes := COALESCE(NEW.late_grace_minutes, NEW.grace_minutes);
    NEW.early_leave_grace_minutes := COALESCE(NEW.early_leave_grace_minutes, NEW.grace_minutes);
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION time_shifts_default_graces() FROM PUBLIC;
CREATE TRIGGER time_shifts_default_graces BEFORE INSERT ON time_shifts
    FOR EACH ROW EXECUTE FUNCTION time_shifts_default_graces();

CREATE INDEX time_shifts_versions ON time_shifts (tenant_id, version_of, version_until) WHERE version_of IS NOT NULL;

-- time_shift_periods ----------------------------------------------------------------------------------------------

CREATE TABLE time_shift_periods (
    id                    uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id             uuid        NOT NULL REFERENCES tenants (id),
    shift_id              uuid        NOT NULL,
    -- ISO weekday 1 = Monday … 7 = Sunday.
    weekday               smallint    NOT NULL CHECK (weekday BETWEEN 1 AND 7),
    seq                   smallint    NOT NULL CHECK (seq BETWEEN 1 AND 3),
    -- Local Saudi time; end_time <= start_time = the period ends the next day.
    start_time            time        NOT NULL,
    end_time              time        NOT NULL,
    ends_next_day         boolean     NOT NULL,
    unpaid_break_minutes  integer     NOT NULL DEFAULT 0 CHECK (unpaid_break_minutes BETWEEN 0 AND 180),
    -- The Ramadan grid of the pattern (used for employees with ramadan_reduced inside the Ramadan dates).
    ramadan               boolean     NOT NULL DEFAULT false,
    created_at            timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, shift_id, ramadan, weekday, seq),
    CHECK (start_time <> end_time),
    CHECK (ends_next_day = (end_time <= start_time)),
    CONSTRAINT time_shift_periods_shift_fk FOREIGN KEY (tenant_id, shift_id) REFERENCES time_shifts (tenant_id, id)
);
COMMENT ON TABLE time_shift_periods IS 'Tenant-owned. Work periods of a FIXED pattern per weekday, up to 3 (T-0144).';

-- Backfill one period per work day from today's single window.
INSERT INTO time_shift_periods (tenant_id, shift_id, weekday, seq, start_time, end_time, ends_next_day)
SELECT s.tenant_id, s.id, d.day, 1, s.start_time, s.end_time, s.end_time <= s.start_time
  FROM time_shifts s CROSS JOIN LATERAL unnest(s.work_days) AS d(day);

-- time_shift_assignments: kind, draft → publish ---------------------------------------------------------------------

ALTER TABLE time_shift_assignments ALTER COLUMN shift_id DROP NOT NULL;
ALTER TABLE time_shift_assignments
    ADD COLUMN kind text NOT NULL DEFAULT 'STANDING' CHECK (kind IN ('STANDING', 'TEMPORARY')),
    ADD COLUMN status text NOT NULL DEFAULT 'PUBLISHED' CHECK (status IN ('DRAFT', 'PUBLISHED')),
    -- TEMPORARY: the ISO weekdays it applies on (NULL = every day).
    ADD COLUMN weekdays smallint[] CHECK (weekdays <@ ARRAY[1, 2, 3, 4, 5, 6, 7]::smallint[]),
    ADD COLUMN note text CHECK (char_length(note) <= 200),
    -- TEMPORARY only: the dates are rest days (no pattern).
    ADD COLUMN rest_day boolean NOT NULL DEFAULT false,
    ADD COLUMN drafted_by_membership_id uuid,
    ADD COLUMN published_by_membership_id uuid,
    ADD COLUMN published_at timestamptz DEFAULT now(),
    ADD COLUMN publish_batch_id uuid,
    ADD COLUMN change_reason text CHECK (char_length(change_reason) BETWEEN 1 AND 300);

UPDATE time_shift_assignments SET published_at = created_at;

ALTER TABLE time_shift_assignments
    ADD CONSTRAINT time_shift_assignments_temporary_to CHECK (kind = 'STANDING' OR effective_to IS NOT NULL),
    ADD CONSTRAINT time_shift_assignments_unit_standing CHECK (org_unit_id IS NULL OR kind = 'STANDING'),
    ADD CONSTRAINT time_shift_assignments_rest_day CHECK (rest_day = (shift_id IS NULL)),
    ADD CONSTRAINT time_shift_assignments_rest_temporary CHECK (NOT rest_day OR kind = 'TEMPORARY'),
    ADD CONSTRAINT time_shift_assignments_published CHECK ((status = 'PUBLISHED') = (published_at IS NOT NULL));
CREATE INDEX time_shift_assignments_drafts ON time_shift_assignments (tenant_id, effective_from) WHERE status = 'DRAFT';

-- time_employee_rules ---------------------------------------------------------------------------------------------

CREATE TABLE time_employee_rules (
    id               uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id        uuid        NOT NULL REFERENCES tenants (id),
    employee_id      uuid        NOT NULL,
    -- Days are not judged (R-WH-10 senior managers etc.).
    punch_exempt     boolean     NOT NULL,
    -- The pattern's Ramadan times apply inside the company's Ramadan dates (R-WH-02; no religion field).
    ramadan_reduced  boolean     NOT NULL,
    effective_from   date        NOT NULL,
    effective_to     date,
    reason_code      text        NOT NULL CHECK (reason_code IN ('SENIOR', 'FIELD', 'ARRANGEMENT', 'OTHER')),
    -- Free text by HR: stays under RLS, never logged.
    reason_text      text        CHECK (char_length(reason_text) <= 200),
    created_at       timestamptz NOT NULL DEFAULT now(),
    updated_at       timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CHECK (punch_exempt OR ramadan_reduced),
    CHECK (effective_to IS NULL OR effective_to >= effective_from),
    CONSTRAINT time_employee_rules_employee_fk FOREIGN KEY (tenant_id, employee_id) REFERENCES employees (tenant_id, id)
);
CREATE INDEX time_employee_rules_employee ON time_employee_rules (tenant_id, employee_id, effective_from);
CREATE TRIGGER time_employee_rules_updated_at BEFORE UPDATE ON time_employee_rules
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE time_employee_rules IS 'Tenant-owned. Special cases: exempt from punching, Ramadan reduced hours (T-0144).';

-- RLS -------------------------------------------------------------------------------------------------------------

ALTER TABLE time_shift_periods ENABLE ROW LEVEL SECURITY;
ALTER TABLE time_shift_periods FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON time_shift_periods
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE time_employee_rules ENABLE ROW LEVEL SECURITY;
ALTER TABLE time_employee_rules FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON time_employee_rules
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- Grants ----------------------------------------------------------------------------------------------------------
-- Pattern periods are replaced on an edit (the old ones move to the frozen version first). Assignments: drafts may be
-- deleted; publish / unpublish change only the status columns. Special cases may be edited and deleted.

GRANT INSERT (kind, color, note, is_adhoc, late_grace_minutes, early_leave_grace_minutes, late_counts_from,
              check_in_opens_before, check_in_closes_after, check_out_closes_after, missing_out_rule, open_mode,
              open_required_minutes, open_earliest, open_latest, ot_mode, ot_min_minutes, ot_needs_assignment,
              daily_cap_minutes, has_ramadan_times, version_of, version_until, applies_from, deactivated_on,
              default_from, default_until)
    ON time_shifts TO app_user, app_worker;
GRANT UPDATE (color, note, late_grace_minutes, early_leave_grace_minutes, late_counts_from, check_in_opens_before,
              check_in_closes_after, check_out_closes_after, missing_out_rule, open_mode, open_required_minutes,
              open_earliest, open_latest, ot_mode, ot_min_minutes, ot_needs_assignment, daily_cap_minutes,
              has_ramadan_times, applies_from, deactivated_on, default_from, default_until)
    ON time_shifts TO app_user, app_worker;

GRANT SELECT, DELETE ON time_shift_periods TO app_user, app_worker;
GRANT INSERT (tenant_id, shift_id, weekday, seq, start_time, end_time, ends_next_day, unpaid_break_minutes, ramadan)
    ON time_shift_periods TO app_user, app_worker;

GRANT INSERT (kind, status, weekdays, note, rest_day, drafted_by_membership_id, published_by_membership_id,
              published_at, publish_batch_id, change_reason)
    ON time_shift_assignments TO app_user, app_worker;
GRANT UPDATE (status, published_by_membership_id, published_at, publish_batch_id)
    ON time_shift_assignments TO app_user, app_worker;

GRANT SELECT, DELETE ON time_employee_rules TO app_user, app_worker;
GRANT INSERT (tenant_id, employee_id, punch_exempt, ramadan_reduced, effective_from, effective_to, reason_code,
              reason_text)
    ON time_employee_rules TO app_user, app_worker;
GRANT UPDATE (punch_exempt, ramadan_reduced, effective_from, effective_to, reason_code, reason_text)
    ON time_employee_rules TO app_user, app_worker;

-- Permission catalog (global, no runtime grant): the new codes the attendance crate checks.
INSERT INTO permissions (code, module, description)
VALUES ('time.roster.read', 'time', 'View the roster of people in scope'),
       ('time.roster.assign', 'time', 'Change the roster of people in scope as a draft'),
       ('time.roster.publish', 'time', 'Publish and unpublish the roster of people in scope'),
       ('time.roster.change_past', 'time', 'Change the schedule of past days of people in scope'),
       ('time.exemption.manage', 'time', 'Manage punch exemptions and Ramadan reduced hours of people in scope')
ON CONFLICT (code) DO NOTHING;

-- Restore FORCE (lifted at the top of this file for the cross-tenant backfill).
ALTER TABLE time_shifts FORCE ROW LEVEL SECURITY;
ALTER TABLE time_shift_assignments FORCE ROW LEVEL SECURITY;
