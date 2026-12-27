-- 0110 — T-0250 S1: pay groups. A legal entity can pay its people in several groups, each with its own monthly run.
--
--   payroll_pay_groups         one row per group: legal entity, name ar / en, `is_default`, `active`. Exactly one
--                              default group per legal entity (partial unique index), and it is always active. The
--                              legal entity and the default flag never change (trigger). Never deleted.
--   payroll_pay_group_members  dated membership: from `from_month` (the first day of a month) on, the employee is
--                              paid by `pay_group_id`, until his next row. An employee without a row of the run's
--                              legal entity is in its default group, so a company that never opens the setting has no
--                              row here and sees no change. The service writes a row only for a month that no run of
--                              the old or the new group has opened yet; the row of a month can be replaced until then.
--   payroll_runs + pay_group_id the run key becomes (legal entity, pay group, month). Every existing run is attached to
--                              the default group of its legal entity, made here for every legal entity. An INSERT
--                              without a group gets the default group of its legal entity (made on first use: trigger
--                              `payroll_runs_attach_group`), so every writer that names no group keeps working. The
--                              group of a run never changes.
--
-- The month order of T-0244 S5 and the trial run of S9 now hold per group: the skip trigger of 0101 looks for a later
-- run of the same group, and the trial trigger of 0104 judges the runs of the same group (both functions replaced
-- below, nothing else in them changed).
--
-- Not expand only: the unique key (tenant_id, legal_entity_id, period_start) is replaced by (tenant_id, legal_entity_id,
-- pay_group_id, period_start), and the release before this one names the old key in `ON CONFLICT`, so it must not run
-- against this schema (deploy code and migration together). Data: every legal entity gets one default group and every
-- run its default group, under NO FORCE on legal_entities and payroll_runs for those statements only (0033 pattern); the four row triggers of
-- payroll_runs that judge UPDATEs are disabled for that one UPDATE and enabled again (a LOCKED or SKIPPED run never
-- changes for a service).
--
-- Written by claude-backend (card T-0250 S1, with the claude-db part; 0110 given by claude-orch, 0107-0109 are open
-- PRs, the gapless test stays red until they merge), claude-db sign-off pending.

-- (1) The groups ----------------------------------------------------------------------------------------------------

CREATE TABLE payroll_pay_groups (
    id              uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       uuid        NOT NULL REFERENCES tenants (id),
    legal_entity_id uuid        NOT NULL,
    name_ar         text        NOT NULL CHECK (char_length(btrim(name_ar)) >= 1 AND char_length(name_ar) <= 100),
    name_en         text        CHECK (char_length(btrim(name_en)) >= 1 AND char_length(name_en) <= 100),
    is_default      boolean     NOT NULL DEFAULT false,
    active          boolean     NOT NULL DEFAULT true,
    created_at      timestamptz NOT NULL DEFAULT now(),
    updated_at      timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, legal_entity_id, id),
    UNIQUE (tenant_id, legal_entity_id, name_ar),
    CONSTRAINT payroll_pay_groups_default_active CHECK (NOT is_default OR active),
    CONSTRAINT payroll_pay_groups_legal_entity_fk FOREIGN KEY (tenant_id, legal_entity_id)
        REFERENCES legal_entities (tenant_id, id)
);
CREATE UNIQUE INDEX payroll_pay_groups_one_default ON payroll_pay_groups (tenant_id, legal_entity_id)
    WHERE is_default;
CREATE TRIGGER payroll_pay_groups_updated_at BEFORE UPDATE ON payroll_pay_groups
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE payroll_pay_groups IS
    'Tenant-owned. Pay groups of a legal entity, each with its own monthly payroll run; exactly one default (T-0250).';

CREATE FUNCTION payroll_pay_groups_check() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF (NEW.tenant_id, NEW.legal_entity_id, NEW.is_default)
       IS DISTINCT FROM (OLD.tenant_id, OLD.legal_entity_id, OLD.is_default) THEN
        RAISE EXCEPTION 'a pay group keeps its legal entity and its default flag' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION payroll_pay_groups_check() FROM PUBLIC;
CREATE TRIGGER payroll_pay_groups_check BEFORE UPDATE ON payroll_pay_groups
    FOR EACH ROW EXECUTE FUNCTION payroll_pay_groups_check();

