-- 0056 — T-0150 slice 1: who was paid from a locked payroll run (specs/ux/16-pay-the-month.md §10).
--
-- The system records payments that a person made; it sends no money. The run and its payslips stay as they are (0020):
-- payments live in the two tables below.
--
--   payroll_salary_places    where the net pay of one locked payslip is now. No open row = still due. One open row per
--                            payslip at most (partial unique index), always for the whole amount.
--   payroll_payment_events   insert-only history: what was done with that amount, by whom, when, why.
--
-- Slices 2 to 5 keep these rows as they are, and each brings its own small migration: more states and closing reasons in
-- the CHECKs, its own nullable columns (receipt, list_id, home_run_id, hold, return), and what the trigger below opens for
-- them. The payment columns are nullable already, because a place that is not paid yet has none. A correction paid at
-- once (correction_id) is more than that: the open index, the check "amount = net pay" and the numbering of the events
-- count per payslip and would be replaced by versions that include the correction.
--
-- Months locked before this migration are not tracked: payments_tracked stays false and nothing is written for them.
-- Works with the code of the release before it. No row is changed.
--
-- Written by claude-backend (card T-0150; 0056 given by claude-orch, 0049 to 0055 belong to other cards), claude-db
-- sign-off pending.

-- (1) The run knows whether its payments are recorded --------------------------------------------------------------

ALTER TABLE payroll_runs
    ADD COLUMN payments_tracked boolean NOT NULL DEFAULT false,
    ADD CONSTRAINT payroll_runs_payments_tracked CHECK (NOT payments_tracked OR status = 'LOCKED');
COMMENT ON COLUMN payroll_runs.payments_tracked IS
    'Payments of this run are recorded. Set by the lock (trigger); false for runs locked before 0056 (T-0150).';

-- Set by the database, not by the service: no code path can lock a run and forget it. No runtime role may write it.
CREATE FUNCTION payroll_runs_track_payments() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    NEW.payments_tracked := true;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION payroll_runs_track_payments() FROM PUBLIC;
CREATE TRIGGER payroll_runs_track_payments BEFORE UPDATE ON payroll_runs
    FOR EACH ROW WHEN (NEW.status = 'LOCKED' AND OLD.status <> 'LOCKED')
    EXECUTE FUNCTION payroll_runs_track_payments();

-- (2) The place of an amount ---------------------------------------------------------------------------------------

CREATE TABLE payroll_salary_places (
    id             uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id      uuid        NOT NULL REFERENCES tenants (id),
    run_id         uuid        NOT NULL,
    employee_id    uuid        NOT NULL,
    -- Halalas: the whole net pay of the payslip (trigger), never a part of it.
    amount         bigint      NOT NULL CHECK (amount > 0),
    state          text        NOT NULL,
    paid_on        date,
    method         text        CHECK (method IN ('BANK_TRANSFER', 'CASH', 'CHEQUE')),
    -- Free text by HR: under RLS, never logged, never in an audit row or a notice.
    reference      text        CHECK (char_length(reference) BETWEEN 1 AND 60),
    method_reason  text        CHECK (char_length(method_reason) BETWEEN 10 AND 300),
    note           text        CHECK (char_length(note) BETWEEN 1 AND 300),
    closed_at      timestamptz,
    closed_as      text,
    created_at     timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, id, run_id, employee_id),
    CONSTRAINT payroll_salary_places_state CHECK (state IN ('HANDED_OVER')),
    CONSTRAINT payroll_salary_places_closed_as CHECK (closed_as IN ('UNDONE')),
    CONSTRAINT payroll_salary_places_closed CHECK ((closed_at IS NULL) = (closed_as IS NULL)),
    -- A handed-over amount has its payment: a reference for a transfer and a cheque, a reason when not by bank.
    CONSTRAINT payroll_salary_places_payment CHECK (
        state <> 'HANDED_OVER'
        OR (paid_on IS NOT NULL AND method IS NOT NULL
            AND (method = 'CASH' OR reference IS NOT NULL)
            AND (method = 'BANK_TRANSFER' OR method_reason IS NOT NULL))),
    CONSTRAINT payroll_salary_places_payslip_fk FOREIGN KEY (tenant_id, run_id, employee_id)
        REFERENCES payroll_payslips (tenant_id, run_id, employee_id)
);
-- One amount is in one place at a time. Also the index of a run's payments page.
CREATE UNIQUE INDEX payroll_salary_places_open ON payroll_salary_places (tenant_id, run_id, employee_id)
    WHERE closed_at IS NULL;
COMMENT ON TABLE payroll_salary_places IS
    'Tenant-owned. Where the net pay of a locked payslip is; no open row = still due. Closed, never deleted (T-0150).';

