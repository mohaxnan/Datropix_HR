-- 0177 — T-0261 S1: the salaries of a locked run that are paid together are one transfer: prepared, paid, cancelled.
--
-- The system still records what a person did at the bank or by hand; it sends no money. Where one salary is stays in
-- payroll_salary_places and its history in payroll_payment_events (0056, 0057, 0063), with all of their rules.
--
-- (1) payroll_transfers (new): one transfer = one way of payment and one day, made at one LOCKED run. PREPARED holds its salaries
--     and pays nothing; PAID has the day; CANCELLED is final and frees them. `recorded_singly`: made by the recording of payments
--     for people, as until now. Rows are never deleted; the log reads them.
-- (2) payroll_transfer_people (new): one row = one payslip of a transfer, with its whole net pay. Open = the transfer has it now; at
--     most one open row per payslip over all transfers (partial unique index). Closed once: with the whole transfer, when its
--     payment is undone alone, or because the one who marked the transfer paid does not pay himself. The row names run and employee,
--     not the payslip by a key: a run whose transfers were all cancelled unpaid can be reopened, and then its payslips are written anew.
-- (3) payroll_salary_places + transfer_id (null for what was recorded before, and by the release before this one). A transfer may
--     have no number of the bank, so the reference is no longer demanded from a place of a transfer. New triggers: while a transfer
--     has a salary, its place names that transfer, which is PAID; and undoing a place closes its row in (2).
-- (4) payroll_runs_in_transfer (new trigger): a run is not reopened while a transfer has one of its salaries or waits at it. The api
--     answers first (`payroll::reopen`).
--
-- No row that exists is read for its content or changed; companies keep the states they have. The release before runs on it: it
-- writes places without a transfer, which is allowed while no transfer has the salary; a salary of a prepared transfer it can
-- neither pay nor carry (23514). If it undoes the last payment of a transfer, that one stays PAID without people. Locks: ACCESS
-- EXCLUSIVE on payroll_salary_places while the CHECK and the foreign key read it once: run it at a quiet time. Rollback: drop the
-- triggers, `transfer_id` and the two tables, and put the CHECK of 0057 back; places of a transfer without a reference would need one.
--
-- Written by claude-backend (card T-0261 S1; 0177 given by claude-orch: the numbers before it belong to open branches, so the
-- gapless test stays red until they merge), claude-db sign-off pending.

-- (1) ---------------------------------------------------------------------------------------------------------------