-- One default group per legal entity: legal_entities is read under NO FORCE for this one statement (FORCE RLS would hide
-- every row from the migration), and FORCE on the new table waits until the runs are attached (3).
ALTER TABLE legal_entities NO FORCE ROW LEVEL SECURITY;
INSERT INTO payroll_pay_groups (tenant_id, legal_entity_id, name_ar, name_en, is_default)
SELECT tenant_id, id, 'المجموعة الأساسية', 'Main group', true FROM legal_entities;
ALTER TABLE legal_entities FORCE ROW LEVEL SECURITY;

ALTER TABLE payroll_pay_groups ENABLE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON payroll_pay_groups
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- Both runtime roles, as the other payroll tables: a run made by the worker or the demo seed may make the default
-- group of its legal entity (trigger below, invoker rights). No DELETE: a group is turned off, never removed.
GRANT SELECT ON payroll_pay_groups TO app_user, app_worker;
GRANT INSERT (tenant_id, legal_entity_id, name_ar, name_en, is_default, active) ON payroll_pay_groups
    TO app_user, app_worker;
GRANT UPDATE (name_ar, name_en, active) ON payroll_pay_groups TO app_user, app_worker;

-- (2) Dated membership ----------------------------------------------------------------------------------------------

CREATE TABLE payroll_pay_group_members (
    id              uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       uuid        NOT NULL REFERENCES tenants (id),
    employee_id     uuid        NOT NULL,
    legal_entity_id uuid        NOT NULL,
    pay_group_id    uuid        NOT NULL,
    -- The first day of the first month paid by this group.
    from_month      date        NOT NULL CHECK (extract(day FROM from_month) = 1),
    created_at      timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, employee_id, from_month),
    CONSTRAINT payroll_pay_group_members_group_fk FOREIGN KEY (tenant_id, legal_entity_id, pay_group_id)
        REFERENCES payroll_pay_groups (tenant_id, legal_entity_id, id),
    CONSTRAINT payroll_pay_group_members_employee_fk FOREIGN KEY (tenant_id, employee_id)
        REFERENCES employees (tenant_id, id)
);
CREATE INDEX payroll_pay_group_members_group_idx ON payroll_pay_group_members (tenant_id, pay_group_id);
COMMENT ON TABLE payroll_pay_group_members IS
    'Tenant-owned. From which month an employee is paid by a pay group; none = the default group (T-0250).';

ALTER TABLE payroll_pay_group_members ENABLE ROW LEVEL SECURITY;
ALTER TABLE payroll_pay_group_members FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON payroll_pay_group_members
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- Both runtime roles, as the other payroll tables (today only the API places people; the runs of both read where
-- they are). The row of a month no run has opened may be replaced (ON CONFLICT ... DO UPDATE); never deleted.
GRANT SELECT ON payroll_pay_group_members TO app_user, app_worker;
GRANT INSERT (tenant_id, employee_id, legal_entity_id, pay_group_id, from_month) ON payroll_pay_group_members
    TO app_user, app_worker;
GRANT UPDATE (legal_entity_id, pay_group_id) ON payroll_pay_group_members TO app_user, app_worker;

-- (3) The run belongs to a group ------------------------------------------------------------------------------------

ALTER TABLE payroll_runs ADD COLUMN pay_group_id uuid;
COMMENT ON COLUMN payroll_runs.pay_group_id IS
    'The pay group the run pays (T-0250); the default group of its legal entity when the writer names none. '
    'Never changes.';

ALTER TABLE payroll_runs NO FORCE ROW LEVEL SECURITY;
ALTER TABLE payroll_runs DISABLE TRIGGER payroll_runs_updated_at;
ALTER TABLE payroll_runs DISABLE TRIGGER payroll_runs_check_status;
ALTER TABLE payroll_runs DISABLE TRIGGER payroll_runs_check_skip;
ALTER TABLE payroll_runs DISABLE TRIGGER payroll_runs_check_trial;
UPDATE payroll_runs AS r SET pay_group_id = g.id
FROM payroll_pay_groups AS g
WHERE g.tenant_id = r.tenant_id AND g.legal_entity_id = r.legal_entity_id AND g.is_default;
ALTER TABLE payroll_runs ENABLE TRIGGER payroll_runs_updated_at;
ALTER TABLE payroll_runs ENABLE TRIGGER payroll_runs_check_status;
ALTER TABLE payroll_runs ENABLE TRIGGER payroll_runs_check_skip;
ALTER TABLE payroll_runs ENABLE TRIGGER payroll_runs_check_trial;
DO $$
DECLARE
    missing bigint;
