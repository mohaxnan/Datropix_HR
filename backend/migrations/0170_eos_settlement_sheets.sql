-- 0170 — T-0290 S-SHEET: the attendance of the last days of a leaver, reviewed for his settlement.
--
-- eos_settlement_sheets (new): one row per request. PENDING when it is asked for; then CONFIRMED (the last working day and the days it
--   was confirmed for) or DISMISSED (a reason). A decided row never changes; after a dismissal, or when a confirmed day changed, the
--   next request is a new row. At most one waits per settlement.
--   `days`: day -> digest (sha256) of what was recorded, so a later change shows. No punch, minute or kind of leave is stored here.
--   `handed_to_membership_id`: who may decide it because nobody but the leaver could.
-- It is written while the settlement is a DRAFT or waits for its approval (trigger). It moves no amount and confirms no day for pay:
-- that stays with time_sheets.
--
-- Expand only: one new empty table, no permission (asked for with eos.settlement.manage, decided with time.sheet.confirm), no change
-- of a stored settlement. The release before neither reads nor writes it: it sends settlements without the condition, as today.
-- Rollback: drop the table and the two functions; lost is who reviewed what.
--
-- Written by claude-backend (card T-0290 S-SHEET; 0170 given by claude-orch: the numbers before it belong to open branches, so the
-- gapless test stays red until they merge), claude-db sign-off pending.

CREATE TABLE eos_settlement_sheets (
    id                       uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                uuid        NOT NULL REFERENCES tenants (id),
    settlement_id            uuid        NOT NULL,
    state                    text        NOT NULL DEFAULT 'PENDING' CHECK (state IN ('PENDING', 'CONFIRMED', 'DISMISSED')),
    asked_by_membership_id   uuid        NOT NULL,
    -- Not the start of the transaction: it may have waited for another one.
    asked_at                 timestamptz NOT NULL DEFAULT clock_timestamp(),
    handed_to_membership_id  uuid,
    decided_by_membership_id uuid,
    decided_at               timestamptz,
    last_day                 date,
    days                     jsonb,
    -- Free text by HR: stays under RLS, never logged or audited.
    reason                   text        CHECK (char_length(reason) BETWEEN 3 AND 500),
    UNIQUE (tenant_id, id),
    CONSTRAINT eos_settlement_sheets_decided CHECK (
        (state = 'PENDING') = (decided_at IS NULL) AND (decided_at IS NULL) = (decided_by_membership_id IS NULL)),
    CONSTRAINT eos_settlement_sheets_confirmed CHECK (
        (state = 'CONFIRMED') = (last_day IS NOT NULL) AND (last_day IS NULL) = (days IS NULL)),
    CONSTRAINT eos_settlement_sheets_days CHECK (days IS NULL OR jsonb_typeof(days) = 'object'),
    CONSTRAINT eos_settlement_sheets_reason CHECK ((state = 'DISMISSED') = (reason IS NOT NULL)),
    CONSTRAINT eos_settlement_sheets_settlement_fk FOREIGN KEY (tenant_id, settlement_id)
        REFERENCES eos_settlements (tenant_id, id),
    CONSTRAINT eos_settlement_sheets_asked_by_fk FOREIGN KEY (tenant_id, asked_by_membership_id)
        REFERENCES user_memberships (tenant_id, id),
    CONSTRAINT eos_settlement_sheets_handed_to_fk FOREIGN KEY (tenant_id, handed_to_membership_id)
        REFERENCES user_memberships (tenant_id, id),
    CONSTRAINT eos_settlement_sheets_decided_by_fk FOREIGN KEY (tenant_id, decided_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
-- The newest request of a settlement, also for the filter of the list.
CREATE INDEX eos_settlement_sheets_settlement ON eos_settlement_sheets (tenant_id, settlement_id, asked_at DESC, id DESC);
CREATE UNIQUE INDEX eos_settlement_sheets_one_waits ON eos_settlement_sheets (tenant_id, settlement_id) WHERE state = 'PENDING';
COMMENT ON TABLE eos_settlement_sheets IS
    'Tenant-owned. Requests to review the attendance of the last days of a leaver before his settlement, and what became of them (T-0290).';

-- The module holds the row lock of the settlement while it writes.
CREATE FUNCTION eos_settlement_sheets_while_open() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
DECLARE
    status text;
BEGIN
    SELECT s.status INTO status FROM eos_settlements AS s
     WHERE s.tenant_id = NEW.tenant_id AND s.id = NEW.settlement_id FOR SHARE;
    -- No such settlement in this company: the foreign key refuses the row.
    IF FOUND AND status NOT IN ('DRAFT', 'PENDING_APPROVAL') THEN
        RAISE EXCEPTION 'a decided settlement takes no attendance sheet' USING ERRCODE = '23514';
    END IF;
    RETURN NULL;
END
$fn$;
REVOKE ALL ON FUNCTION eos_settlement_sheets_while_open() FROM PUBLIC;
CREATE TRIGGER eos_settlement_sheets_while_open AFTER INSERT OR UPDATE ON eos_settlement_sheets
    FOR EACH ROW EXECUTE FUNCTION eos_settlement_sheets_while_open();

CREATE FUNCTION eos_settlement_sheets_decided_once() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF OLD.state <> 'PENDING' THEN
        RAISE EXCEPTION 'a decided attendance sheet of a settlement never changes' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION eos_settlement_sheets_decided_once() FROM PUBLIC;
CREATE TRIGGER eos_settlement_sheets_decided_once BEFORE UPDATE ON eos_settlement_sheets
    FOR EACH ROW EXECUTE FUNCTION eos_settlement_sheets_decided_once();

ALTER TABLE eos_settlement_sheets ENABLE ROW LEVEL SECURITY;
ALTER TABLE eos_settlement_sheets FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON eos_settlement_sheets
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
-- The worker reads settlements when it applies a decision.
GRANT SELECT ON eos_settlement_sheets TO app_user, app_worker;
GRANT INSERT (tenant_id, settlement_id, asked_by_membership_id) ON eos_settlement_sheets TO app_user;
GRANT UPDATE (state, handed_to_membership_id, decided_by_membership_id, decided_at, last_day, days, reason)
    ON eos_settlement_sheets TO app_user;