CREATE TABLE payroll_transfers (
    id                         uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                  uuid        NOT NULL REFERENCES tenants (id),
    -- Counts up in the company; given under a lock of the company.
    number                     bigint      NOT NULL CHECK (number > 0),
    -- The run it is paid with; a salary of an earlier month in it has its own run in (2).
    run_id                     uuid        NOT NULL,
    way                        text        NOT NULL CHECK (way IN ('WAGE_FILE', 'DIRECT', 'PAYROLL_CARD', 'ABROAD', 'CASH')),
    state                      text        NOT NULL CHECK (state IN ('PREPARED', 'PAID', 'CANCELLED')),
    recorded_singly            boolean     NOT NULL DEFAULT false,
    planned_on                 date,
    paid_on                    date,
    -- Free text by HR, as the two reasons below: under RLS, never logged, never in an audit row or a notice.
    reference                  text        CHECK (char_length(reference) BETWEEN 1 AND 60),
    reason                     text        CHECK (char_length(reason) BETWEEN 10 AND 300),
    -- One per opened form, and what was asked with it. Recorded singly: the events of the salaries have the key.
    idempotency_key            uuid,
    request_hash               bytea       CHECK (octet_length(request_hash) = 32),
    created_by_membership_id   uuid        NOT NULL,
    created_at                 timestamptz NOT NULL DEFAULT now(),
    paid_by_membership_id      uuid,
    paid_at                    timestamptz,
    cancelled_by_membership_id uuid,
    cancelled_at               timestamptz,
    cancel_reason              text        CHECK (char_length(cancel_reason) BETWEEN 10 AND 300),
    file_exported_at           timestamptz,
    version                    integer     NOT NULL DEFAULT 1 CHECK (version > 0),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, number),
    CONSTRAINT payroll_transfers_key CHECK (
        recorded_singly = (idempotency_key IS NULL) AND (idempotency_key IS NULL) = (request_hash IS NULL)),
    CONSTRAINT payroll_transfers_paid CHECK (
        num_nonnulls(paid_on, paid_by_membership_id, paid_at) IN (0, 3)
        AND (state <> 'PREPARED' OR paid_on IS NULL)
        AND (state <> 'PAID' OR paid_on IS NOT NULL)
        AND (paid_on IS NOT NULL OR (reference IS NULL AND reason IS NULL))
        AND (paid_on IS NULL OR recorded_singly OR reason IS NOT NULL)),
    CONSTRAINT payroll_transfers_cancelled CHECK (
        num_nonnulls(cancelled_by_membership_id, cancelled_at, cancel_reason) = CASE WHEN state = 'CANCELLED' THEN 3 ELSE 0 END),
    CONSTRAINT payroll_transfers_run_fk FOREIGN KEY (tenant_id, run_id)
        REFERENCES payroll_runs (tenant_id, id),
    CONSTRAINT payroll_transfers_created_by_fk FOREIGN KEY (tenant_id, created_by_membership_id)
        REFERENCES user_memberships (tenant_id, id),
    CONSTRAINT payroll_transfers_paid_by_fk FOREIGN KEY (tenant_id, paid_by_membership_id)
        REFERENCES user_memberships (tenant_id, id),
    CONSTRAINT payroll_transfers_cancelled_by_fk FOREIGN KEY (tenant_id, cancelled_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
CREATE INDEX payroll_transfers_run ON payroll_transfers (tenant_id, run_id);
CREATE UNIQUE INDEX payroll_transfers_form ON payroll_transfers (tenant_id, idempotency_key) WHERE idempotency_key IS NOT NULL;
COMMENT ON TABLE payroll_transfers IS
    'Tenant-owned. Salaries of a locked run that are paid together: prepared, paid or cancelled; never deleted (T-0261).';

-- (2) ---------------------------------------------------------------------------------------------------------------

CREATE TABLE payroll_transfer_people (
    id          uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id   uuid        NOT NULL REFERENCES tenants (id),
    transfer_id uuid        NOT NULL,
    -- The run of the payslip.
    run_id      uuid        NOT NULL,
    employee_id uuid        NOT NULL,
    -- The payslip when the transfer was made; no key, see (2) above.
    payslip_id  uuid        NOT NULL,
    -- Halalas: the whole net pay of the payslip (trigger).
    amount      bigint      NOT NULL CHECK (amount > 0),
    closed_at   timestamptz,
    closed_as   text        CHECK (closed_as IN ('CANCELLED', 'UNDONE', 'OWN_SALARY')),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, transfer_id, run_id, employee_id),
    CONSTRAINT payroll_transfer_people_closed CHECK ((closed_at IS NULL) = (closed_as IS NULL)),
    CONSTRAINT payroll_transfer_people_transfer_fk FOREIGN KEY (tenant_id, transfer_id)
        REFERENCES payroll_transfers (tenant_id, id),
    CONSTRAINT payroll_transfer_people_run_fk FOREIGN KEY (tenant_id, run_id)
        REFERENCES payroll_runs (tenant_id, id),
    CONSTRAINT payroll_transfer_people_employee_fk FOREIGN KEY (tenant_id, employee_id)
        REFERENCES employees (tenant_id, id)
);
-- One salary is in one live transfer at most.
CREATE UNIQUE INDEX payroll_transfer_people_open ON payroll_transfer_people (tenant_id, run_id, employee_id)
    WHERE closed_at IS NULL;
CREATE INDEX payroll_transfer_people_employee ON payroll_transfer_people (tenant_id, employee_id);
COMMENT ON TABLE payroll_transfer_people IS
    'Tenant-owned. The salaries of a transfer; closed when one leaves it, never deleted (T-0261).';

-- RLS and grants -----------------------------------------------------------------------------------------------------

