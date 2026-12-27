-- 0111 — T-0237 slice 2 (server): employee groups as targets of attendance policies, and what an excuse request keeps.
--
-- (1) time_policy_targets   + group_id: a policy can also cover an employee group (T-0172 / T-0240), beside org units and
--                           employees. Membership is never stored: the api reads it from the group on the day. The 0066 CHECK
--                           "exactly one of org unit / employee" becomes "exactly one of org unit / employee / group"; it was
--                           unnamed, so it is found by its definition. A group that a policy names is not deleted: the FK has
--                           no ON DELETE action, and the api answers 409 IN_USE first (`people::groups::uses`).
-- (2) time_short_absences   + kind (late arrival / early leave / middle of the day, read from the hours and the schedule of
--                           the day), reason_kind (PERSONAL / WORK: the excuse policy limits each separately), policy_id (the
--                           excuse policy that was read, kept as a fact: no FK, a policy may be deleted later) and effect
--                           (the figures of the day and of the month shown before the decision and written again when the
--                           decision is applied: minutes and the time they were counted at, no text of a person). All
--                           four are NULL on rows from before this file; such a row counts as PERSONAL against a
--                           monthly limit. After the decision the figures never change: the status trigger of 0051
--                           (`time_short_absences_check_status`) is replaced with the same rules plus that one.
--
-- Works with the code of the release before it: one nullable column on each table, wider CHECKs, no row is written or
-- changed. That code writes org unit / employee targets only (still exactly one of three) and leaves the new columns
-- NULL. No new table, policy or permission; both tables keep RLS + FORCE and their tenant_isolation policy.
--
-- Idempotent: every step checks the catalog or uses IF NOT EXISTS; a second run changes nothing.
-- Written by claude-backend (card T-0237 slice 2; 0111 given by claude-orch, after 0110 = PR #852);
-- claude-db sign-off pending.

-- (1) -------------------------------------------------------------------------------------------

ALTER TABLE time_policy_targets ADD COLUMN IF NOT EXISTS group_id uuid;

-- 0066's unnamed CHECK over the two old columns: found by its definition, not by the generated name.
DO $do$
DECLARE
    found text;
BEGIN
    FOR found IN
        SELECT conname FROM pg_constraint
         WHERE conrelid = 'public.time_policy_targets'::regclass AND contype = 'c'
           AND pg_get_constraintdef(oid) LIKE '%num_nonnulls(org_unit_id, employee_id)%'
    LOOP
        EXECUTE format('ALTER TABLE public.time_policy_targets DROP CONSTRAINT %I', found);
    END LOOP;
    IF NOT EXISTS (SELECT 1 FROM pg_constraint
                   WHERE conrelid = 'public.time_policy_targets'::regclass
                     AND conname = 'time_policy_targets_one_target') THEN
        ALTER TABLE time_policy_targets ADD CONSTRAINT time_policy_targets_one_target
            CHECK (num_nonnulls(org_unit_id, employee_id, group_id) = 1);
    END IF;
    IF NOT EXISTS (SELECT 1 FROM pg_constraint
                   WHERE conrelid = 'public.time_policy_targets'::regclass
                     AND conname = 'time_policy_targets_group_fk') THEN
        ALTER TABLE time_policy_targets ADD CONSTRAINT time_policy_targets_group_fk
            FOREIGN KEY (tenant_id, group_id) REFERENCES employee_groups (tenant_id, id);
    END IF;
END
$do$;

CREATE UNIQUE INDEX IF NOT EXISTS time_policy_targets_group ON time_policy_targets (tenant_id, policy_id, group_id)
    WHERE group_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS time_policy_targets_group_lookup ON time_policy_targets (tenant_id, group_id)
    WHERE group_id IS NOT NULL;
COMMENT ON TABLE time_policy_targets IS
    'Tenant-owned. An org unit (with its sub-units), an employee or an employee group that a time policy covers (T-0237).';
GRANT INSERT (group_id) ON time_policy_targets TO app_user, app_worker;

-- (2) -------------------------------------------------------------------------------------------

ALTER TABLE time_short_absences
    ADD COLUMN IF NOT EXISTS kind text,
    ADD COLUMN IF NOT EXISTS reason_kind text,
    ADD COLUMN IF NOT EXISTS policy_id uuid,
    ADD COLUMN IF NOT EXISTS effect jsonb;

DO $do$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint
                   WHERE conrelid = 'public.time_short_absences'::regclass
                     AND conname = 'time_short_absences_kind') THEN
        ALTER TABLE time_short_absences ADD CONSTRAINT time_short_absences_kind
            CHECK (kind IN ('FULL_DAY', 'LATE_ARRIVAL', 'EARLY_LEAVE', 'MID_DAY'));
    END IF;
    IF NOT EXISTS (SELECT 1 FROM pg_constraint
                   WHERE conrelid = 'public.time_short_absences'::regclass
                     AND conname = 'time_short_absences_reason_kind') THEN
        ALTER TABLE time_short_absences ADD CONSTRAINT time_short_absences_reason_kind
            CHECK (reason_kind IN ('PERSONAL', 'WORK'));
    END IF;
    IF NOT EXISTS (SELECT 1 FROM pg_constraint
                   WHERE conrelid = 'public.time_short_absences'::regclass
                     AND conname = 'time_short_absences_effect') THEN
        ALTER TABLE time_short_absences ADD CONSTRAINT time_short_absences_effect
            CHECK (jsonb_typeof(effect) = 'object' AND octet_length(effect::text) <= 2048);
    END IF;
