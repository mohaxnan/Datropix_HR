-- 0159 — T-0290 S-H: an exit case closes when its settlement is settled, and opens again when that payment is undone.
--
-- (1) exit_cases: `completed_at`, and `close_reason` + `close_note` for a case somebody closed by hand because the employee owed the
--     company (a settlement with a net below 0 has no payment to close on). The trigger also lets COMPLETED go back to IN_PROGRESS, and
--     nothing else of a closed case change.
-- (2) exit_case_events: the kinds COMPLETED and REOPENED.
-- (3) Once: cases under way whose settlement is confirmed, and paid (a payment that was not reversed) or with a net of 0, are closed,
--     with a history row by the system. Those with a net below 0 stay open.
--
-- Until now nothing wrote COMPLETED. Works with the release before: it reads COMPLETED and never writes it. One
-- thing it does not know: undoing a payment with that release leaves the case closed; record the payment again, or undo it with this
-- one. Rollback: open the cases again (status, completed_at, version + 1, NO FORCE as below), drop the three columns, and put back the
-- kinds and the function of 0074.
--
-- Written by claude-backend (card T-0290 S-H; 0159 given by claude-orch: 0148 to 0160 belong to open branches, so the gapless test
-- stays red until they merge), claude-db sign-off pending.

-- (1) ---------------------------------------------------------------------------------------------------------------

ALTER TABLE exit_cases
    ADD COLUMN completed_at timestamptz,
    ADD COLUMN close_reason text,
    -- Free text by HR: stays under RLS, never logged or audited.
    ADD COLUMN close_note   text,
    -- Not the other way round: a case closed by hand in the database before this has no moment, and none is invented.
    ADD CONSTRAINT exit_cases_completed_at CHECK (completed_at IS NULL OR status = 'COMPLETED'),
    ADD CONSTRAINT exit_cases_close_reason CHECK (close_reason IN ('RECEIVED', 'WAIVED', 'OTHER')),
    ADD CONSTRAINT exit_cases_close_note CHECK (char_length(close_note) BETWEEN 10 AND 500),
    ADD CONSTRAINT exit_cases_closed_by_hand CHECK ((close_reason IS NULL) = (close_note IS NULL)),
    ADD CONSTRAINT exit_cases_close_reason_completed CHECK (close_reason IS NULL OR status = 'COMPLETED');

CREATE OR REPLACE FUNCTION exit_cases_check() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF OLD.status = 'CANCELLED' OR (OLD.status = 'COMPLETED' AND NEW.status <> 'IN_PROGRESS') THEN
        RAISE EXCEPTION 'a % exit case cannot change', OLD.status USING ERRCODE = '23514';
    END IF;
    IF NEW.status IS DISTINCT FROM OLD.status AND NOT (
           (OLD.status = 'DRAFT' AND NEW.status IN ('IN_PROGRESS', 'CANCELLED'))
        OR (OLD.status = 'IN_PROGRESS' AND NEW.status IN ('COMPLETED', 'CANCELLED'))
        OR (OLD.status = 'COMPLETED' AND NEW.status = 'IN_PROGRESS')) THEN
        RAISE EXCEPTION 'exit case status cannot move from % to %', OLD.status, NEW.status USING ERRCODE = '23514';
    END IF;
    -- Opened again: the same case, without what closing it wrote.
    IF OLD.status = 'COMPLETED'
       AND (to_jsonb(NEW) - ARRAY['status', 'version', 'completed_at', 'close_reason', 'close_note', 'updated_at'])
           IS DISTINCT FROM
           (to_jsonb(OLD) - ARRAY['status', 'version', 'completed_at', 'close_reason', 'close_note', 'updated_at']) THEN
        RAISE EXCEPTION 'an exit case opened again keeps its data' USING ERRCODE = '23514';
    END IF;
    IF NEW.employee_id IS DISTINCT FROM OLD.employee_id THEN
        RAISE EXCEPTION 'the employee of an exit case cannot change' USING ERRCODE = '23514';
    END IF;
    IF NEW.version IS DISTINCT FROM OLD.version + 1 THEN
        RAISE EXCEPTION 'an exit case change must raise its version by one' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION exit_cases_check() FROM PUBLIC;

