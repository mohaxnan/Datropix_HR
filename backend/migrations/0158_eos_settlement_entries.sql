-- 0158 — T-0290 S-G: additions, deductions, edited amounts and remarks on a draft settlement.
--
-- (1) eos_settlements: `additions_total` and `deductions_total`, the sums of (2); the rule of the net counts them, and a sent settlement
--     cannot change them. `award_amount` and `leave_encashment` stay the amounts that are PAID: with an edit in force they are the edited
--     ones, and the calculated ones stand in `calculation`.
-- (2) eos_settlement_entries (new): one addition or deduction somebody added by hand. `code` is an item of the payroll list; its names
--     are kept as they were.
-- (3) eos_settlement_edits (new): every time somebody set the award, the leave balance or the Art. 77 compensation by hand, or went back
--     to the calculated amount (`amount` NULL). The last row of a part is in force. Written once, never changed or deleted.
-- (4) eos_settlement_remarks (new): remarks of HR beside the settlement. They move no amount. Files of (2) and (4) are in `files`.
-- (2) to (4) are written only while the settlement is a DRAFT (triggers).
--
-- Expand only. Every settlement that exists keeps its amounts to the halala: both sums are 0 and there is no edit. The release before
-- neither reads nor writes the new columns and tables. If it recalculates a draft that has an addition or deduction, its net does not
-- meet the new rule and the statement is refused: no wrong amount is stored. A draft with an edit only would get the calculated amount
-- back; the next calculation of this release puts the edit in force again. Rollback: cancel drafts with entries or edits, then drop the
-- tables, the columns and restore the rule and function of 0118.
--
-- Written by claude-backend (card T-0290 S-G; 0158 given by claude-orch: 0148 to 0159 belong to open branches, so the gapless test stays
-- red until they merge), claude-db sign-off pending.

-- (1) ---------------------------------------------------------------------------------------------------------------

ALTER TABLE eos_settlements
    ADD COLUMN additions_total  bigint NOT NULL DEFAULT 0,
    ADD COLUMN deductions_total bigint NOT NULL DEFAULT 0,
    -- 50 entries of at most 100000000000.
    ADD CONSTRAINT eos_settlements_additions_total CHECK (additions_total BETWEEN 0 AND 5000000000000),
    ADD CONSTRAINT eos_settlements_deductions_total CHECK (deductions_total BETWEEN 0 AND 5000000000000),
    DROP CONSTRAINT eos_settlements_net_check,
    ADD CONSTRAINT eos_settlements_net_check
        CHECK (net_amount = award_amount + leave_encashment + notice_pay + compensation + additions_total
                            - loan_deduction - custody_deduction - notice_owed - deductions_total);

-- As 0118, with the two sums among the amounts that freeze.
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
            NEW.notice_and_compensation_confirmed, NEW.contract_compensation,
            NEW.additions_total, NEW.deductions_total)
           IS DISTINCT FROM
           (OLD.employee_id, OLD.termination_type, OLD.last_working_day, OLD.service_days, OLD.wage_base,
            OLD.award_amount, OLD.leave_encashment, OLD.loan_deduction, OLD.net_amount, OLD.calculation,
            OLD.custody_deduction, OLD.custody_charges, OLD.custody_override_reason,
            OLD.notice_pay, OLD.notice_owed, OLD.compensation, OLD.notice_owed_confirmed,
            OLD.notice_and_compensation_confirmed, OLD.contract_compensation,
            OLD.additions_total, OLD.deductions_total) THEN
        RAISE EXCEPTION 'a submitted settlement cannot change its amounts' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION eos_settlements_check_status() FROM PUBLIC;

GRANT INSERT (additions_total, deductions_total) ON eos_settlements TO app_user, app_worker;
GRANT UPDATE (additions_total, deductions_total) ON eos_settlements TO app_user, app_worker;

-- What hangs on a settlement changes only while it is a DRAFT. The module holds the row lock of the settlement while it writes.
CREATE FUNCTION eos_settlement_parts_of_draft() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
DECLARE
    state text;