ALTER TABLE payroll_transfers ENABLE ROW LEVEL SECURITY;
ALTER TABLE payroll_transfers FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON payroll_transfers
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
ALTER TABLE payroll_transfer_people ENABLE ROW LEVEL SECURITY;
ALTER TABLE payroll_transfer_people FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON payroll_transfer_people
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- Only the api makes and changes transfers. The worker writes places (0063) and reopens runs: the triggers below read both
-- tables and close a row of (2) with its rights. No DELETE for anybody.
GRANT SELECT ON payroll_transfers, payroll_transfer_people TO app_user, app_worker;
GRANT INSERT (tenant_id, number, run_id, way, state, recorded_singly, planned_on, paid_on, reference, reason, idempotency_key,
              request_hash, created_by_membership_id, paid_by_membership_id, paid_at)
    ON payroll_transfers TO app_user;
GRANT UPDATE (state, planned_on, paid_on, reference, reason, paid_by_membership_id, paid_at, cancelled_by_membership_id,
              cancelled_at, cancel_reason, file_exported_at, version)
    ON payroll_transfers TO app_user;
GRANT INSERT (tenant_id, transfer_id, run_id, employee_id, payslip_id, amount) ON payroll_transfer_people TO app_user;
GRANT UPDATE (closed_at, closed_as) ON payroll_transfer_people TO app_user, app_worker;

-- (3) ---------------------------------------------------------------------------------------------------------------

ALTER TABLE payroll_salary_places
    ADD COLUMN transfer_id uuid,
    DROP CONSTRAINT payroll_salary_places_payment;
ALTER TABLE payroll_salary_places
    -- As in 0057; the number of the bank may be missing for a whole transfer.
    ADD CONSTRAINT payroll_salary_places_payment CHECK (
        state NOT IN ('HANDED_OVER', 'RECEIVED', 'NOT_RECEIVED')
        OR (paid_on IS NOT NULL AND method IS NOT NULL
            AND (method = 'CASH' OR reference IS NOT NULL OR transfer_id IS NOT NULL)
            AND (method = 'BANK_TRANSFER' OR method_reason IS NOT NULL))),
    ADD CONSTRAINT payroll_salary_places_in_transfer CHECK (transfer_id IS NULL OR state <> 'CARRIED'),
    ADD CONSTRAINT payroll_salary_places_transfer_fk FOREIGN KEY (tenant_id, transfer_id, run_id, employee_id)
        REFERENCES payroll_transfer_people (tenant_id, transfer_id, run_id, employee_id);
CREATE INDEX payroll_salary_places_transfer ON payroll_salary_places (tenant_id, transfer_id) WHERE transfer_id IS NOT NULL;
COMMENT ON COLUMN payroll_salary_places.transfer_id IS
    'The transfer that paid it; NULL = recorded before there were transfers, or carried (T-0261).';
GRANT INSERT (transfer_id) ON payroll_salary_places TO app_user, app_worker;

-- The moves of a transfer ----------------------------------------------------------------------------------------------

CREATE FUNCTION payroll_transfers_check() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
DECLARE
    tracked boolean;
    moved   CONSTANT text[] := ARRAY['state', 'planned_on', 'paid_on', 'reference', 'reason', 'paid_by_membership_id', 'paid_at',
                                     'cancelled_by_membership_id', 'cancelled_at', 'cancel_reason', 'file_exported_at', 'version'];
    paid    CONSTANT text[] := ARRAY['state', 'cancelled_by_membership_id', 'cancelled_at', 'cancel_reason', 'version'];
