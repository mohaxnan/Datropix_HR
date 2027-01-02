-- 0181 — T-0290 (q1150-3): a settlement pays approved trips and flight tickets by their request, and an addition keeps its payout way.
--
-- (1) eos_settlement_entries: `payment_way` of an ADDITION. IN_RUN: with the settlement, in `additions_total`. OUTSIDE_RUN: by hand beside
--     it, recorded and in no total, as in a payroll run. NULL for a deduction, and for an addition from before this file: with the settlement.
-- (2) eos_settlement_requests (new): which request an addition pays (a trip in payroll_trips, a ticket request in
--     payroll_ticket_requests). The link stands here and not in those tables; no foreign key, for it names a row of one of two tables:
--     the module locks that row and looks at it before it writes. Neither table lets a runtime role delete a row.
--     One request stands in one settlement at a time. Deleting the addition deletes the row; cancelling the settlement sets
--     `released_at` (trigger), whoever cancels it, and the request is free again.
--
-- Expand only: no stored amount changes. The release before neither reads nor writes the new column and table. While both run, the
-- release before counts an addition OUTSIDE_RUN in the sum when it recalculates a draft, and a payroll run of it still takes a request
-- that a settlement has: api and worker are both on this release before either is used. Rollback: delete these additions of drafts, then
-- drop the trigger, the table, its functions and the column; lost is which request an addition paid.
--
-- Written by claude-backend (card T-0290; 0181 given by claude-orch: the numbers before it belong to open branches, so the gapless test
-- stays red until they merge), claude-db sign-off pending.

-- (1) ---------------------------------------------------------------------------------------------------------------

ALTER TABLE eos_settlement_entries
    ADD COLUMN payment_way text,
    ADD CONSTRAINT eos_settlement_entries_payment_way CHECK (
        payment_way IS NULL OR (kind = 'ADDITION' AND payment_way IN ('IN_RUN', 'OUTSIDE_RUN')));
GRANT INSERT (payment_way) ON eos_settlement_entries TO app_user;
GRANT UPDATE (payment_way) ON eos_settlement_entries TO app_user;

-- (2) ---------------------------------------------------------------------------------------------------------------

CREATE TABLE eos_settlement_requests (
    id            uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id     uuid        NOT NULL REFERENCES tenants (id),
    settlement_id uuid        NOT NULL,
    entry_id      uuid        NOT NULL,
    request_kind  text        NOT NULL CHECK (request_kind IN ('BUSINESS_TRIP', 'FLIGHT_TICKET')),
    request_id    uuid        NOT NULL,
    -- The days of the trip, or of the year of the tickets, as they were.
    first_day     date        NOT NULL,
    last_day      date        NOT NULL,
    created_at    timestamptz NOT NULL DEFAULT clock_timestamp(),
    -- The settlement was cancelled.
    released_at   timestamptz,
    UNIQUE (tenant_id, id),
    CONSTRAINT eos_settlement_requests_entry UNIQUE (tenant_id, entry_id),
    CONSTRAINT eos_settlement_requests_days CHECK (last_day >= first_day),
    CONSTRAINT eos_settlement_requests_settlement_fk FOREIGN KEY (tenant_id, settlement_id)
        REFERENCES eos_settlements (tenant_id, id),
    CONSTRAINT eos_settlement_requests_entry_fk FOREIGN KEY (tenant_id, entry_id)
        REFERENCES eos_settlement_entries (tenant_id, id)
);
CREATE UNIQUE INDEX eos_settlement_requests_once ON eos_settlement_requests (tenant_id, request_kind, request_id)
    WHERE released_at IS NULL;
CREATE INDEX eos_settlement_requests_settlement ON eos_settlement_requests (tenant_id, settlement_id);
COMMENT ON TABLE eos_settlement_requests IS
    'Tenant-owned. The approved trip or ticket request that an addition of an end-of-service settlement pays (T-0290).';
CREATE TRIGGER eos_settlement_requests_of_draft AFTER INSERT OR DELETE ON eos_settlement_requests
    FOR EACH ROW EXECUTE FUNCTION eos_settlement_parts_of_draft();

-- The entry is an addition of the same settlement.
CREATE FUNCTION eos_settlement_requests_check_entry() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF EXISTS (SELECT 1 FROM eos_settlement_entries AS e
                WHERE e.tenant_id = NEW.tenant_id AND e.id = NEW.entry_id
                  AND (e.settlement_id <> NEW.settlement_id OR e.kind <> 'ADDITION')) THEN
        RAISE EXCEPTION 'a request is paid by an addition of its own settlement' USING ERRCODE = '23514';
    END IF;
    RETURN NULL;
END
$fn$;
REVOKE ALL ON FUNCTION eos_settlement_requests_check_entry() FROM PUBLIC;
CREATE TRIGGER eos_settlement_requests_check_entry AFTER INSERT ON eos_settlement_requests
    FOR EACH ROW EXECUTE FUNCTION eos_settlement_requests_check_entry();

-- Released once, and only by a cancelled settlement.
CREATE FUNCTION eos_settlement_requests_check_release() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF OLD.released_at IS NOT NULL OR NEW.released_at IS NULL OR NOT EXISTS (
           SELECT 1 FROM eos_settlements AS s
            WHERE s.tenant_id = NEW.tenant_id AND s.id = NEW.settlement_id AND s.status = 'CANCELLED') THEN
        RAISE EXCEPTION 'only a cancelled settlement releases a request, once' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION eos_settlement_requests_check_release() FROM PUBLIC;
CREATE TRIGGER eos_settlement_requests_check_release BEFORE UPDATE ON eos_settlement_requests
    FOR EACH ROW EXECUTE FUNCTION eos_settlement_requests_check_release();

CREATE FUNCTION eos_settlements_release_requests() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    UPDATE eos_settlement_requests SET released_at = clock_timestamp()
     WHERE tenant_id = NEW.tenant_id AND settlement_id = NEW.id AND released_at IS NULL;
    RETURN NULL;
END
$fn$;
REVOKE ALL ON FUNCTION eos_settlements_release_requests() FROM PUBLIC;
CREATE TRIGGER eos_settlements_release_requests AFTER UPDATE OF status ON eos_settlements
    FOR EACH ROW WHEN (NEW.status = 'CANCELLED' AND OLD.status <> 'CANCELLED')
    EXECUTE FUNCTION eos_settlements_release_requests();

ALTER TABLE eos_settlement_requests ENABLE ROW LEVEL SECURITY;
ALTER TABLE eos_settlement_requests FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON eos_settlement_requests
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
-- The worker asks for it when it calculates runs, and cancels the draft of a cancelled exit case.
GRANT SELECT ON eos_settlement_requests TO app_user, app_worker;
GRANT INSERT (tenant_id, settlement_id, entry_id, request_kind, request_id, first_day, last_day) ON eos_settlement_requests TO app_user;
GRANT DELETE ON eos_settlement_requests TO app_user;
GRANT UPDATE (released_at) ON eos_settlement_requests TO app_user, app_worker;
