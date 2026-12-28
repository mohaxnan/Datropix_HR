-- 0118 — T-0152 slice 2: the final settlement carries the notice and Art. 77 lines, its one payment is recorded, and
-- the day a notice is given stops counting as a day of notice.
--
-- (1) eos_settlements     three money lines (halalas, 0 on every existing row, so no existing net changes):
--                         `notice_pay` (Art. 76, owed to the worker), `notice_owed` (Art. 76, the worker's debt, deducted)
--                         and `compensation` (Art. 77). What HR said about them: `notice_owed_confirmed` (the debt is set
--                         off against the dues only after HR confirmed it), `notice_and_compensation_confirmed` (both the
--                         Art. 76 and the Art. 77 line on one settlement) and `contract_compensation` (the amount the
--                         contract fixes, typed by HR, instead of the computed one).
--                         net = award + leave + notice_pay + compensation - loans - custody - notice_owed.
--                         All of them are frozen with the other amounts once the settlement is sent.
-- (2) eos_settlement_payments   the payment of a CONFIRMED settlement, recorded by a person after the money left; the
--                         system sends nothing. One per settlement, for its whole net, never changed, never deleted. The
--                         method, reference and reason follow the salary payments of 0056.
--
-- (3) exit_cases          the day a notice is given is no longer a day of notice: `notice_given_days` =
--                         `last_working_day - notice_date` (it was that + 1, at least 1). The 0074 CHECK
--                         `notice_given_days >= 1` is found by its definition and replaced by `>= 0` (told on the last
--                         working day = 0 days given). Rows: every case that is not finished (DRAFT, IN_PROGRESS) and
--                         holds exactly the old count gets the new one, its version raised by one (the 0074 trigger
--                         stays as it is and demands it) and one history row (CHANGED, actor = the system). COMPLETED
--                         and CANCELLED cases keep what they were closed with (the trigger refuses any change of them).
--                         No settlement row is written: a DRAFT reads the corrected case at its next calculation
--                         (always before it is sent); a settlement past DRAFT is frozen and stays as it was confirmed.
--                         Both tables are under NO FORCE for these statements only (the 0033 pattern; FORCE RLS would
--                         hide every row from the migrator) and FORCE is restored in the same transaction.
-- (4) resignation_requests (0115)   the same rule for the employee's own request: `notice_given_days` =
--                         `last_working_day - requested_on`. The CHECK `notice_given_days >= 1` is found by its
--                         definition and replaced by `>= 0` (leaving today = 0 days given; the code now stores 0 there).
--                         Rows: only a request still PENDING that holds exactly the old count, and whose shortfall
--                         is the one that count gives, gets the new count and the shortfall that follows from it
--                         (`greatest(required - given, 0)`), so required, given and shortfall stay consistent.
--                         Decided requests (APPROVED, REJECTED, WITHDRAWN, CANCELLED) keep what was decided on. The
--                         0115 trigger guards status and employee only and is untouched.
--                         The approval request of such a PENDING request carries the same two numbers as facts
--                         (`facts.notice_given_days`, `facts.notice_shortfall_days`: what the approver reads, what a
--                         resubmission selects its chain by, what a task rule reads after the decision). They are
--                         moved with it, for an approval request still open (IN_APPROVAL, RETURNED) only, so the
--                         request and its facts say the same. The chain and steps already chosen for it are NOT
--                         chosen again: a request that was exactly on time and is now one day short stays on the
--                         chain it was sent on. Same NO FORCE / FORCE pattern, same transaction.
--
-- Expand only for (1) and (2): the code of the release before it never names the new columns (they default to 0 /
-- false) and no settlement row is written or changed. One thing that code can no longer do while both run: recalculate
-- a DRAFT that already carries an exit line written by the new code. Its UPDATE sets a net without the new lines, the
-- net CHECK refuses it (23514) and the request fails with a server error; nothing is stored and no amount is lost. The
-- new code recalculates that DRAFT as usual.
-- (3) with the release before it, for the short time both run: that code still stores the old count (+ 1, never 0),
-- which the relaxed CHECK accepts; a case it creates or changes after this migration keeps the old count until the new
-- code changes that case again (every change recalculates it). A client that read a corrected case before the
-- migration sends the old version and gets 409 STALE_VERSION once, then reads it again.
-- (4) with the release before it: the same; it stores + 1 (never 0), which the relaxed CHECK accepts.
--
-- Written by claude-backend (card T-0152 slice 2; 0118 given by claude-orch, 0114 to 0117 belong to other cards),
-- claude-db sign-off pending.

-- (1) ---------------------------------------------------------------------------------------------------------------

ALTER TABLE eos_settlements
    ADD COLUMN notice_pay    bigint  NOT NULL DEFAULT 0,
    ADD COLUMN notice_owed   bigint  NOT NULL DEFAULT 0,
    ADD COLUMN compensation  bigint  NOT NULL DEFAULT 0,
    ADD COLUMN notice_owed_confirmed              boolean NOT NULL DEFAULT false,
    ADD COLUMN notice_and_compensation_confirmed  boolean NOT NULL DEFAULT false,
    -- NULL = the law's amount is computed.
    ADD COLUMN contract_compensation              bigint,
    ADD CONSTRAINT eos_settlements_notice_pay CHECK (notice_pay BETWEEN 0 AND 100000000000),
    ADD CONSTRAINT eos_settlements_notice_owed CHECK (notice_owed BETWEEN 0 AND 100000000000),
    ADD CONSTRAINT eos_settlements_compensation CHECK (compensation BETWEEN 0 AND 100000000000),
    ADD CONSTRAINT eos_settlements_contract_compensation CHECK (contract_compensation BETWEEN 1 AND 100000000000),
    -- Only one side owes the notice.
    ADD CONSTRAINT eos_settlements_one_notice_side CHECK (notice_pay = 0 OR notice_owed = 0),
    -- The worker's notice debt is never deducted without HR's explicit confirmation.
    ADD CONSTRAINT eos_settlements_notice_owed_confirmed CHECK (notice_owed = 0 OR notice_owed_confirmed);

-- The net check of 0024 (`eos_settlements_net_check`): found by its definition, not by its name.
DO $do$
DECLARE
    found text;
BEGIN
    SELECT conname INTO STRICT found FROM pg_constraint
     WHERE conrelid = 'public.eos_settlements'::regclass AND contype = 'c'
       AND pg_get_constraintdef(oid) LIKE '%net_amount = %custody_deduction%';
    EXECUTE format('ALTER TABLE public.eos_settlements DROP CONSTRAINT %I', found);
END
$do$;
ALTER TABLE eos_settlements
    ADD CONSTRAINT eos_settlements_net_check
        CHECK (net_amount = award_amount + leave_encashment + notice_pay + compensation
                            - loan_deduction - custody_deduction - notice_owed);

-- Same state machine as 0021 / 0024; the new lines and what HR said about them are frozen with the amounts.
CREATE OR REPLACE FUNCTION eos_settlements_check_status() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF OLD.status IN ('CONFIRMED', 'CANCELLED') THEN
        RAISE EXCEPTION 'a % settlement cannot change', OLD.status USING ERRCODE = '23514';
    END IF;
    IF NEW.status IS DISTINCT FROM OLD.status AND NOT (
           (OLD.status = 'DRAFT' AND NEW.status IN ('PENDING_APPROVAL', 'CANCELLED'))
        OR (OLD.status = 'PENDING_APPROVAL' AND NEW.status IN ('CONFIRMED', 'DRAFT'))) THEN
        RAISE EXCEPTION 'settlement status cannot move from % to %', OLD.status, NEW.status USING ERRCODE = '23514';
    END IF;
    IF OLD.status <> 'DRAFT'
       AND (NEW.employee_id, NEW.termination_type, NEW.last_working_day, NEW.service_days, NEW.wage_base,
            NEW.award_amount, NEW.leave_encashment, NEW.loan_deduction, NEW.net_amount, NEW.calculation,
            NEW.custody_deduction, NEW.custody_charges, NEW.custody_override_reason,
            NEW.notice_pay, NEW.notice_owed, NEW.compensation, NEW.notice_owed_confirmed,
            NEW.notice_and_compensation_confirmed, NEW.contract_compensation)
           IS DISTINCT FROM
           (OLD.employee_id, OLD.termination_type, OLD.last_working_day, OLD.service_days, OLD.wage_base,
            OLD.award_amount, OLD.leave_encashment, OLD.loan_deduction, OLD.net_amount, OLD.calculation,
            OLD.custody_deduction, OLD.custody_charges, OLD.custody_override_reason,
            OLD.notice_pay, OLD.notice_owed, OLD.compensation, OLD.notice_owed_confirmed,
            OLD.notice_and_compensation_confirmed, OLD.contract_compensation) THEN
        RAISE EXCEPTION 'a submitted settlement cannot change its amounts' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION eos_settlements_check_status() FROM PUBLIC;

GRANT INSERT (notice_pay, notice_owed, compensation, notice_owed_confirmed, notice_and_compensation_confirmed,
              contract_compensation)
    ON eos_settlements TO app_user, app_worker;
GRANT UPDATE (notice_pay, notice_owed, compensation, notice_owed_confirmed, notice_and_compensation_confirmed,
              contract_compensation)
    ON eos_settlements TO app_user, app_worker;

-- (2) ---------------------------------------------------------------------------------------------------------------

CREATE TABLE eos_settlement_payments (
    id                         uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                  uuid        NOT NULL REFERENCES tenants (id),
    settlement_id              uuid        NOT NULL,
    -- Halalas: the whole net of the settlement (trigger), never a part of it.
    amount                     bigint      NOT NULL CHECK (amount > 0),
    paid_on                    date        NOT NULL,
    method                     text        NOT NULL CHECK (method IN ('BANK_TRANSFER', 'CASH', 'CHEQUE')),
    -- Free text by HR: under RLS, never logged, never in an audit row or a notice.
    reference                  text        CHECK (char_length(reference) BETWEEN 1 AND 60),
    method_reason              text        CHECK (char_length(method_reason) BETWEEN 10 AND 300),
    -- Who received it when not the worker (the heirs): free text by HR, as above.
    payee_note                 text        CHECK (char_length(payee_note) BETWEEN 1 AND 300),
    -- One per opened form of the client: the same save sent again changes nothing.
    idempotency_key            uuid,
    recorded_by_membership_id  uuid        NOT NULL,
    -- Not the start of the transaction: a save may have waited for another one.
    recorded_at                timestamptz NOT NULL DEFAULT clock_timestamp(),
    UNIQUE (tenant_id, id),
    -- One payment per settlement, ever.
    CONSTRAINT eos_settlement_payments_one_per_settlement UNIQUE (tenant_id, settlement_id),
    -- As a salary payment (0056): a reference for a transfer and a cheque, a reason when not by bank.
    CONSTRAINT eos_settlement_payments_method CHECK (
        (method = 'CASH' OR reference IS NOT NULL)
        AND (method = 'BANK_TRANSFER' OR method_reason IS NOT NULL)),
    CONSTRAINT eos_settlement_payments_settlement_fk FOREIGN KEY (tenant_id, settlement_id)
        REFERENCES eos_settlements (tenant_id, id),
    CONSTRAINT eos_settlement_payments_recorded_by_fk FOREIGN KEY (tenant_id, recorded_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
CREATE UNIQUE INDEX eos_settlement_payments_key ON eos_settlement_payments (tenant_id, idempotency_key)
    WHERE idempotency_key IS NOT NULL;
COMMENT ON TABLE eos_settlement_payments IS
    'Tenant-owned. The one recorded payment of a CONFIRMED end-of-service settlement; never changed or deleted (T-0152).';

-- Set by the database, not only by the service: no code path records a payment of a settlement nobody confirmed, or of
-- another amount than its net. A CONFIRMED settlement never changes (0021), so what is checked here stays true.
-- AFTER the insert, so a settlement made by the same statement is seen too (a BEFORE trigger would not see it).
CREATE FUNCTION eos_settlement_payments_check() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
DECLARE
    state text;
    net   bigint;
BEGIN
    SELECT s.status, s.net_amount INTO state, net FROM eos_settlements s
     WHERE s.tenant_id = NEW.tenant_id AND s.id = NEW.settlement_id;
    -- No such settlement in this company: the foreign key refuses the row.
    IF FOUND AND state <> 'CONFIRMED' THEN
        RAISE EXCEPTION 'a payment is recorded only for a CONFIRMED settlement' USING ERRCODE = '23514';
    END IF;
    IF FOUND AND net <> NEW.amount THEN
        RAISE EXCEPTION 'a settlement is paid whole: the amount is its net' USING ERRCODE = '23514';
    END IF;
    RETURN NULL;
END
$fn$;
REVOKE ALL ON FUNCTION eos_settlement_payments_check() FROM PUBLIC;
CREATE TRIGGER eos_settlement_payments_check AFTER INSERT ON eos_settlement_payments
    FOR EACH ROW EXECUTE FUNCTION eos_settlement_payments_check();

-- No role is granted UPDATE or DELETE; the owner is held to the same line.
CREATE FUNCTION eos_settlement_payments_frozen() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF NEW IS NOT DISTINCT FROM OLD THEN
        RETURN NEW;
    END IF;
    RAISE EXCEPTION 'a recorded settlement payment never changes' USING ERRCODE = '23514';
END
$fn$;
REVOKE ALL ON FUNCTION eos_settlement_payments_frozen() FROM PUBLIC;
CREATE TRIGGER eos_settlement_payments_frozen BEFORE UPDATE ON eos_settlement_payments
    FOR EACH ROW EXECUTE FUNCTION eos_settlement_payments_frozen();

-- RLS ---------------------------------------------------------------------------------------------------------------

ALTER TABLE eos_settlement_payments ENABLE ROW LEVEL SECURITY;
ALTER TABLE eos_settlement_payments FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON eos_settlement_payments
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- Grants ------------------------------------------------------------------------------------------------------------
-- No UPDATE, no DELETE. Both runtime roles, as the other eos tables (the isolation suite probes the keys as each of
-- them); only the API records a payment.

GRANT SELECT ON eos_settlement_payments TO app_user, app_worker;
GRANT INSERT (tenant_id, settlement_id, amount, paid_on, method, reference, method_reason, payee_note, idempotency_key,
              recorded_by_membership_id)
    ON eos_settlement_payments TO app_user, app_worker;

-- (3) ---------------------------------------------------------------------------------------------------------------

-- 0074's inline CHECK `notice_given_days >= 1`: found by its definition, not by the generated name.
DO $do$
DECLARE
    found text;
BEGIN
    SELECT conname INTO STRICT found FROM pg_constraint
     WHERE conrelid = 'public.exit_cases'::regclass AND contype = 'c'
       AND pg_get_constraintdef(oid) LIKE '%notice_given_days >= 1%';
    EXECUTE format('ALTER TABLE public.exit_cases DROP CONSTRAINT %I', found);
END
$do$;
ALTER TABLE exit_cases
    ADD CONSTRAINT exit_cases_notice_given_days_check CHECK (notice_given_days >= 0);

ALTER TABLE exit_cases NO FORCE ROW LEVEL SECURITY;
ALTER TABLE exit_case_events NO FORCE ROW LEVEL SECURITY;

DO $do$
DECLARE
    fixed bigint;
BEGIN
    WITH corrected AS (
        UPDATE exit_cases
           SET notice_given_days = last_working_day - notice_date, version = version + 1
         WHERE status IN ('DRAFT', 'IN_PROGRESS')
           AND notice_given_days = last_working_day - notice_date + 1
        RETURNING tenant_id, id, notice_given_days
    )
    INSERT INTO exit_case_events (tenant_id, case_id, kind, changes)
    SELECT tenant_id, id, 'CHANGED',
           jsonb_build_object('notice_given_days',
                              jsonb_build_object('from', notice_given_days + 1, 'to', notice_given_days))
      FROM corrected;
    GET DIAGNOSTICS fixed = ROW_COUNT;
    RAISE NOTICE '0118: open exit cases whose notice days no longer count the day of the notice: %', fixed;
END
$do$;

ALTER TABLE exit_case_events FORCE ROW LEVEL SECURITY;
ALTER TABLE exit_cases FORCE ROW LEVEL SECURITY;

-- (4) ---------------------------------------------------------------------------------------------------------------

DO $do$
DECLARE
    found name;
BEGIN
    SELECT conname INTO STRICT found
      FROM pg_constraint
     WHERE conrelid = 'resignation_requests'::regclass
       AND contype = 'c'
       AND pg_get_constraintdef(oid) LIKE '%notice_given_days >= 1%';
    EXECUTE format('ALTER TABLE resignation_requests DROP CONSTRAINT %I', found);
END
$do$;
ALTER TABLE resignation_requests
    ADD CONSTRAINT resignation_requests_notice_given_days_check CHECK (notice_given_days >= 0);

ALTER TABLE resignation_requests NO FORCE ROW LEVEL SECURITY;
ALTER TABLE approval_requests NO FORCE ROW LEVEL SECURITY;

DO $do$
DECLARE
    fixed bigint;
BEGIN
    WITH corrected AS (
        UPDATE resignation_requests
           SET notice_given_days = last_working_day - requested_on,
               notice_shortfall_days = greatest(notice_required_days - (last_working_day - requested_on), 0)
         WHERE status = 'PENDING'
           AND notice_given_days = last_working_day - requested_on + 1
           AND notice_shortfall_days = greatest(notice_required_days - notice_given_days, 0)
        RETURNING tenant_id, approval_request_id, notice_given_days, notice_shortfall_days
    )
    UPDATE approval_requests a
       SET facts = a.facts || jsonb_build_object('notice_given_days', c.notice_given_days,
                                                 'notice_shortfall_days', c.notice_shortfall_days)
      FROM corrected c
     WHERE a.tenant_id = c.tenant_id
       AND a.id = c.approval_request_id
       AND a.status IN ('IN_APPROVAL', 'RETURNED')
       AND a.facts ? 'notice_given_days';
    GET DIAGNOSTICS fixed = ROW_COUNT;
    RAISE NOTICE '0118: open resignation requests whose approval facts were moved with their notice days: %', fixed;
END
$do$;

ALTER TABLE approval_requests FORCE ROW LEVEL SECURITY;
ALTER TABLE resignation_requests FORCE ROW LEVEL SECURITY;
