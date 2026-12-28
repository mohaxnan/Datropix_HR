-- 0123 — T-0152 (q917-1): a wrong record of a settlement payment is reversed, and the right one recorded after it.
--
-- (1) eos_settlement_payment_reversals   one row per reversed payment: which one, why (required), who, when. The payment
--                         row itself is never changed or deleted (0118 stays as it is), and neither is a reversal. A
--                         payment is LIVE while no reversal names it.
-- (2) eos_settlement_payments   `replaces_reversal_id`: NULL on the first payment of a settlement; a later one names the
--                         reversal that made room for it. The key "one payment per settlement" (0118) becomes "one
--                         payment per settlement and reversal", NULLs equal. So a settlement has one first payment, each
--                         reversal lets in exactly one more, and each payment is reversed at most once: payments <=
--                         reversals + 1, which is at most ONE live payment. Unique keys and foreign keys hold that by
--                         themselves, also for two transactions at the same moment; no trigger counts rows and no row
--                         carries a state that could be wrong.
--
-- A reversal corrects the RECORD. It moves no money, does not reopen the settlement and touches no loan and no custody
-- item: those are settled when the settlement is CONFIRMED, not when it is paid.
--
-- Existing rows: every payment stays and is live; nothing is written to them (the new column is NULL).
-- With the release before it, while both run: that code records a first payment as before (it never names the new
-- column) and refuses a second one with ALREADY_PAID, also after a reversal: only the new code records the replacement.
-- It does not know reversals: on a settlement that has one it still shows a payment, the reversed one or the new one.
-- The same is true after going back to that release. Nothing is stored wrongly by it.
-- Locks: the table of settlement payments is locked for the short time its key is replaced (one row per paid leaver).
--
-- Written by claude-backend (card T-0152; 0123 given by claude-orch), claude-db sign-off pending.

-- The reversal names its payment together with the settlement, so the two can never disagree.
ALTER TABLE eos_settlement_payments
    ADD CONSTRAINT eos_settlement_payments_of_settlement UNIQUE (tenant_id, settlement_id, id);

-- (1) ---------------------------------------------------------------------------------------------------------------

CREATE TABLE eos_settlement_payment_reversals (
    id                         uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                  uuid        NOT NULL REFERENCES tenants (id),
    settlement_id              uuid        NOT NULL,
    payment_id                 uuid        NOT NULL,
    -- Free text by HR: under RLS, never logged, never in an audit row or a notice.
    reason                     text        NOT NULL CHECK (char_length(reason) BETWEEN 10 AND 300),
    -- One per opened form of the client: the same save sent again changes nothing.
    idempotency_key            uuid        NOT NULL,
    reversed_by_membership_id  uuid        NOT NULL,
    -- Not the start of the transaction: a save may have waited for another one.
    reversed_at                timestamptz NOT NULL DEFAULT clock_timestamp(),
    UNIQUE (tenant_id, id),
    CONSTRAINT eos_settlement_payment_reversals_of_settlement UNIQUE (tenant_id, settlement_id, id),
    -- A payment is reversed once.
    CONSTRAINT eos_settlement_payment_reversals_one_per_payment UNIQUE (tenant_id, payment_id),
    CONSTRAINT eos_settlement_payment_reversals_key UNIQUE (tenant_id, idempotency_key),
    CONSTRAINT eos_settlement_payment_reversals_payment_fk FOREIGN KEY (tenant_id, settlement_id, payment_id)
        REFERENCES eos_settlement_payments (tenant_id, settlement_id, id),
    CONSTRAINT eos_settlement_payment_reversals_reversed_by_fk FOREIGN KEY (tenant_id, reversed_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
COMMENT ON TABLE eos_settlement_payment_reversals IS
    'Tenant-owned. A wrong record of a settlement payment, taken back with its reason; never changed or deleted (T-0152).';

-- No role is granted UPDATE or DELETE; the owner is held to the same line (the function of 0118).
CREATE TRIGGER eos_settlement_payment_reversals_frozen BEFORE UPDATE ON eos_settlement_payment_reversals
    FOR EACH ROW EXECUTE FUNCTION eos_settlement_payments_frozen();

ALTER TABLE eos_settlement_payment_reversals ENABLE ROW LEVEL SECURITY;
ALTER TABLE eos_settlement_payment_reversals FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON eos_settlement_payment_reversals
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- No UPDATE, no DELETE; both runtime roles, as eos_settlement_payments (0118). Only the API reverses a payment.
GRANT SELECT ON eos_settlement_payment_reversals TO app_user, app_worker;
GRANT INSERT (tenant_id, settlement_id, payment_id, reason, idempotency_key, reversed_by_membership_id)
    ON eos_settlement_payment_reversals TO app_user, app_worker;

-- (2) ---------------------------------------------------------------------------------------------------------------

ALTER TABLE eos_settlement_payments
    ADD COLUMN replaces_reversal_id uuid,
    ADD CONSTRAINT eos_settlement_payments_replaces_fk FOREIGN KEY (tenant_id, settlement_id, replaces_reversal_id)
        REFERENCES eos_settlement_payment_reversals (tenant_id, settlement_id, id),
    DROP CONSTRAINT eos_settlement_payments_one_per_settlement,
    ADD CONSTRAINT eos_settlement_payments_one_live
        UNIQUE NULLS NOT DISTINCT (tenant_id, settlement_id, replaces_reversal_id);
COMMENT ON TABLE eos_settlement_payments IS
    'Tenant-owned. The recorded payments of a CONFIRMED end-of-service settlement, at most one not reversed; never changed or deleted (T-0152).';

GRANT INSERT (replaces_reversal_id) ON eos_settlement_payments TO app_user, app_worker;