END
$do$;

COMMENT ON COLUMN time_short_absences.policy_id IS
    'The excuse policy read when it was asked for, kept as a fact (no FK: the policy may be deleted later).';
COMMENT ON COLUMN time_short_absences.effect IS
    'Minutes of the day and of the month before and after an approval, as shown and as decided, and when they were counted. No text of a person. Fixed once the request is decided (status trigger).';

-- Written when it is asked for; `effect` again when the decision is applied (the api and the worker).
GRANT INSERT (kind, reason_kind, policy_id, effect) ON time_short_absences TO app_user, app_worker;
GRANT UPDATE (effect) ON time_short_absences TO app_user, app_worker;

-- The status trigger of 0051, word for word, plus: `effect` changes only while the request waits, which includes
-- the one UPDATE that decides it (OLD.status is still PENDING there). What the approver saw stays what is kept.
-- Same name and signature (CREATE OR REPLACE): the trigger of 0051 keeps pointing at it, privileges stay. The code
-- of the release before this file never writes `effect`, so nothing of it is refused.
CREATE OR REPLACE FUNCTION time_short_absences_check_status() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF NEW.status IS DISTINCT FROM OLD.status
       AND NOT (OLD.status = 'PENDING' AND NEW.status IN ('APPROVED', 'REJECTED', 'CANCELLED'))
       AND NOT (OLD.status = 'APPROVED' AND NEW.status = 'WITHDRAWN') THEN
        RAISE EXCEPTION 'short absence status cannot move from % to %', OLD.status, NEW.status USING ERRCODE = '23514';
    END IF;
    IF OLD.status = 'WITHDRAWN'
       AND (NEW.withdrawn_at, NEW.withdrawn_by_membership_id, NEW.withdraw_reason)
           IS DISTINCT FROM (OLD.withdrawn_at, OLD.withdrawn_by_membership_id, OLD.withdraw_reason) THEN
        RAISE EXCEPTION 'a short absence is taken back only once' USING ERRCODE = '23514';
    END IF;
    IF OLD.status <> 'PENDING' AND NEW.effect IS DISTINCT FROM OLD.effect THEN
        RAISE EXCEPTION 'the figures of a decided short absence do not change' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION time_short_absences_check_status() FROM PUBLIC;