CREATE FUNCTION payroll_salary_places_check() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
DECLARE
    tracked boolean;
    net     bigint;
BEGIN
    IF TG_OP = 'INSERT' THEN
        SELECT r.payments_tracked, p.net_amount INTO tracked, net
        FROM payroll_payslips p JOIN payroll_runs r ON r.tenant_id = p.tenant_id AND r.id = p.run_id
        WHERE p.tenant_id = NEW.tenant_id AND p.run_id = NEW.run_id AND p.employee_id = NEW.employee_id;
        -- No such payslip in this company: the foreign key (or RLS) refuses the row.
        IF FOUND AND NOT tracked THEN
            RAISE EXCEPTION 'payments are recorded only for a locked payroll run that is tracked' USING ERRCODE = '23514';
        END IF;
        IF FOUND AND net <> NEW.amount THEN
            RAISE EXCEPTION 'a salary is paid whole: the amount is the net pay of the payslip' USING ERRCODE = '23514';
        END IF;
        RETURN NEW;
    END IF;
    IF NEW IS NOT DISTINCT FROM OLD THEN
        RETURN NEW;
    END IF;
    -- The only change: an open place is closed, once. Everything else in the row stays as it was written.
    IF OLD.closed_at IS NOT NULL OR NEW.closed_at IS NULL
       OR (to_jsonb(NEW) - ARRAY['closed_at', 'closed_as']) IS DISTINCT FROM (to_jsonb(OLD) - ARRAY['closed_at', 'closed_as']) THEN
        RAISE EXCEPTION 'a recorded payment never changes: close it and record again' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION payroll_salary_places_check() FROM PUBLIC;
CREATE TRIGGER payroll_salary_places_check BEFORE INSERT OR UPDATE ON payroll_salary_places
    FOR EACH ROW EXECUTE FUNCTION payroll_salary_places_check();

-- (3) The history --------------------------------------------------------------------------------------------------

CREATE TABLE payroll_payment_events (
    id                uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id         uuid        NOT NULL REFERENCES tenants (id),
    place_id          uuid        NOT NULL,
    run_id            uuid        NOT NULL,
    employee_id       uuid        NOT NULL,
    -- 1, 2, … per payslip over all its places. The last one is the version that a change must name.
    seq               integer     NOT NULL CHECK (seq > 0),
    kind              text        NOT NULL,
    -- Free text by HR: as above.
    reason            text        CHECK (char_length(reason) BETWEEN 10 AND 300),
    -- One per save of the client: the same save sent again changes nothing.
    idempotency_key   uuid,
    by_membership_id  uuid        NOT NULL,
    -- Not the start of the transaction: a save may have waited for another one.
    at                timestamptz NOT NULL DEFAULT clock_timestamp(),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, run_id, employee_id, seq),
    CONSTRAINT payroll_payment_events_kind CHECK (kind IN ('RECORDED', 'UNDONE')),
    CONSTRAINT payroll_payment_events_reason CHECK (kind <> 'UNDONE' OR reason IS NOT NULL),
    CONSTRAINT payroll_payment_events_place_fk FOREIGN KEY (tenant_id, place_id, run_id, employee_id)
        REFERENCES payroll_salary_places (tenant_id, id, run_id, employee_id),
    CONSTRAINT payroll_payment_events_by_fk FOREIGN KEY (tenant_id, by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
CREATE INDEX payroll_payment_events_key ON payroll_payment_events (tenant_id, idempotency_key)
    WHERE idempotency_key IS NOT NULL;
COMMENT ON TABLE payroll_payment_events IS
    'Tenant-owned. Insert-only history of the payment of a locked payslip (T-0150).';

-- RLS --------------------------------------------------------------------------------------------------------------

ALTER TABLE payroll_salary_places ENABLE ROW LEVEL SECURITY;
ALTER TABLE payroll_salary_places FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON payroll_salary_places
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE payroll_payment_events ENABLE ROW LEVEL SECURITY;
ALTER TABLE payroll_payment_events FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON payroll_payment_events
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- Grants -----------------------------------------------------------------------------------------------------------
-- No DELETE. Both runtime roles, as the other payroll tables (the isolation suite probes the keys as each of them).

GRANT SELECT ON payroll_salary_places, payroll_payment_events TO app_user, app_worker;
GRANT INSERT (tenant_id, run_id, employee_id, amount, state, paid_on, method, reference, method_reason, note)
    ON payroll_salary_places TO app_user, app_worker;
GRANT UPDATE (closed_at, closed_as) ON payroll_salary_places TO app_user, app_worker;
GRANT INSERT (tenant_id, place_id, run_id, employee_id, seq, kind, reason, idempotency_key, by_membership_id)
    ON payroll_payment_events TO app_user, app_worker;
