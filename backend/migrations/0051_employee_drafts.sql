-- 0051 — T-0210 slice 3: a person who is not entered completely yet.
--
-- Works with the code of the release before it: one new table, no row is written.
--
-- A draft is NOT an employee. It stands in its own table, so nothing that reads `employees` (payroll, lists, reports,
-- alerts, headcount) can meet one. Its whole content (names, identity numbers, IBAN, pay) is ONE ciphertext bound to the row
-- (ADR-0013), without a blind index: nobody searches by it. It ends 30 days after it was last saved and is then deleted, not
-- archived.
--
-- Written by claude-backend (card T-0210; 0051 given by claude-orch), claude-db sign-off pending.

CREATE TABLE employee_drafts (
    id                        uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                 uuid        NOT NULL REFERENCES tenants (id),
    created_by_membership_id  uuid        NOT NULL,
    -- +1 on every save; a save with an old version is refused.
    version                   integer     NOT NULL DEFAULT 1 CHECK (version >= 1),
    -- NULL only between the insert and the first seal, in one transaction.
    payload_enc               bytea       CHECK (octet_length(payload_enc) BETWEEN 29 AND 32768),
    expires_at                timestamptz NOT NULL DEFAULT now() + interval '30 days' CHECK (isfinite(expires_at)),
    created_at                timestamptz NOT NULL DEFAULT now(),
    updated_at                timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT employee_drafts_created_by_fk
        FOREIGN KEY (tenant_id, created_by_membership_id) REFERENCES user_memberships (tenant_id, id)
);
CREATE INDEX employee_drafts_expiry ON employee_drafts (tenant_id, expires_at);
CREATE TRIGGER employee_drafts_updated_at BEFORE UPDATE ON employee_drafts
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE employee_drafts IS
    'Tenant-owned. Half-entered people, not employees; content field-encrypted, deleted 30 days after the last save (T-0210, ADR-0013).';

ALTER TABLE employee_drafts ENABLE ROW LEVEL SECURITY;
ALTER TABLE employee_drafts FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON employee_drafts
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

GRANT SELECT ON employee_drafts TO app_user, app_worker;
GRANT INSERT (tenant_id, created_by_membership_id) ON employee_drafts TO app_user, app_worker;
GRANT UPDATE (payload_enc, version, expires_at) ON employee_drafts TO app_user, app_worker;
GRANT DELETE ON employee_drafts TO app_user, app_worker;