BEGIN
    SELECT count(*) INTO missing FROM payroll_runs WHERE pay_group_id IS NULL;
    IF missing > 0 THEN
        RAISE EXCEPTION '0110: % payroll run(s) found no default pay group', missing USING ERRCODE = '23514';
    END IF;
END
$$;
ALTER TABLE payroll_runs FORCE ROW LEVEL SECURITY;
ALTER TABLE payroll_pay_groups FORCE ROW LEVEL SECURITY;

ALTER TABLE payroll_runs
    ALTER COLUMN pay_group_id SET NOT NULL,
    DROP CONSTRAINT payroll_runs_tenant_id_legal_entity_id_period_start_key,
    ADD CONSTRAINT payroll_runs_group_month UNIQUE (tenant_id, legal_entity_id, pay_group_id, period_start),
    ADD CONSTRAINT payroll_runs_pay_group_fk FOREIGN KEY (tenant_id, legal_entity_id, pay_group_id)
        REFERENCES payroll_pay_groups (tenant_id, legal_entity_id, id);
CREATE INDEX payroll_runs_entity_month_idx ON payroll_runs (tenant_id, legal_entity_id, period_start);

GRANT INSERT (pay_group_id) ON payroll_runs TO app_user, app_worker;

-- A run that names no group gets the default group of its legal entity, made on first use. Fires before every other
-- INSERT trigger (name order), so the trial check below sees the group. A legal entity of another tenant is not
-- visible here: the INSERT of its default group then fails on the legal entity's foreign key (23503), as the run would.
CREATE FUNCTION payroll_runs_attach_group() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF NEW.pay_group_id IS NULL THEN
        SELECT g.id INTO NEW.pay_group_id FROM payroll_pay_groups AS g
        WHERE g.tenant_id = NEW.tenant_id AND g.legal_entity_id = NEW.legal_entity_id AND g.is_default;
        IF NEW.pay_group_id IS NULL THEN
            INSERT INTO payroll_pay_groups (tenant_id, legal_entity_id, name_ar, name_en, is_default)
            VALUES (NEW.tenant_id, NEW.legal_entity_id, 'المجموعة الأساسية', 'Main group', true)
            ON CONFLICT (tenant_id, legal_entity_id) WHERE is_default DO NOTHING;
            SELECT g.id INTO NEW.pay_group_id FROM payroll_pay_groups AS g
            WHERE g.tenant_id = NEW.tenant_id AND g.legal_entity_id = NEW.legal_entity_id AND g.is_default;
        END IF;
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION payroll_runs_attach_group() FROM PUBLIC;
CREATE TRIGGER payroll_runs_attach_group BEFORE INSERT ON payroll_runs
    FOR EACH ROW EXECUTE FUNCTION payroll_runs_attach_group();

CREATE FUNCTION payroll_runs_keep_group() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    RAISE EXCEPTION 'a payroll run keeps its pay group' USING ERRCODE = '23514';
END
$fn$;
REVOKE ALL ON FUNCTION payroll_runs_keep_group() FROM PUBLIC;
CREATE TRIGGER payroll_runs_keep_group BEFORE UPDATE ON payroll_runs
    FOR EACH ROW WHEN (NEW.pay_group_id IS DISTINCT FROM OLD.pay_group_id)
    EXECUTE FUNCTION payroll_runs_keep_group();

-- (4) Month order and trial runs per group --------------------------------------------------------------------------

