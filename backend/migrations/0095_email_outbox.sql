-- 0095 — T-0173 slice 2: notice e-mails are sent — the outbox, its once-per-notice items, and the suppressed addresses.
--
-- (1) email_outbox         one mail to one member: why (NOTICE / DIGEST / TEST), the count per notice kind, the state
--                          of its delivery (QUEUED -> SENDING -> SENT / FAILED / OUTCOME_UNKNOWN, or SKIPPED /
--                          SUPPRESSED without a connection), the attempts and the next one, the result as a code and the
--                          SMTP reply code. NO address, NO subject, NO body and NO server reply text are stored: the mail
--                          is rebuilt from the codes, and the address is read live through `alerts_member_email` (0092).
-- (2) email_outbox_items   which notification went into which mail. UNIQUE (tenant_id, notification_id): at most one mail
--                          per notification, also after a worker restart (card E2).
-- (3) email_suppressions   members the system no longer mails: the server refused the MAILBOX for good (5xx to RCPT
--                          with enhanced status 5.1.x / 5.2.1 only, s752-1;
--                          `address_sha256` = SHA-256 of the lower-cased address, so a new login e-mail lifts it: the
--                          row no longer matches), or HR marked the member (no hash: the api never reads addresses). HR
--                          clears it.
--
-- Works with the code of the release before it: three new tables, nothing else changes. Stored are ids, codes and
-- counts, and the address only as an unsalted SHA-256: that hash is PSEUDONYMOUS PERSONAL DATA (PDPL), not anonymous
-- (a known address can be hashed and compared). A keyed hash (HMAC) is follow-up s752-2 on T-0116.
--
-- Written by claude-backend (card T-0173 S2; number 0095 by claude-orch decision after 0093 / 0094), claude-db
-- sign-off.

-- (1) -------------------------------------------------------------------------------------------

CREATE TABLE email_outbox (
    id               uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id        uuid        NOT NULL REFERENCES tenants (id),
    membership_id    uuid        NOT NULL,
    purpose          text        NOT NULL CHECK (purpose IN ('NOTICE', 'DIGEST', 'TEST')),
    -- {"APPROVAL_WAITING": 3, ...}: notice kind codes and counts only.
    kind_counts      jsonb       NOT NULL DEFAULT '{}'::jsonb
                                 CHECK (jsonb_typeof(kind_counts) = 'object' AND octet_length(kind_counts::text) <= 1024),
    -- The notice a one-notice mail links to (an id, not personal data).
    notification_id  uuid,
    -- Set when the mail is built (the person's language, else the company's).
    language         text        CHECK (language IN ('AR', 'EN')),
    status           text        NOT NULL DEFAULT 'QUEUED'
                                 CHECK (status IN ('QUEUED', 'SENDING', 'SENT', 'FAILED', 'OUTCOME_UNKNOWN', 'SKIPPED',
                                                   'SUPPRESSED')),
    attempts         smallint    NOT NULL DEFAULT 0 CHECK (attempts BETWEEN 0 AND 20),
    next_attempt_at  timestamptz,
    -- When the worker started talking to the server (a SENDING row older than the limit is OUTCOME_UNKNOWN).
    sending_since    timestamptz,
    last_result      text        CHECK (last_result ~ '^[A-Z0-9_]{1,40}$'),
    smtp_code        smallint    CHECK (smtp_code BETWEEN 200 AND 599),
    -- HR pressed "send again" on that mail (one resend per mail).
    resent_from      uuid,
    created_at       timestamptz NOT NULL DEFAULT now(),
    sent_at          timestamptz,
    UNIQUE (tenant_id, id),
    CONSTRAINT email_outbox_sent_at CHECK (status <> 'SENT' OR sent_at IS NOT NULL),
    CONSTRAINT email_outbox_membership_fk FOREIGN KEY (tenant_id, membership_id)
        REFERENCES user_memberships (tenant_id, id),
    CONSTRAINT email_outbox_resent_from_fk FOREIGN KEY (tenant_id, resent_from)
        REFERENCES email_outbox (tenant_id, id)
);
-- The log: newest first.
CREATE INDEX email_outbox_log ON email_outbox (tenant_id, created_at DESC, id DESC);
-- The collector's sweeps (rows not finished yet).
CREATE INDEX email_outbox_open ON email_outbox (tenant_id, status) WHERE status IN ('QUEUED', 'SENDING');
CREATE UNIQUE INDEX email_outbox_one_resend ON email_outbox (tenant_id, resent_from) WHERE resent_from IS NOT NULL;
COMMENT ON TABLE email_outbox IS
    'Tenant-owned. One notice e-mail to one member and its delivery state; codes only, no address or text (T-0173).';

