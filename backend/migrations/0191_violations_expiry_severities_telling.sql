-- 0191 — T-0327: violations, second part. They expire, a rule may do without a reason, the severities are a list of the company,
-- and HR may tell the employee instead of the system.
--
-- (1) discipline_severities: one row per severity of a company, a code with a name in Arabic and in English, its place in the order
--     and whether it is still offered. The checks of the three columns that hold a severity (rules, violations, reports) ask for the
--     form of a code instead of LOW, MEDIUM or HIGH. Existing rows keep theirs. No foreign key: the release before this one records
--     severities of a company that has no row here yet. The service answers for it. Nothing is deleted: one is switched off.
-- (2) discipline_violation_types + reason_required: may a violation be recorded or reported without a word about it? True for every
--     rule there is, as it was. Without one the text is '' (`investigation_notes`, `description`), so both may be empty now.
-- (3) discipline_violations + expiry_days: how many days after its notice the violation counts as an earlier one, frozen from the
--     company setting when it was recorded. NULL = 180, what it always was: old rows and those of the release before. Never more than
--     180 (Labour Law Art. 68). That it has expired is worked out from the date; nothing writes it and no money changes.
-- (4) discipline_violations + tell_by_task, told_at, told_by_membership_id: the company chose that HR tells him. Until told_at is
--     set his days to answer do not run and nothing shows him the violation; setting it also sets `statement_due_on`, once, and
--     neither changes again (trigger). + nobody_to_tell: the task engine found nobody but himself to give the task to.
-- (5) approval_requests + subject_untold: the person this one request is about must not learn of it from the approvals, as for the
--     kinds that never tell him. Set when it is sent, taken off when he is told. False for every request there is.
-- (6) discipline_violations + monthly_base, base_items: the month's wage the money of the penalty was worked out from and the codes
--     of the pay items in it, as they were when it was recorded. No runtime role changes them. NULL for old rows and for a penalty
--     that takes no money; nothing works them out later.
--
-- No row is written here: a company gets its three severities the first time the module runs (`discipline::ensure_setup`).
-- Expand only. The release before this one works on this schema; it answers 500 where a severity that the company added is read, and
-- does not wait for HR to tell him, so both are used only once the new release runs everywhere.
-- ROLLBACK (only while no rule, violation or report holds another severity than the three, or an empty text):
--           DROP TABLE discipline_severities; the added columns (that of approval_requests too); the trigger and function discipline_violations_check_told; the five
--           CHECKs again as in 0022 and 0182.
--
-- Written by claude-backend (card T-0327; 0191 given by claude-orch), after 0190.

-- (1) ---------------------------------------------------------------------------------------------------------------

CREATE TABLE discipline_severities (
    id         uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id  uuid        NOT NULL REFERENCES tenants (id),
    -- It never changes: rules, violations and reports hold it.
    code       text        NOT NULL CHECK (code ~ '^[A-Z][A-Z0-9_]{1,39}$'),
    name_ar    text        NOT NULL CHECK (btrim(name_ar) <> '' AND char_length(name_ar) BETWEEN 1 AND 100),
    name_en    text        NOT NULL CHECK (btrim(name_en) <> '' AND char_length(name_en) BETWEEN 1 AND 100),
    -- The least serious first.
    position   integer     NOT NULL CHECK (position BETWEEN 0 AND 1000000),
    active     boolean     NOT NULL DEFAULT true,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, code)
);
CREATE TRIGGER discipline_severities_updated_at BEFORE UPDATE ON discipline_severities
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE discipline_severities IS
    'Tenant-owned. How serious a violation can be, in the words and the order of the company (T-0327).';

ALTER TABLE discipline_severities ENABLE ROW LEVEL SECURITY;
ALTER TABLE discipline_severities FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON discipline_severities
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- The worker runs the same setup, so it may add rows; people change them through the api only. Nobody deletes one.
GRANT SELECT ON discipline_severities TO app_user, app_worker;
GRANT INSERT (tenant_id, code, name_ar, name_en, position) ON discipline_severities TO app_user, app_worker;
GRANT UPDATE (name_ar, name_en, position, active) ON discipline_severities TO app_user;

ALTER TABLE discipline_violation_types
    DROP CONSTRAINT discipline_violation_types_severity_check,
    ADD CONSTRAINT discipline_violation_types_severity_check CHECK (severity ~ '^[A-Z][A-Z0-9_]{1,39}$');
ALTER TABLE discipline_violations
    DROP CONSTRAINT discipline_violations_severity_check,
    ADD CONSTRAINT discipline_violations_severity_check CHECK (severity ~ '^[A-Z][A-Z0-9_]{1,39}$');
ALTER TABLE discipline_reports
    DROP CONSTRAINT discipline_reports_severity_check,
    ADD CONSTRAINT discipline_reports_severity_check CHECK (severity ~ '^[A-Z][A-Z0-9_]{1,39}$');

-- (2) ---------------------------------------------------------------------------------------------------------------

ALTER TABLE discipline_violation_types ADD COLUMN reason_required boolean NOT NULL DEFAULT true;
COMMENT ON COLUMN discipline_violation_types.reason_required IS
    'No violation of it is recorded or reported without saying what happened (T-0327).';
