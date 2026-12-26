-- 0093 — T-0254 S4: public holidays as date ranges with a scope.
--
-- A holiday was one date. It becomes a range that HR can edit, that applies to the whole company or to chosen
-- work locations, areas or org units (departments), and that may be only PROPOSED (the seeded Saudi holidays: they
-- apply once HR confirms the dates).
--
-- leave_holidays:
--   holiday_date        unchanged: the FIRST day of the range (kept under its name: every reader and writer of the
--                       release before, and raw test fixtures, still name it).
--   end_date            the last day (inclusive), at most 60 days after the first. A row written without it (the code
--                       of the release before) gets its first day: trigger `leave_holidays_end_date`.
--   description         free text up to 500 characters, optional.
--   status              PROPOSED (shown, never applied) or CONFIRMED (applied). Default CONFIRMED: what the release
--                       before writes, and every existing row, is in force today.
--   applies_to          COMPANY (everybody) or CHOSEN (only the people of the chosen places; CHECK: COMPANY exactly
--                       when no place is chosen).
--   work_location_ids, area_ids, org_unit_ids
--                       the chosen places, at most 200 each, no NULL. Ids of this company's rows, checked by the api
--                       on write; no FK (an array). A place deleted later matches nobody: the holiday never widens
--                       to the whole company by itself.
--   extends_probation   stored only (T-0254 S3 and T-0211 read it).
--   updated_at          set by `set_updated_at()` on every change.
--
-- Old rows: every existing row is a one-day range (end_date = holiday_date), CONFIRMED, for the whole company: what
-- it meant before. Consecutive days are NOT merged into one range, so the release before (which reads holiday_date
-- only) reads exactly the same days while it still runs, and no id disappears. HR may join them by editing.
--
-- The unique key moves from (tenant_id, holiday_date) to (tenant_id, code, holiday_date): two holidays may share a day
-- (one for the company, one for a location); the seed stays safe for concurrent first uses (ON CONFLICT DO NOTHING).
--
-- leave_requests: UPDATE (days, counted_dates, pay_breakdown) for the api: an edited holiday counts the PENDING
-- requests it touches again (T-0254 S4). The row checks (days range, counted_dates_check of 0091) hold on update too.
--
-- Backfill across every tenant as in 0033 / 0037: FORCE ROW LEVEL SECURITY applies to the owner too, so the UPDATE
-- would see no row. FORCE is lifted for this file's transaction only and restored right after (on any error
-- everything rolls back with FORCE still on). Migrations never set app.tenant_id (static scan I-SQL-6). No new table:
-- RLS ENABLE + FORCE and the tenant_isolation policy of 0017 stay as they are.
--
-- Works with the code of the release before it (expand only): it inserts (tenant_id, holiday_date, code, name_ar,
-- name_en), which the defaults and the trigger complete; it reads holiday_date, deletes by id.
-- Written by claude-backend (card T-0254 S4; 0093 reserved by claude-orch: 0092 is T-0173 S1, PR #727);
-- claude-db sign-off pending.

ALTER TABLE leave_holidays NO FORCE ROW LEVEL SECURITY;

ALTER TABLE leave_holidays
    ADD COLUMN end_date          date,
    ADD COLUMN description       text        CHECK (char_length(description) BETWEEN 1 AND 500),
    ADD COLUMN status            text        NOT NULL DEFAULT 'CONFIRMED' CHECK (status IN ('PROPOSED', 'CONFIRMED')),
    ADD COLUMN applies_to        text        NOT NULL DEFAULT 'COMPANY' CHECK (applies_to IN ('COMPANY', 'CHOSEN')),
    ADD COLUMN work_location_ids uuid[]      NOT NULL DEFAULT '{}'::uuid[],
    ADD COLUMN area_ids          uuid[]      NOT NULL DEFAULT '{}'::uuid[],
    ADD COLUMN org_unit_ids      uuid[]      NOT NULL DEFAULT '{}'::uuid[],
    ADD COLUMN extends_probation boolean     NOT NULL DEFAULT false,
    ADD COLUMN updated_at        timestamptz NOT NULL DEFAULT now();

UPDATE leave_holidays SET end_date = holiday_date WHERE end_date IS NULL;

ALTER TABLE leave_holidays FORCE ROW LEVEL SECURITY;

-- The release before (and every fixture) writes no end_date: the range is that one day.
CREATE FUNCTION leave_holidays_end_date() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    NEW.end_date := coalesce(NEW.end_date, NEW.holiday_date);
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION leave_holidays_end_date() FROM PUBLIC;
CREATE TRIGGER leave_holidays_end_date BEFORE INSERT OR UPDATE ON leave_holidays
    FOR EACH ROW EXECUTE FUNCTION leave_holidays_end_date();
CREATE TRIGGER leave_holidays_updated_at BEFORE UPDATE ON leave_holidays
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();

ALTER TABLE leave_holidays
    ALTER COLUMN end_date SET NOT NULL,
    ADD CONSTRAINT leave_holidays_range_check
        CHECK (end_date >= holiday_date AND end_date - holiday_date < 60),
    ADD CONSTRAINT leave_holidays_places_check
        CHECK (cardinality(work_location_ids) <= 200 AND array_position(work_location_ids, NULL) IS NULL
               AND cardinality(area_ids) <= 200 AND array_position(area_ids, NULL) IS NULL
               AND cardinality(org_unit_ids) <= 200 AND array_position(org_unit_ids, NULL) IS NULL),
    ADD CONSTRAINT leave_holidays_scope_check
        CHECK ((applies_to = 'COMPANY')
               = (cardinality(work_location_ids) + cardinality(area_ids) + cardinality(org_unit_ids) = 0)),
    DROP CONSTRAINT leave_holidays_tenant_id_holiday_date_key,
    ADD CONSTRAINT leave_holidays_tenant_id_code_holiday_date_key UNIQUE (tenant_id, code, holiday_date);

-- The readers ask "which ranges overlap these dates".
CREATE INDEX leave_holidays_range ON leave_holidays (tenant_id, holiday_date, end_date);

COMMENT ON TABLE leave_holidays IS
    'Tenant-owned. Public holidays as date ranges (T-0254 S4): not working days for leave counting and attendance, for the whole company or chosen places; seeded with the Saudi official holidays as PROPOSED.';
COMMENT ON COLUMN leave_holidays.holiday_date IS 'The first day of the range.';
COMMENT ON COLUMN leave_holidays.status IS 'PROPOSED = shown, never applied; CONFIRMED = applied.';
COMMENT ON COLUMN leave_holidays.extends_probation IS 'Stored only; read by T-0254 S3 and T-0211.';

GRANT INSERT (end_date, description, status, applies_to, work_location_ids, area_ids, org_unit_ids, extends_probation)
    ON leave_holidays TO app_user, app_worker;
GRANT UPDATE (holiday_date, end_date, code, name_ar, name_en, description, status, applies_to, work_location_ids,
              area_ids, org_unit_ids, extends_probation)
    ON leave_holidays TO app_user, app_worker;

GRANT UPDATE (days, counted_dates, pay_breakdown) ON leave_requests TO app_user, app_worker;
