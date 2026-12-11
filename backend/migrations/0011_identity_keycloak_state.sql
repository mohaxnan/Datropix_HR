-- T-0091 (reduced by ADR-0017) · Phase 2 schema B, part 1: the identity state that stays ours once
-- Keycloak owns credentials, MFA, lockout and reset (ADR-0017 D7; ADR-0002 A2 where not superseded).
-- Part 2 (0012) adds the SECURITY DEFINER doors that read and write it.
--
-- Global (ADR-0002 A1.1 allow-list; no tenant_id, no RLS, NO grant of any kind to app_user /
-- app_worker; read and written only through the 0012 doors, which run as app_definer):
--   users (changed)          + (kc_issuer, kc_subject) link to the Keycloak account, set once (D4.1);
--                            password_hash made nullable and unreadable (its DROP is a follow-up, see
--                            the T-0091 card); mfa_enabled is now a mirror of Keycloak (D5)
--   tenants (new column)     mfa_required: the tenant MFA policy (A2.3 "MFA rule", D5)
--   sessions (new columns)   authenticated_at (= ID-token auth_time), mfa_verified (from the checked
--                            acr), idle timeout fields (AC-S1/S4), kc_sid (back-channel logout, D2.11)
--   auth_login_states        OIDC login state (ADR-0016 D6.2 shape, ADR-0017 D2.4): state hash,
--                            browser binding hash, nonce + PKCE verifier (<= 10 min), single use
--   auth_backchannel_jti     replay cache of back-channel logout_token `jti` values (D2.11), hashed
--   auth_idp_event_marks     event-feed high-water mark per (issuer, feed) (D2.12)
--   auth_security_events     our pre-tenant security events (AC-A6), 90 days, no account MAC (D7)
-- Tenant-owned:
--   user_invites             full tenant-table pattern; only the pre-auth lookup and the acceptance
--                            cross the tenant line (0012 doors, `definer_read` policy below)
--
-- Not built (superseded by ADR-0017 D7, Keycloak features): TOTP seed / replay columns, recovery
-- codes, login tickets, reset tokens, throttle counters, platform data keys.
-- No column here holds a Keycloak token, an authorization code, a plaintext state or invite token,
-- a password or an OTP value (KC-9; tests/identity_schema.rs pins every column).

-- users -----------------------------------------------------------------------------------------

-- The database generates user ids (0007 S3; A2.3 Input rule): the accept door never takes one.
ALTER TABLE users ALTER COLUMN id SET DEFAULT gen_random_uuid();

-- Superseded (ADR-0017 D7, A2.1): Keycloak keeps password hashes. Step 1 of "made nullable then
-- dropped": nothing writes it any more and app_definer can no longer read it (column grants below).
ALTER TABLE users ALTER COLUMN password_hash DROP NOT NULL;
-- Data minimisation until the DROP (security N1): nothing reads the column any more.
UPDATE users SET password_hash = NULL WHERE password_hash IS NOT NULL;

ALTER TABLE users
    -- The realm issuer exactly as the ID token's `iss` (D2.3) and the Keycloak `sub`. Never the e-mail.
    ADD COLUMN kc_issuer  text CHECK (char_length(kc_issuer) BETWEEN 8 AND 300),
    ADD COLUMN kc_subject text CHECK (char_length(kc_subject) BETWEEN 1 AND 255),
    ADD CONSTRAINT users_kc_link_pair CHECK ((kc_issuer IS NULL) = (kc_subject IS NULL)),
    ADD CONSTRAINT users_kc_link_unique UNIQUE (kc_issuer, kc_subject);

COMMENT ON COLUMN users.mfa_enabled IS
    'Mirror of "this user has an OTP credential in Keycloak" (ADR-0017 D5). Written only by auth_idp_event_apply.';
COMMENT ON COLUMN users.password_hash IS
    'Superseded by ADR-0017 (Keycloak holds credentials). Nullable, unreadable by every app role; dropped by a follow-up.';

-- The Keycloak link is set once (D7: "the (issuer, sub) link (accept door, set once)"). Changing or
-- removing a link is a platform action (D4.7, T-0099) that needs its own migration.
CREATE FUNCTION users_kc_link_set_once() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF OLD.kc_issuer IS NOT NULL
       AND (NEW.kc_issuer IS DISTINCT FROM OLD.kc_issuer OR NEW.kc_subject IS DISTINCT FROM OLD.kc_subject) THEN
        RAISE EXCEPTION 'users: the Keycloak link is set once' USING ERRCODE = '42501';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION users_kc_link_set_once() FROM PUBLIC;