-- 0101 with one change: the later run that blocks a skip or its undo is a run of the same pay group.
CREATE OR REPLACE FUNCTION payroll_runs_check_skip() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF OLD.status = 'SKIPPED' AND NEW.status = 'SKIPPED' THEN
        IF (to_jsonb(NEW) - 'updated_at') IS DISTINCT FROM (to_jsonb(OLD) - 'updated_at') THEN
            RAISE EXCEPTION 'a skipped payroll run cannot change' USING ERRCODE = '23514';
        END IF;
        RETURN NEW;
    END IF;
    IF NOT ((OLD.status IN ('DRAFT', 'CALCULATED') AND NEW.status = 'SKIPPED')
            OR (OLD.status = 'SKIPPED' AND NEW.status = 'DRAFT')) THEN
        RAISE EXCEPTION 'payroll run status cannot move from % to %', OLD.status, NEW.status
            USING ERRCODE = '23514';
    END IF;
    IF (NEW.legal_entity_id, NEW.period_start, NEW.period_end)
       IS DISTINCT FROM (OLD.legal_entity_id, OLD.period_start, OLD.period_end) THEN
        RAISE EXCEPTION 'a payroll run keeps its legal entity and month' USING ERRCODE = '23514';
    END IF;
    IF EXISTS (SELECT 1 FROM payroll_runs later
                WHERE later.tenant_id = OLD.tenant_id AND later.legal_entity_id = OLD.legal_entity_id
                  AND later.pay_group_id = OLD.pay_group_id AND later.period_start > OLD.period_start) THEN
        RAISE EXCEPTION 'a payroll month with a later run cannot be skipped or taken back' USING ERRCODE = '23514';
    END IF;
    IF NEW.status = 'SKIPPED' THEN
        IF OLD.reviewed_at IS NOT NULL
           OR OLD.approval_request_id IS NOT NULL
           OR NEW.approval_request_id IS NOT NULL
           OR EXISTS (SELECT 1 FROM approval_requests a
                       WHERE a.tenant_id = OLD.tenant_id AND a.entity_ref = OLD.id) THEN
            RAISE EXCEPTION 'a payroll run that was sent for approval is never skipped' USING ERRCODE = '23514';
        END IF;
        IF EXISTS (SELECT 1 FROM payroll_run_entries e WHERE e.tenant_id = OLD.tenant_id AND e.run_id = OLD.id)
           OR EXISTS (SELECT 1 FROM payroll_payslips p WHERE p.tenant_id = OLD.tenant_id AND p.run_id = OLD.id) THEN
            RAISE EXCEPTION 'a payroll run with entries or payslips cannot be skipped' USING ERRCODE = '23514';
        END IF;
        NEW.skipped_at := now();
    END IF;
    RETURN NEW;
END
$fn$;

-- 0104 with one change: the lock rule and the insert rule look at the runs of the same pay group.
CREATE OR REPLACE FUNCTION payroll_runs_check_trial() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF TG_OP = 'UPDATE' AND NEW.is_trial IS DISTINCT FROM OLD.is_trial THEN
        RAISE EXCEPTION 'a payroll run never becomes a trial run or stops being one' USING ERRCODE = '23514';
    END IF;
    IF NOT NEW.is_trial THEN
        IF TG_OP = 'UPDATE' AND NEW.status = 'LOCKED' AND OLD.status IS DISTINCT FROM 'LOCKED'
           AND EXISTS (SELECT 1 FROM payroll_runs t
                        WHERE t.tenant_id = NEW.tenant_id AND t.legal_entity_id = NEW.legal_entity_id
                          AND t.pay_group_id = NEW.pay_group_id AND t.is_trial) THEN
            RAISE EXCEPTION 'no payroll run is locked while a trial run of its pay group exists'
                USING ERRCODE = '23514';
        END IF;
        RETURN NEW;
    END IF;
    IF NEW.status NOT IN ('DRAFT', 'CALCULATED')
       OR NEW.approval_request_id IS NOT NULL
       OR NEW.reviewed_at IS NOT NULL
       OR NEW.approved_at IS NOT NULL
       OR NEW.locked_at IS NOT NULL THEN
        RAISE EXCEPTION 'a trial payroll run is never sent, approved or locked' USING ERRCODE = '23514';
    END IF;
    IF TG_OP = 'INSERT'
       AND EXISTS (SELECT 1 FROM payroll_runs r
                    WHERE r.tenant_id = NEW.tenant_id AND r.legal_entity_id = NEW.legal_entity_id
                      AND r.pay_group_id = NEW.pay_group_id
                      AND (r.status = 'LOCKED' OR r.reopen_count > 0)) THEN
        RAISE EXCEPTION 'a trial payroll run is made only before the first locked run of its pay group'
            USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