BEGIN
    SELECT s.status INTO state FROM eos_settlements AS s
     WHERE s.tenant_id = COALESCE(NEW.tenant_id, OLD.tenant_id)
       AND s.id = COALESCE(NEW.settlement_id, OLD.settlement_id) FOR SHARE;
    -- No such settlement in this company: the foreign key refuses the row.
    IF FOUND AND state <> 'DRAFT' THEN
        RAISE EXCEPTION 'only a draft settlement takes this change' USING ERRCODE = '23514';
    END IF;
    RETURN NULL;
END
$fn$;
REVOKE ALL ON FUNCTION eos_settlement_parts_of_draft() FROM PUBLIC;

-- (2) ---------------------------------------------------------------------------------------------------------------

CREATE TABLE eos_settlement_entries (
    id                       uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                uuid        NOT NULL REFERENCES tenants (id),
    settlement_id            uuid        NOT NULL,
    kind                     text        NOT NULL CHECK (kind IN ('ADDITION', 'DEDUCTION')),
    code                     text        NOT NULL CHECK (code ~ '^[A-Z][A-Z0-9_]{0,30}$'),
    name_ar                  text        NOT NULL CHECK (char_length(name_ar) BETWEEN 1 AND 100),
    name_en                  text        CHECK (char_length(name_en) BETWEEN 1 AND 100),
    -- Halalas; the kind gives the direction.
    amount                   bigint      NOT NULL CHECK (amount BETWEEN 1 AND 100000000000),
    -- Free text by HR: stays under RLS, never logged or audited.
    note                     text        CHECK (char_length(note) BETWEEN 1 AND 500),
    version                  integer     NOT NULL DEFAULT 1 CHECK (version >= 1),
    -- One per opened form of the client: the same save sent again changes nothing.
    idempotency_key          uuid        NOT NULL,
    created_by_membership_id uuid        NOT NULL,
    created_at               timestamptz NOT NULL DEFAULT clock_timestamp(),
    UNIQUE (tenant_id, id),
    CONSTRAINT eos_settlement_entries_key UNIQUE (tenant_id, idempotency_key),
    CONSTRAINT eos_settlement_entries_settlement_fk FOREIGN KEY (tenant_id, settlement_id)
        REFERENCES eos_settlements (tenant_id, id),
    CONSTRAINT eos_settlement_entries_created_by_fk FOREIGN KEY (tenant_id, created_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
CREATE INDEX eos_settlement_entries_settlement ON eos_settlement_entries (tenant_id, settlement_id, created_at);
COMMENT ON TABLE eos_settlement_entries IS
    'Tenant-owned. Additions and deductions added by hand to an end-of-service settlement while it is a draft (T-0290).';
CREATE TRIGGER eos_settlement_entries_of_draft AFTER INSERT OR UPDATE OR DELETE ON eos_settlement_entries
    FOR EACH ROW EXECUTE FUNCTION eos_settlement_parts_of_draft();

ALTER TABLE eos_settlement_entries ENABLE ROW LEVEL SECURITY;
ALTER TABLE eos_settlement_entries FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON eos_settlement_entries
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
GRANT SELECT, DELETE ON eos_settlement_entries TO app_user;
GRANT INSERT (tenant_id, settlement_id, kind, code, name_ar, name_en, amount, note, idempotency_key, created_by_membership_id)
    ON eos_settlement_entries TO app_user;
GRANT UPDATE (amount, note, version) ON eos_settlement_entries TO app_user;
-- The worker recalculates drafts of exit cases and applies the decision.
GRANT SELECT ON eos_settlement_entries TO app_worker;

-- (3) ---------------------------------------------------------------------------------------------------------------

CREATE TABLE eos_settlement_edits (
    id                       uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                uuid        NOT NULL REFERENCES tenants (id),
    settlement_id            uuid        NOT NULL,
    part                     text        NOT NULL CHECK (part IN ('AWARD', 'LEAVE', 'COMPENSATION')),
    -- Halalas: what was calculated at that moment.
    calculated               bigint      NOT NULL CHECK (calculated BETWEEN 0 AND 100000000000),
    -- NULL = back to the calculated amount.
    amount                   bigint      CHECK (amount BETWEEN 0 AND 100000000000),
    -- Free text by HR: stays under RLS, never logged or audited. The compensation of the contract is typed without one.
    reason                   text        CHECK (char_length(reason) BETWEEN 10 AND 500),
    edited_by_membership_id  uuid        NOT NULL,
    -- Not the start of the transaction: a save may have waited for another one.
    edited_at                timestamptz NOT NULL DEFAULT clock_timestamp(),
    UNIQUE (tenant_id, id),
    CONSTRAINT eos_settlement_edits_reason CHECK (part = 'COMPENSATION' OR reason IS NOT NULL),
    CONSTRAINT eos_settlement_edits_settlement_fk FOREIGN KEY (tenant_id, settlement_id)
        REFERENCES eos_settlements (tenant_id, id),
    CONSTRAINT eos_settlement_edits_edited_by_fk FOREIGN KEY (tenant_id, edited_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
CREATE INDEX eos_settlement_edits_settlement ON eos_settlement_edits (tenant_id, settlement_id, part, edited_at);
COMMENT ON TABLE eos_settlement_edits IS
    'Tenant-owned. Every amount of an end-of-service settlement set by hand, with what was calculated and why; append-only (T-0290).';
CREATE TRIGGER eos_settlement_edits_of_draft AFTER INSERT ON eos_settlement_edits
    FOR EACH ROW EXECUTE FUNCTION eos_settlement_parts_of_draft();

ALTER TABLE eos_settlement_edits ENABLE ROW LEVEL SECURITY;
ALTER TABLE eos_settlement_edits FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON eos_settlement_edits
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
GRANT SELECT ON eos_settlement_edits TO app_user, app_worker;
GRANT INSERT (tenant_id, settlement_id, part, calculated, amount, reason, edited_by_membership_id)
    ON eos_settlement_edits TO app_user;

-- (4) ---------------------------------------------------------------------------------------------------------------

CREATE TABLE eos_settlement_remarks (
    id                       uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                uuid        NOT NULL REFERENCES tenants (id),
    settlement_id            uuid        NOT NULL,
    -- Free text by HR: stays under RLS, never logged or audited.
    body                     text        NOT NULL CHECK (char_length(body) BETWEEN 1 AND 1000),
    version                  integer     NOT NULL DEFAULT 1 CHECK (version >= 1),
    idempotency_key          uuid        NOT NULL,
    created_by_membership_id uuid        NOT NULL,
    created_at               timestamptz NOT NULL DEFAULT clock_timestamp(),
    UNIQUE (tenant_id, id),
    CONSTRAINT eos_settlement_remarks_key UNIQUE (tenant_id, idempotency_key),
    CONSTRAINT eos_settlement_remarks_settlement_fk FOREIGN KEY (tenant_id, settlement_id)
        REFERENCES eos_settlements (tenant_id, id),
    CONSTRAINT eos_settlement_remarks_created_by_fk FOREIGN KEY (tenant_id, created_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
CREATE INDEX eos_settlement_remarks_settlement ON eos_settlement_remarks (tenant_id, settlement_id, created_at);
COMMENT ON TABLE eos_settlement_remarks IS
    'Tenant-owned. Remarks of HR on an end-of-service settlement, written while it is a draft (T-0290).';
CREATE TRIGGER eos_settlement_remarks_of_draft AFTER INSERT OR UPDATE OR DELETE ON eos_settlement_remarks
    FOR EACH ROW EXECUTE FUNCTION eos_settlement_parts_of_draft();

ALTER TABLE eos_settlement_remarks ENABLE ROW LEVEL SECURITY;
ALTER TABLE eos_settlement_remarks FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON eos_settlement_remarks
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
GRANT SELECT, DELETE ON eos_settlement_remarks TO app_user;
GRANT SELECT ON eos_settlement_remarks TO app_worker;
GRANT INSERT (tenant_id, settlement_id, body, idempotency_key, created_by_membership_id) ON eos_settlement_remarks TO app_user;
GRANT UPDATE (body, version) ON eos_settlement_remarks TO app_user;