CREATE TRIGGER users_kc_link_set_once BEFORE UPDATE OF kc_issuer, kc_subject ON users
    FOR EACH ROW EXECUTE FUNCTION users_kc_link_set_once();

-- Column-level privileges only (A2.4 rule 1 as changed by ADR-0017 D7): app_definer reads every
-- column but password_hash; writes mfa_enabled (event-feed door) and the link (accept door); inserts
-- a row only through the accept door. Never email or status (T-0099 platform door / break-glass).
REVOKE SELECT ON users FROM app_definer;
GRANT SELECT (id, email, mfa_enabled, status, created_at, kc_issuer, kc_subject) ON users TO app_definer;
GRANT UPDATE (mfa_enabled, kc_issuer, kc_subject) ON users TO app_definer;
GRANT INSERT (email, kc_issuer, kc_subject) ON users TO app_definer;

-- tenants ---------------------------------------------------------------------------------------

ALTER TABLE tenants ADD COLUMN mfa_required boolean NOT NULL DEFAULT false;

-- sessions --------------------------------------------------------------------------------------

ALTER TABLE sessions ALTER COLUMN id SET DEFAULT gen_random_uuid();
-- Wall clock, not the transaction start (A2.4 rule 1: doors compare with clock_timestamp()).
ALTER TABLE sessions ALTER COLUMN created_at SET DEFAULT clock_timestamp();

ALTER TABLE sessions
    ADD COLUMN authenticated_at timestamptz,
    ADD COLUMN mfa_verified     boolean NOT NULL DEFAULT false,
    ADD COLUMN idle_timeout_s   integer NOT NULL DEFAULT 1800,
    ADD COLUMN idle_expires_at  timestamptz,
    ADD COLUMN last_seen_at     timestamptz,
    -- Keycloak user-session id (`sid` claim) of the login that opened this session (D2.11).
    ADD COLUMN kc_sid           text CHECK (char_length(kc_sid) BETWEEN 1 AND 255);

-- Rows written without the doors (migrator fixtures, the restore-drill seed, rows from before this
-- migration — local dev only, nothing is applied to AWS) get: authenticated at creation, last seen at
-- creation, idle limit = absolute expiry. The doors always set all three explicitly.
CREATE FUNCTION sessions_fill_legacy() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    NEW.authenticated_at := coalesce(NEW.authenticated_at, NEW.created_at);
    NEW.last_seen_at := coalesce(NEW.last_seen_at, NEW.created_at);
    NEW.idle_expires_at := coalesce(NEW.idle_expires_at, NEW.expires_at);
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION sessions_fill_legacy() FROM PUBLIC;
CREATE TRIGGER sessions_fill_legacy BEFORE INSERT ON sessions
    FOR EACH ROW EXECUTE FUNCTION sessions_fill_legacy();

UPDATE sessions
SET authenticated_at = created_at,
    idle_expires_at  = expires_at,
    last_seen_at     = created_at;

ALTER TABLE sessions
    ALTER COLUMN authenticated_at SET NOT NULL,
    ALTER COLUMN idle_expires_at  SET NOT NULL,
    ALTER COLUMN last_seen_at     SET NOT NULL,
    -- T-0040 G4 platform bounds: idle 5–60 min (absolute 1–24 h is clamped by the doors).
    ADD CONSTRAINT sessions_idle_timeout_bounds CHECK (idle_timeout_s >= 300 AND idle_timeout_s <= 3600),
    ADD CONSTRAINT sessions_idle_within_expiry CHECK (idle_expires_at <= expires_at),
    ADD CONSTRAINT sessions_authenticated_first CHECK (authenticated_at <= created_at);
CREATE INDEX sessions_kc_sid ON sessions (kc_sid) WHERE kc_sid IS NOT NULL;

GRANT INSERT (token_hash, user_id, tenant_id, expires_at, authenticated_at, mfa_verified, idle_timeout_s,
              idle_expires_at, last_seen_at, kc_sid) ON sessions TO app_definer;
GRANT UPDATE (revoked_at, last_seen_at, idle_expires_at) ON sessions TO app_definer;

-- New global tables -----------------------------------------------------------------------------

