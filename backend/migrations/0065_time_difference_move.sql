-- 0065 — T-0231 slice 2: an attendance difference that HR added to a salary may go to another salary, or be settled
-- outside payroll.
--
-- Until now a settled attendance difference never changed (0039, 0042). When HR added one to a month whose run was
-- deleted and will never be made, or the person left after the decision, nobody could settle it. An ADDED row may now
-- change in exactly two ways, and in nothing else:
--   (1) ADDED -> ADDED with another sheet: an open sheet (not confirmed) of a month after the changed day, of the same
--       legal entity as the confirmed sheet the day belongs to (the check of 0042, unchanged). The reason stays.
--   (2) ADDED -> SETTLED_OUTSIDE: paid or taken outside payroll, without a sheet and with a reason (the CHECKs of 0039).
-- Every other column stays as it is, also columns added later: the day, the version, the cause, was and is, who decided
-- and when. `decided_at` must not move, because the order of the decisions prices the days. IGNORED, SETTLED_OUTSIDE
-- and VOID rows still never change; PENDING rows are checked as in 0042.
--
-- Whether a payslip already holds the difference only payroll knows: the application asks it in the same transaction,
-- under the lock of the legal entity and with every pay run of that legal entity from the month on held (T-0231).
--
-- Only the function is replaced: the trigger of 0039 stays, and the grants of 0039 already allow these columns.
-- No table, no grant and no row changes. The code of the release before never moves a difference.
-- Written by claude-backend (card T-0231; number given by claude-orch); sign-off of claude-db pending.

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
    SELECT s.legal_entity_id, s.current_version_id INTO source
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