BEGIN
    IF TG_OP = 'INSERT' THEN
        SELECT r.payments_tracked INTO tracked FROM payroll_runs r WHERE r.tenant_id = NEW.tenant_id AND r.id = NEW.run_id;
        -- No such run in this company: the foreign key (or RLS) refuses the row.
        IF FOUND AND NOT tracked THEN
            RAISE EXCEPTION 'a transfer is made only for a locked payroll run that is tracked' USING ERRCODE = '23514';
        END IF;
        IF NEW.state = 'CANCELLED' THEN
            RAISE EXCEPTION 'a transfer starts as prepared or paid' USING ERRCODE = '23514';
        END IF;
        RETURN NEW;
    END IF;
    IF NEW IS NOT DISTINCT FROM OLD THEN
        RETURN NEW;
    END IF;
    IF (to_jsonb(NEW) - moved) IS DISTINCT FROM (to_jsonb(OLD) - moved) OR OLD.state = 'CANCELLED' THEN
        RAISE EXCEPTION 'this of a transfer never changes' USING ERRCODE = '23514';
    END IF;
    -- A paid one is only cancelled: day, number and reason stay as they were written.
    IF OLD.state = 'PAID' AND (NEW.state <> 'CANCELLED' OR (to_jsonb(NEW) - paid) IS DISTINCT FROM (to_jsonb(OLD) - paid)) THEN
        RAISE EXCEPTION 'a paid transfer can only be cancelled' USING ERRCODE = '23514';
    END IF;
    IF NEW.state <> OLD.state AND NEW.version <> OLD.version + 1 OR NEW.version NOT IN (OLD.version, OLD.version + 1) THEN
        RAISE EXCEPTION 'the version of a transfer counts up with its state' USING ERRCODE = '23514';
    END IF;
    IF NEW.state = 'CANCELLED' AND (
           EXISTS (SELECT 1 FROM payroll_transfer_people p
                   WHERE p.tenant_id = NEW.tenant_id AND p.transfer_id = NEW.id AND p.closed_at IS NULL)
        OR EXISTS (SELECT 1 FROM payroll_salary_places s
                   WHERE s.tenant_id = NEW.tenant_id AND s.transfer_id = NEW.id AND s.closed_at IS NULL)) THEN
        RAISE EXCEPTION 'a transfer is cancelled after all of its salaries are free' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION payroll_transfers_check() FROM PUBLIC;
CREATE TRIGGER payroll_transfers_check BEFORE INSERT OR UPDATE ON payroll_transfers
    FOR EACH ROW EXECUTE FUNCTION payroll_transfers_check();

CREATE FUNCTION payroll_transfer_people_check() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
DECLARE
    net       bigint;
    slip      uuid;
    its_state text;
    made_now  boolean;
BEGIN
    SELECT t.state, t.created_at = now() INTO its_state, made_now
    FROM payroll_transfers t WHERE t.tenant_id = NEW.tenant_id AND t.id = NEW.transfer_id;
    -- No such transfer in this company: the foreign key (or RLS) refuses the row.
    IF NOT FOUND THEN
        RETURN NEW;
    END IF;
    IF TG_OP = 'UPDATE' THEN
        IF NEW IS NOT DISTINCT FROM OLD THEN
            RETURN NEW;
        END IF;
        IF OLD.closed_at IS NOT NULL OR NEW.closed_at IS NULL
           OR (to_jsonb(NEW) - ARRAY['closed_at', 'closed_as']) IS DISTINCT FROM (to_jsonb(OLD) - ARRAY['closed_at', 'closed_as']) THEN
            RAISE EXCEPTION 'a salary leaves a transfer once, and nothing else of it changes' USING ERRCODE = '23514';
        END IF;
        IF NEW.closed_as = 'OWN_SALARY' AND its_state <> 'PREPARED' OR NEW.closed_as = 'UNDONE' AND its_state <> 'PAID' THEN
            RAISE EXCEPTION 'a salary cannot leave a % transfer like this', its_state USING ERRCODE = '23514';
        END IF;
        RETURN NEW;
    END IF;
    SELECT p.id, p.net_amount INTO slip, net FROM payroll_payslips p
    WHERE p.tenant_id = NEW.tenant_id AND p.run_id = NEW.run_id AND p.employee_id = NEW.employee_id;
    IF NOT FOUND THEN
        -- A run or an employee that is not of this company: the foreign keys refuse the row.
        IF EXISTS (SELECT 1 FROM payroll_runs r JOIN employees e ON e.tenant_id = r.tenant_id
                   WHERE r.tenant_id = NEW.tenant_id AND r.id = NEW.run_id AND e.id = NEW.employee_id) THEN
            RAISE EXCEPTION 'a transfer has payslips only' USING ERRCODE = '23514';
        END IF;
        RETURN NEW;
    END IF;
    IF NOT made_now OR NEW.closed_at IS NOT NULL THEN
        RAISE EXCEPTION 'the salaries of a transfer are chosen when it is made' USING ERRCODE = '23514';
    END IF;
    IF slip <> NEW.payslip_id OR net <> NEW.amount THEN
        RAISE EXCEPTION 'a salary is paid whole: the amount is the net pay of the payslip' USING ERRCODE = '23514';
    END IF;
    -- Paid already, in a transfer or before there were any. A carried one waits for the run of this transfer.
    IF EXISTS (SELECT 1 FROM payroll_salary_places s WHERE s.tenant_id = NEW.tenant_id AND s.run_id = NEW.run_id
                 AND s.employee_id = NEW.employee_id AND s.closed_at IS NULL AND s.state <> 'CARRIED') THEN
        RAISE EXCEPTION 'this salary is paid already' USING ERRCODE = '23505';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION payroll_transfer_people_check() FROM PUBLIC;