-- ADR-0016 D6.2 / ADR-0017 D2.4: one row per started authorize round trip. `state` only as SHA-256
-- (looked up by hash); nonce + PKCE verifier in clear for at most 10 minutes (the API needs them for
-- the code exchange and the nonce check); bound to the browser's pre-session cookie (its SHA-256);
-- deleted on use (success or failure), expired rows swept by auth_purge_expired.
CREATE TABLE auth_login_states (
    id                 uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    state_hash         bytea       NOT NULL UNIQUE CHECK (octet_length(state_hash) = 32),
    binding_hash       bytea       NOT NULL CHECK (octet_length(binding_hash) = 32),
    nonce              text        NOT NULL CHECK (char_length(nonce) >= 22 AND char_length(nonce) <= 128),
    -- RFC 7636 §4.1: 43–128 characters.
    code_verifier      text        NOT NULL
                                   CHECK (char_length(code_verifier) >= 43 AND char_length(code_verifier) <= 128),
    flow               text        NOT NULL CHECK (flow IN ('login', 'reauth', 'invite_accept')),
    -- invite_accept only: SHA-256 of the invite token carried across the Keycloak round trip.
    invite_token_hash  bytea       CHECK (octet_length(invite_token_hash) = 32),
    created_at         timestamptz NOT NULL DEFAULT clock_timestamp(),
    expires_at         timestamptz NOT NULL,
    CHECK (expires_at > created_at AND expires_at <= created_at + interval '10 minutes'),
    CHECK ((flow = 'invite_accept') = (invite_token_hash IS NOT NULL))
);
CREATE INDEX auth_login_states_expires_at ON auth_login_states (expires_at);
COMMENT ON TABLE auth_login_states IS
    'Global (ADR-0017 D2.4, ADR-0016 D6.2). OIDC login state, <= 10 min, single use. Definer doors only.';

-- D2.11: a logout_token `jti` is single use for the token lifetime + skew. Only SHA-256(issuer, jti).
CREATE TABLE auth_backchannel_jti (
    jti_hash    bytea       PRIMARY KEY CHECK (octet_length(jti_hash) = 32),
    created_at  timestamptz NOT NULL DEFAULT clock_timestamp(),
    expires_at  timestamptz NOT NULL,
    CHECK (expires_at > created_at AND expires_at <= created_at + interval '1 hour')
);
CREATE INDEX auth_backchannel_jti_expires_at ON auth_backchannel_jti (expires_at);
COMMENT ON TABLE auth_backchannel_jti IS
    'Global (ADR-0017 D2.11). Back-channel logout jti replay cache (hashed). Definer doors only.';

-- D2.12: where the worker's poll of the realm's user / admin events stands. polled_at = last
-- successful poll (the lag the API checks before sensitive actions); the event mark only moves forward.
CREATE TABLE auth_idp_event_marks (
    issuer           text        NOT NULL CHECK (char_length(issuer) BETWEEN 8 AND 300),
    feed             text        NOT NULL CHECK (feed IN ('user_events', 'admin_events')),
    last_event_time  timestamptz,
    last_event_id    text        CHECK (char_length(last_event_id) BETWEEN 1 AND 255),
    -- Every event id already applied AT last_event_time (QA F2): Keycloak ids are random, so two
    -- events of the same millisecond have no order; the door skips an event only when it is older
    -- than the mark or its id is in this set — never by comparing ids. Reset when the mark moves on.
    -- 10000 = far above any real burst inside one millisecond (a larger burst makes the door fail
    -- loudly, never skip silently).
    ids_at_mark      text[]      NOT NULL DEFAULT '{}'
                                 CHECK (cardinality(ids_at_mark) <= 10000),
    polled_at        timestamptz NOT NULL,
    PRIMARY KEY (issuer, feed),
    CHECK ((last_event_time IS NULL) = (last_event_id IS NULL)),
    CHECK ((last_event_time IS NULL) = (cardinality(ids_at_mark) = 0))
);
COMMENT ON TABLE auth_idp_event_marks IS
    'Global (ADR-0017 D2.12). Keycloak event-feed high-water mark. Definer doors only.';