GRANT INSERT (reason_required), UPDATE (reason_required) ON discipline_violation_types TO app_user, app_worker;

ALTER TABLE discipline_violations
    DROP CONSTRAINT discipline_violations_investigation_notes_check,
    ADD CONSTRAINT discipline_violations_investigation_notes_check CHECK (char_length(investigation_notes) <= 4000);
ALTER TABLE discipline_reports
    DROP CONSTRAINT discipline_reports_description_check,
    ADD CONSTRAINT discipline_reports_description_check CHECK (char_length(description) <= 4000);

-- (3), (4) and (6) -------------------------------------------------------------------------------------------------------

ALTER TABLE discipline_violations
    ADD COLUMN expiry_days           smallint    CONSTRAINT discipline_violations_expiry_days_check
                                                 CHECK (expiry_days BETWEEN 1 AND 180),
    ADD COLUMN tell_by_task          boolean     NOT NULL DEFAULT false,
    ADD COLUMN told_at               timestamptz,
    ADD COLUMN told_by_membership_id uuid,
    ADD COLUMN nobody_to_tell        boolean     NOT NULL DEFAULT false,
    ADD COLUMN monthly_base          bigint      CONSTRAINT discipline_violations_monthly_base_check CHECK (monthly_base >= 0),
    ADD COLUMN base_items            text[]      CONSTRAINT discipline_violations_base_items_check
                                                 CHECK (array_position(base_items, NULL) IS NULL),
    ADD CONSTRAINT discipline_violations_base CHECK ((monthly_base IS NULL) = (base_items IS NULL)),
    ADD CONSTRAINT discipline_violations_told CHECK (
        (told_at IS NULL OR (tell_by_task AND statement_due_on IS NOT NULL))
        AND (told_by_membership_id IS NULL) = (told_at IS NULL)),
    ADD CONSTRAINT discipline_violations_told_by_fk FOREIGN KEY (tenant_id, told_by_membership_id)
        REFERENCES user_memberships (tenant_id, id);
COMMENT ON COLUMN discipline_violations.expiry_days IS
    'Days after its notice that it counts as an earlier violation, the company setting when it was recorded; NULL = 180 (T-0327).';
COMMENT ON COLUMN discipline_violations.tell_by_task IS
    'HR tells the employee, the system sent him no notice of the charge (T-0327).';
COMMENT ON COLUMN discipline_violations.told_at IS
    'Only with tell_by_task: when HR said that he was told. NULL = not yet, and nothing shows him the violation (T-0327).';
COMMENT ON COLUMN discipline_violations.told_by_membership_id IS
    'Who said that he was told (T-0327).';
COMMENT ON COLUMN discipline_violations.nobody_to_tell IS
    'No task to tell him could be opened: nobody but himself would get it (T-0327).';
COMMENT ON COLUMN discipline_violations.monthly_base IS
    'Halalas: the wage of a month the money of the penalty was worked out from, fixed when recorded; NULL = not known (T-0327).';
COMMENT ON COLUMN discipline_violations.base_items IS
    'The codes of the pay items in monthly_base (T-0327).';

CREATE FUNCTION discipline_violations_check_told() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF (NEW.expiry_days, NEW.tell_by_task) IS DISTINCT FROM (OLD.expiry_days, OLD.tell_by_task) THEN
        RAISE EXCEPTION 'how long a violation counts and who tells him cannot change' USING ERRCODE = '23514';
    END IF;
    IF NOT OLD.tell_by_task OR OLD.told_at IS NOT NULL OR NEW.told_at IS NULL OR OLD.status <> 'PENDING_APPROVAL' THEN
        RAISE EXCEPTION 'he is told of a violation once, while it waits' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION discipline_violations_check_told() FROM PUBLIC;
CREATE TRIGGER discipline_violations_check_told BEFORE UPDATE ON discipline_violations
    FOR EACH ROW
    WHEN (OLD.expiry_days IS DISTINCT FROM NEW.expiry_days OR OLD.tell_by_task IS DISTINCT FROM NEW.tell_by_task
          OR OLD.told_at IS DISTINCT FROM NEW.told_at OR OLD.told_by_membership_id IS DISTINCT FROM NEW.told_by_membership_id
          OR OLD.statement_due_on IS DISTINCT FROM NEW.statement_due_on)
    EXECUTE FUNCTION discipline_violations_check_told();

GRANT INSERT (expiry_days, tell_by_task, monthly_base, base_items) ON discipline_violations TO app_user, app_worker;
GRANT UPDATE (told_at, told_by_membership_id, statement_due_on) ON discipline_violations TO app_user;
GRANT UPDATE (nobody_to_tell) ON discipline_violations TO app_worker;

-- (5) ---------------------------------------------------------------------------------------------------------------

ALTER TABLE approval_requests ADD COLUMN subject_untold boolean NOT NULL DEFAULT false;
COMMENT ON COLUMN approval_requests.subject_untold IS
    'The person it is about must not learn of it here: no notice, and it is left out of what he reads (T-0327).';
GRANT INSERT (subject_untold) ON approval_requests TO app_user, app_worker;
GRANT UPDATE (subject_untold) ON approval_requests TO app_user;
