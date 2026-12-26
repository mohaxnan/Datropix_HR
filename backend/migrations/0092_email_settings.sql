-- 0092 — T-0173 slice 1: notifications also by e-mail — the company's mail server, each person's choices, and the
-- one door that hands a member's login e-mail to the worker.
--
-- (1) email_preferences   one member's choices: mail language (NULL = the company's), INSTANT / DAILY / WEEKLY / OFF,
--                         optional kinds he muted. No row = the defaults.
-- (2) email_transports    the company's own SMTP server (one row per company): host, port, TLS mode, user, sender
--                         address and names, reply-to, the state of the last test, and the hourly test counter. The
--                         PASSWORD IS NOT HERE: it is a tenant secret (`alerts.smtp.password`, tenant_secrets 0014).
-- (3) alerts_member_email the lower-cased login e-mail of an ACTIVE member of the CURRENT tenant whose user is active;
--                         NULL otherwise. SECURITY DEFINER, EXECUTE for app_worker ONLY: only the worker reads
--                         addresses (it sends the mail); the api never does.
-- (4) permission catalog  `alerts.email.manage`.
--
-- Works with the code of the release before it: two new tables, one new function, one catalog row; nothing else
-- changes. No personal data is stored here: the address is read live through the door at send time.
--
-- Written by claude-backend (card T-0173 S1; number 0092 reserved by claude-orch after 0090 = PR #720 and 0091 = PR #723),
-- claude-db sign-off; the door also needs claude-security (SYSTEM_FUNCTIONS.md rule).

-- (1) -------------------------------------------------------------------------------------------

CREATE TABLE email_preferences (
    id              uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       uuid        NOT NULL REFERENCES tenants (id),
    membership_id   uuid        NOT NULL,
    language        text        CHECK (language IN ('AR', 'EN')),
    mode            text        NOT NULL DEFAULT 'INSTANT' CHECK (mode IN ('INSTANT', 'DAILY', 'WEEKLY', 'OFF')),
    muted_kinds     text[]      NOT NULL DEFAULT '{}' CHECK (cardinality(muted_kinds) <= 20),
    updated_at      timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT email_preferences_one UNIQUE (tenant_id, membership_id),
    CONSTRAINT email_preferences_membership_fk FOREIGN KEY (tenant_id, membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
CREATE TRIGGER email_preferences_updated_at BEFORE UPDATE ON email_preferences
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE email_preferences IS
    'Tenant-owned. A member''s e-mail choices (language, mode, muted optional kinds); no row = defaults (T-0173).';

ALTER TABLE email_preferences ENABLE ROW LEVEL SECURITY;
ALTER TABLE email_preferences FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON email_preferences
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- The api writes them (the person's own choices); the worker reads them. Both roles get the same rights: the
-- composite-FK probes of the isolation suite run as both.
GRANT SELECT ON email_preferences TO app_user, app_worker;
GRANT INSERT (tenant_id, membership_id, language, mode, muted_kinds) ON email_preferences TO app_user, app_worker;
GRANT UPDATE (language, mode, muted_kinds) ON email_preferences TO app_user, app_worker;

-- (2) -------------------------------------------------------------------------------------------

CREATE TABLE email_transports (
    id                 uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id          uuid        NOT NULL REFERENCES tenants (id),
    host               text        NOT NULL CHECK (char_length(host) BETWEEN 1 AND 253),
    port               integer     NOT NULL CHECK (port IN (25, 465, 587, 2525)),
    security           text        NOT NULL CHECK (security IN ('STARTTLS', 'TLS')),
    username           text        CHECK (char_length(username) BETWEEN 1 AND 254),
    from_address       text        NOT NULL CHECK (char_length(from_address) BETWEEN 3 AND 254),
    from_name_ar       text        CHECK (char_length(from_name_ar) BETWEEN 1 AND 100),
    from_name_en       text        CHECK (char_length(from_name_en) BETWEEN 1 AND 100),
    reply_to           text        CHECK (char_length(reply_to) BETWEEN 3 AND 254),
    -- A password is stored in the secret store (written in the same transaction as this mark).
    password_set       boolean     NOT NULL DEFAULT false,
    transport_state    text        NOT NULL DEFAULT 'UNTESTED'
                                   CHECK (transport_state IN ('UNTESTED', 'OK', 'AUTH_FAILED', 'UNREACHABLE')),
    verified_at        timestamptz,
    -- Test mails: at most 5 an hour per company (a fixed window that starts with the first test of the hour).
    test_window_start  timestamptz,
    test_count         smallint    NOT NULL DEFAULT 0 CHECK (test_count BETWEEN 0 AND 100),
    updated_at         timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT email_transports_one UNIQUE (tenant_id)
);
CREATE TRIGGER email_transports_updated_at BEFORE UPDATE ON email_transports
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE email_transports IS
    'Tenant-owned. The company''s own SMTP server for notice e-mails; the password is a tenant secret (T-0173).';

ALTER TABLE email_transports ENABLE ROW LEVEL SECURITY;
ALTER TABLE email_transports FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON email_transports
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- The api saves and removes the server and counts test mails; the worker only records the result of a send.
GRANT SELECT, DELETE ON email_transports TO app_user;
GRANT INSERT (tenant_id, host, port, security, username, from_address, from_name_ar, from_name_en, reply_to,
              password_set)
    ON email_transports TO app_user;
GRANT UPDATE (host, port, security, username, from_address, from_name_ar, from_name_en, reply_to, password_set,
              transport_state,
              verified_at, test_window_start, test_count)
    ON email_transports TO app_user;
GRANT SELECT ON email_transports TO app_worker;
GRANT UPDATE (transport_state, verified_at) ON email_transports TO app_worker;

-- (3) -------------------------------------------------------------------------------------------

-- The address a notice e-mail goes to. Only for the tenant of the caller's transaction (`app.tenant_id`, set by
-- every TenantTx): another company's membership, a suspended member, a pre-hire membership (0090 kind 'prehire': not
-- an employee yet, no notices), a disabled user or no tenant at all give NULL,
-- never an error, so the caller cannot tell them apart. Reads user_memberships through its 0003 `definer_read`
-- policy, so the tenant filter below is what keeps the companies apart; users through the 0011 column grant (email,
-- status).
CREATE FUNCTION alerts_member_email(p_membership_id uuid)
RETURNS text
LANGUAGE sql STABLE SECURITY DEFINER
SET search_path = pg_catalog, public, pg_temp
AS $fn$
    SELECT lower(u.email)
    FROM public.user_memberships AS m
    JOIN public.users AS u ON u.id = m.user_id
    WHERE m.id = p_membership_id
      AND m.tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid
      AND m.status = 'active'
      AND m.kind = 'member'
      AND u.status = 'active';
$fn$;
SELECT migration_assign_definer('alerts_member_email(uuid)', ARRAY['app_worker']);

-- (4) -------------------------------------------------------------------------------------------

INSERT INTO permissions (code, module, description)
VALUES ('alerts.email.manage', 'alerts', 'Configure the company''s email sending and read its log')
ON CONFLICT (code) DO NOTHING;