-- AC-A6 as narrowed by ADR-0017 D7: our callback / back-channel / invite-accept / event-feed events.
-- Keyed by our user_id when known, else by a source-address PREFIX (IPv4 /24, IPv6 /64 or wider),
-- never by an account-name MAC or a full address.
CREATE TABLE auth_security_events (
    id             uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    occurred_at    timestamptz NOT NULL DEFAULT clock_timestamp(),
    kind           text        NOT NULL CHECK (kind IN (
                                   'login_succeeded', 'login_refused', 'callback_refused',
                                   'reauth_succeeded', 'reauth_refused',
                                   'backchannel_logout', 'backchannel_refused',
                                   'invite_accepted', 'invite_accept_refused',
                                   'sessions_revoked', 'idp_event_applied', 'idp_feed_lagging',
                                   'email_mismatch', 'idp_status_mismatch')),
    -- No FK: the event outlives a deleted user until its 90-day purge.
    user_id        uuid,
    source_prefix  inet        CHECK (source_prefix IS NULL
                                      OR (family(source_prefix) = 4 AND masklen(source_prefix) <= 24)
                                      OR (family(source_prefix) = 6 AND masklen(source_prefix) <= 64)),
    request_id     uuid,
    CHECK (source_prefix IS NULL OR source_prefix = network(source_prefix))
);
CREATE INDEX auth_security_events_occurred_at ON auth_security_events (occurred_at);
CREATE INDEX auth_security_events_user ON auth_security_events (user_id, occurred_at) WHERE user_id IS NOT NULL;
COMMENT ON TABLE auth_security_events IS
    'Global (ADR-0002 A2.1, ADR-0017 D7). Pre-tenant security events, platform only, 90 days. Definer doors only.';

-- app_definer gets exactly what the 0012 doors need. No runtime role gets anything (catalog guard).
GRANT SELECT, DELETE ON auth_login_states TO app_definer;
-- created_at too: the doors set created_at and expires_at from ONE clock reading (a column default
-- is evaluated before the VALUES list, which made expires_at - created_at exceed the bound by 1 µs).
GRANT INSERT (state_hash, binding_hash, nonce, code_verifier, flow, invite_token_hash, created_at, expires_at)
    ON auth_login_states TO app_definer;

GRANT SELECT, DELETE ON auth_backchannel_jti TO app_definer;
GRANT INSERT (jti_hash, created_at, expires_at) ON auth_backchannel_jti TO app_definer;
GRANT UPDATE (created_at, expires_at) ON auth_backchannel_jti TO app_definer;

GRANT SELECT, INSERT, UPDATE ON auth_idp_event_marks TO app_definer;

GRANT SELECT, DELETE ON auth_security_events TO app_definer;
GRANT INSERT (kind, user_id, source_prefix, request_id) ON auth_security_events TO app_definer;

-- ADR-0002 A2.4 rule 1 (kept by ADR-0017 D7): a membership is created ONLY by the accept door. The
-- runtime roles lose the 0007 INSERT (else a tenant could attach any known global user id to itself,
-- without consent, and block that person's real invite). Table and column level both revoked.
REVOKE INSERT ON user_memberships FROM app_user, app_worker;
REVOKE INSERT (tenant_id, user_id, status) ON user_memberships FROM app_user, app_worker;

-- The accept door writes the membership and its roles under the invite tenant's RLS context (A2.4
-- rule 3) and checks the invite's role codes exist there first (composite FK, 0009).
GRANT INSERT (tenant_id, user_id, status) ON user_memberships TO app_definer;
GRANT INSERT (tenant_id, membership_id, role_code, role_id) ON membership_roles TO app_definer;
GRANT SELECT (tenant_id, id, code) ON roles TO app_definer;

-- user_invites (tenant-owned) -------------------------------------------------------------------

CREATE TABLE user_invites (
    id                        uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                 uuid        NOT NULL REFERENCES tenants (id),
    -- Same normalization as users.email: the accept door compares them for equality.
    email                     text        NOT NULL
                                          CHECK (email = lower(btrim(email)) AND char_length(email) >= 3
                                                 AND char_length(email) <= 254),
    -- Each element has the membership_roles.role_code format; the comma join is safe because the
    -- format has no comma. (Flat AND list, no BETWEEN: a BETWEEN inside an AND chain deparses
    -- differently after pg_dump/restore, which the restore drill's fingerprint compare flags.)
    role_codes                text[]      NOT NULL
                                          CHECK (cardinality(role_codes) >= 1
                                                 AND cardinality(role_codes) <= 20
                                                 AND array_position(role_codes, NULL) IS NULL
                                                 AND array_to_string(role_codes, ',')
                                                     ~ '^[a-z][a-z0-9_.]{0,62}(,[a-z][a-z0-9_.]{0,62})*$'),
    -- SHA-256 of the >= 256-bit invite token from the e-mail link.
    token_hash                bytea       NOT NULL CHECK (octet_length(token_hash) = 32),
    created_at                timestamptz NOT NULL DEFAULT clock_timestamp(),
    expires_at                timestamptz NOT NULL,
    accepted_at               timestamptz,
    revoked_at                timestamptz,
    -- NULL once the inviter's membership is deleted (the invite stays valid; the pre-auth answers
    -- never name the inviter anyway, T-0040 TM-32).
    invited_by_membership_id  uuid,
    UNIQUE (tenant_id, id),
    -- Per-tenant uniqueness only (catalog guard, security S3); the doors refuse a hash that matches
    -- more than one row.
    UNIQUE (tenant_id, token_hash),
    CHECK (expires_at > created_at AND expires_at <= created_at + interval '48 hours'),
    CHECK (accepted_at IS NULL OR revoked_at IS NULL),
    CONSTRAINT user_invites_inviter_fk FOREIGN KEY (tenant_id, invited_by_membership_id)
        REFERENCES user_memberships (tenant_id, id) ON DELETE SET NULL (invited_by_membership_id)
);
-- One open invite per (tenant, e-mail). A resend revokes the old invite first (AC-I2).
CREATE UNIQUE INDEX user_invites_one_open ON user_invites (tenant_id, email)
    WHERE accepted_at IS NULL AND revoked_at IS NULL;