CREATE TRIGGER payroll_transfer_people_check BEFORE INSERT OR UPDATE ON payroll_transfer_people
    FOR EACH ROW EXECUTE FUNCTION payroll_transfer_people_check();

CREATE FUNCTION payroll_salary_places_of_transfer() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
DECLARE
    holder uuid;
BEGIN
    IF TG_OP = 'UPDATE' THEN
        -- Its payment was taken back alone. A cancelling closes the rows of its people first.
        UPDATE payroll_transfer_people AS p SET closed_at = clock_timestamp(), closed_as = 'UNDONE'
        WHERE p.tenant_id = NEW.tenant_id AND p.transfer_id = NEW.transfer_id AND p.run_id = NEW.run_id
          AND p.employee_id = NEW.employee_id AND p.closed_at IS NULL;
        RETURN NULL;
    END IF;
    SELECT p.transfer_id INTO holder FROM payroll_transfer_people p
    WHERE p.tenant_id = NEW.tenant_id AND p.run_id = NEW.run_id AND p.employee_id = NEW.employee_id AND p.closed_at IS NULL;
    -- Neither: recorded without a transfer, or a foreign one that the foreign key refuses.
    IF holder IS NULL AND NOT EXISTS (
        SELECT 1 FROM payroll_transfer_people p WHERE p.tenant_id = NEW.tenant_id AND p.transfer_id = NEW.transfer_id
          AND p.run_id = NEW.run_id AND p.employee_id = NEW.employee_id) THEN
        RETURN NEW;
    END IF;
    IF NEW.transfer_id IS DISTINCT FROM holder OR NOT EXISTS (
        SELECT 1 FROM payroll_transfers t WHERE t.tenant_id = NEW.tenant_id AND t.id = holder AND t.state = 'PAID') THEN
        RAISE EXCEPTION 'a salary of a transfer is paid with that transfer' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION payroll_salary_places_of_transfer() FROM PUBLIC;
-- After payroll_salary_places_check (by name).
CREATE TRIGGER payroll_salary_places_of_transfer BEFORE INSERT ON payroll_salary_places
    FOR EACH ROW EXECUTE FUNCTION payroll_salary_places_of_transfer();
CREATE TRIGGER payroll_salary_places_undone AFTER UPDATE OF closed_at ON payroll_salary_places
    FOR EACH ROW WHEN (OLD.closed_at IS NULL AND NEW.closed_at IS NOT NULL AND NEW.transfer_id IS NOT NULL)
    EXECUTE FUNCTION payroll_salary_places_of_transfer();

-- (4) ---------------------------------------------------------------------------------------------------------------

CREATE FUNCTION payroll_runs_in_transfer() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF EXISTS (SELECT 1 FROM payroll_transfer_people p
               WHERE p.tenant_id = OLD.tenant_id AND p.run_id = OLD.id AND p.closed_at IS NULL)
       OR EXISTS (SELECT 1 FROM payroll_transfers t
                  WHERE t.tenant_id = OLD.tenant_id AND t.run_id = OLD.id AND t.state = 'PREPARED') THEN
        RAISE EXCEPTION 'a payroll run with a live transfer cannot be reopened' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION payroll_runs_in_transfer() FROM PUBLIC;
CREATE TRIGGER payroll_runs_in_transfer BEFORE UPDATE OF status ON payroll_runs
    FOR EACH ROW WHEN (OLD.status = 'LOCKED' AND NEW.status <> 'LOCKED')
    EXECUTE FUNCTION payroll_runs_in_transfer();