GRANT UPDATE (completed_at, close_reason, close_note) ON exit_cases TO app_user, app_worker;

-- (2) ---------------------------------------------------------------------------------------------------------------

-- 0074's inline CHECK of `kind`: found by its definition, not by the generated name.
DO $do$
DECLARE
    found name;
BEGIN
    SELECT conname INTO STRICT found
      FROM pg_constraint
     WHERE conrelid = 'public.exit_case_events'::regclass
       AND contype = 'c'
       AND pg_get_constraintdef(oid) LIKE '%CONFIRMED%';
    EXECUTE format('ALTER TABLE public.exit_case_events DROP CONSTRAINT %I', found);
END
$do$;
ALTER TABLE exit_case_events
    ADD CONSTRAINT exit_case_events_kind_check
        CHECK (kind IN ('CREATED', 'CHANGED', 'CONFIRMED', 'CANCELLED', 'COMPLETED', 'REOPENED'));

-- (3) ---------------------------------------------------------------------------------------------------------------

ALTER TABLE exit_cases NO FORCE ROW LEVEL SECURITY;
ALTER TABLE exit_case_events NO FORCE ROW LEVEL SECURITY;
ALTER TABLE eos_settlements NO FORCE ROW LEVEL SECURITY;
ALTER TABLE eos_settlement_payments NO FORCE ROW LEVEL SECURITY;
ALTER TABLE eos_settlement_payment_reversals NO FORCE ROW LEVEL SECURITY;

DO $do$
DECLARE
    closed bigint;
BEGIN
    WITH settled AS (
        SELECT s.tenant_id, s.exit_case_id, coalesce(p.recorded_at, s.confirmed_at, now()) AS at
          FROM eos_settlements AS s
          LEFT JOIN LATERAL (
              SELECT y.recorded_at FROM eos_settlement_payments AS y
               WHERE y.tenant_id = s.tenant_id AND y.settlement_id = s.id
                 AND NOT EXISTS (SELECT 1 FROM eos_settlement_payment_reversals AS r
                                  WHERE r.tenant_id = y.tenant_id AND r.payment_id = y.id)
               LIMIT 1) AS p ON true
         WHERE s.status = 'CONFIRMED' AND s.exit_case_id IS NOT NULL
           AND (s.net_amount = 0 OR p.recorded_at IS NOT NULL)
    ), moved AS (
        UPDATE exit_cases AS c
           SET status = 'COMPLETED', completed_at = settled.at, version = c.version + 1
          FROM settled
         WHERE c.tenant_id = settled.tenant_id AND c.id = settled.exit_case_id AND c.status = 'IN_PROGRESS'
        RETURNING c.tenant_id, c.id
    )
    INSERT INTO exit_case_events (tenant_id, case_id, kind, changes)
    SELECT tenant_id, id, 'COMPLETED',
           jsonb_build_object('status', jsonb_build_object('from', 'IN_PROGRESS', 'to', 'COMPLETED'))
      FROM moved;
    GET DIAGNOSTICS closed = ROW_COUNT;
    RAISE NOTICE '0159: exit cases closed because their settlement was settled: %', closed;
END
$do$;

ALTER TABLE eos_settlement_payment_reversals FORCE ROW LEVEL SECURITY;
ALTER TABLE eos_settlement_payments FORCE ROW LEVEL SECURITY;
ALTER TABLE eos_settlements FORCE ROW LEVEL SECURITY;
ALTER TABLE exit_case_events FORCE ROW LEVEL SECURITY;
ALTER TABLE exit_cases FORCE ROW LEVEL SECURITY;