CREATE INDEX user_invites_token_hash ON user_invites (token_hash);
CREATE INDEX user_invites_invited_by ON user_invites (tenant_id, invited_by_membership_id)
    WHERE invited_by_membership_id IS NOT NULL;
COMMENT ON TABLE user_invites IS
    'Tenant-owned. Invitations bound to (tenant, e-mail, roles); token SHA-256, 48 h, single use. Pre-auth lookup + accept via definer doors only.';

-- A closed invite stays closed: nobody (not the accept door either) can re-open a revoked or
-- accepted invite, and an UPDATE must close it (revoke or accept) and change nothing else (AC-I2).
CREATE FUNCTION user_invites_close_only() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    -- An UPDATE that changes nothing changes nothing (e.g. `SET revoked_at = revoked_at`).
    IF to_jsonb(NEW) = to_jsonb(OLD) THEN
        RETURN NEW;
    END IF;
    -- The FK action ON DELETE SET NULL of the inviter's membership changes only that column.
    IF OLD.invited_by_membership_id IS NOT NULL AND NEW.invited_by_membership_id IS NULL
       AND (to_jsonb(NEW) - 'invited_by_membership_id') = (to_jsonb(OLD) - 'invited_by_membership_id') THEN
        RETURN NEW;
    END IF;
    IF OLD.accepted_at IS NOT NULL OR OLD.revoked_at IS NOT NULL
       OR (NEW.accepted_at IS NULL AND NEW.revoked_at IS NULL)
       OR (to_jsonb(NEW) - ARRAY['accepted_at', 'revoked_at']) <> (to_jsonb(OLD) - ARRAY['accepted_at', 'revoked_at']) THEN
        RAISE EXCEPTION 'user_invites: an invite can only be closed once (revoke or accept)' USING ERRCODE = '42501';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION user_invites_close_only() FROM PUBLIC;
CREATE TRIGGER user_invites_close_only BEFORE UPDATE ON user_invites
    FOR EACH ROW EXECUTE FUNCTION user_invites_close_only();

ALTER TABLE user_invites ENABLE ROW LEVEL SECURITY;
ALTER TABLE user_invites FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON user_invites
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
-- The pre-auth lookup + accept doors (0012) find an invite by token hash before any tenant is known
-- (A2.4 rule 3; `DEFINER_READ_POLICIES` in tests/catalog.rs and tests/isolation). Writes still need
-- the tenant context.
CREATE POLICY definer_read ON user_invites FOR SELECT TO app_definer USING (true);

-- An inviter (`users.invite`, checked by the access crate) creates and cancels invites under tenant
-- context. INSERT for both runtime roles (the isolation suites' positive control runs as both; same
-- shape as every other tenant table); cancel (UPDATE revoked_at) for app_user only. Nobody deletes an
-- invite at runtime (purged with the tenant).
GRANT SELECT ON user_invites TO app_user, app_worker;
GRANT INSERT (tenant_id, email, role_codes, token_hash, expires_at, invited_by_membership_id)
    ON user_invites TO app_user, app_worker;
GRANT UPDATE (revoked_at) ON user_invites TO app_user;
GRANT SELECT ON user_invites TO app_definer;
GRANT UPDATE (accepted_at) ON user_invites TO app_definer;