ALTER TABLE email_outbox ENABLE ROW LEVEL SECURITY;
ALTER TABLE email_outbox FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON email_outbox
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- The api reads the log and writes a test mail or a resend; the worker writes the collected mails and every delivery
-- state. Both roles get the same INSERT columns: the composite-FK probes of the isolation suite run as both.
GRANT SELECT ON email_outbox TO app_user, app_worker;
GRANT INSERT (tenant_id, membership_id, purpose, kind_counts, notification_id, resent_from, next_attempt_at)
    ON email_outbox TO app_user, app_worker;
GRANT UPDATE (language, status, attempts, next_attempt_at, sending_since, last_result, smtp_code, sent_at)
    ON email_outbox TO app_worker;

-- (2) -------------------------------------------------------------------------------------------

CREATE TABLE email_outbox_items (
    id               uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id        uuid        NOT NULL REFERENCES tenants (id),
    outbox_id        uuid        NOT NULL,
    notification_id  uuid        NOT NULL,
    created_at       timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT email_outbox_items_once UNIQUE (tenant_id, notification_id),
    CONSTRAINT email_outbox_items_outbox_fk FOREIGN KEY (tenant_id, outbox_id)
        REFERENCES email_outbox (tenant_id, id),
    CONSTRAINT email_outbox_items_notification_fk FOREIGN KEY (tenant_id, notification_id)
        REFERENCES notifications (tenant_id, id)
);
CREATE INDEX email_outbox_items_outbox ON email_outbox_items (tenant_id, outbox_id);
COMMENT ON TABLE email_outbox_items IS
    'Tenant-owned. The notifications of one notice e-mail; at most one e-mail per notification (T-0173).';

ALTER TABLE email_outbox_items ENABLE ROW LEVEL SECURITY;
ALTER TABLE email_outbox_items FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON email_outbox_items
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- Written once, never changed. Only the worker's collector writes items; app_user holds INSERT only so the isolation
-- suites' positive control and FK probes run for both runtime roles (as user_invites, 0011). No api path writes them.
GRANT SELECT ON email_outbox_items TO app_user, app_worker;
GRANT INSERT (tenant_id, outbox_id, notification_id) ON email_outbox_items TO app_user, app_worker;

-- (3) -------------------------------------------------------------------------------------------

CREATE TABLE email_suppressions (
    id                        uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                 uuid        NOT NULL REFERENCES tenants (id),
    membership_id             uuid        NOT NULL,
    reason                    text        NOT NULL CHECK (reason IN ('PERMANENT_REFUSAL', 'HR_MARKED')),
    address_sha256            bytea       CHECK (octet_length(address_sha256) = 32),
    created_at                timestamptz NOT NULL DEFAULT now(),
    cleared_at                timestamptz,
    -- Who cleared it (the audit row says the same); no FK: an id kept for the record.
    cleared_by_membership_id  uuid,
    UNIQUE (tenant_id, id),
    CONSTRAINT email_suppressions_refusal_hash CHECK (reason = 'HR_MARKED' OR address_sha256 IS NOT NULL),
    CONSTRAINT email_suppressions_cleared CHECK ((cleared_at IS NULL) = (cleared_by_membership_id IS NULL)),
    CONSTRAINT email_suppressions_membership_fk FOREIGN KEY (tenant_id, membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
-- One open refusal per member and address (HR_MARKED rows have no hash; the api writes one at most).
CREATE UNIQUE INDEX email_suppressions_open ON email_suppressions (tenant_id, membership_id, reason, address_sha256)
    WHERE cleared_at IS NULL;
COMMENT ON TABLE email_suppressions IS
    'Tenant-owned. Members not mailed any more (a permanent refusal of the address, or marked by HR) (T-0173).';

ALTER TABLE email_suppressions ENABLE ROW LEVEL SECURITY;
ALTER TABLE email_suppressions FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON email_suppressions
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- The api lists, marks (HR_MARKED) and clears; the worker records a permanent refusal and never changes a row. Same
-- INSERT columns for both roles (isolation FK probes).
GRANT SELECT ON email_suppressions TO app_user, app_worker;
GRANT INSERT (tenant_id, membership_id, reason, address_sha256) ON email_suppressions TO app_user, app_worker;
GRANT UPDATE (cleared_at, cleared_by_membership_id) ON email_suppressions TO app_user;
