-- T-0091 (reduced by ADR-0017) · Phase 2 schema B, part 2: the identity SECURITY DEFINER doors over
-- the 0011 state (ADR-0017 D7 "stay" / "changed" / "new" doors; ADR-0002 A2.3 rules where they stay).
-- Every door: owner app_definer (migration_assign_definer), SET search_path, schema-qualified names,
-- EXECUTE only for the listed role(s), a row in backend/crates/db/SYSTEM_FUNCTIONS.md, tests in
-- backend/crates/db/tests/identity_doors.rs.
--
-- Rules applied everywhere:
--   * Times are compared with clock_timestamp() (wall clock), never now().
--   * Input rule: no door takes an id it creates; secrets arrive as SHA-256 hashes only. The two
--     exceptions are the OIDC nonce and PKCE verifier, which the API must read back (ADR-0016 D6.2).
--   * Refusals look the same for unknown, expired, used, revoked and wrong-state input: `false`, 0,
--     NULL or no row — never a RAISE. A RAISE means a caller bug (malformed input), not a refusal.
--   * MFA rule (ADR-0017 D5, A2.3): auth_mfa_required() below. The MFA level of a login comes from
--     the ID token's checked `acr` (mfa_verified), never from a ticket (AC-M1 superseded).
--
-- Constants (spec platform-core §5, T-0040 G4, ADR-0017 D2):
--   login state TTL 10 min · back-channel jti kept 1–60 min · session idle 300..3600 s (default
--   1800), absolute 3600..86400 s (default 43200), counted from auth_time; a login leaving < 5 min
--   creates no session (D2.8) · security events 90 days
--   privileged role codes (MFA always required) v1: owner, hr_admin (Phase 2 catalog flag later)

-- Internal helper: plain function (SECURITY INVOKER), EXECUTE for app_definer only, so it runs with
-- the rights of the door that calls it. No runtime role can call it (catalog guard).

-- MFA is required for a session of p_user_id in p_tenant_id when the user has OTP in Keycloak (the
-- users.mfa_enabled mirror), the tenant requires it, or the membership holds a privileged role code.
-- membership_roles is read through its 0003 `definer_read` policy.
CREATE FUNCTION auth_mfa_required(p_user_id uuid, p_tenant_id uuid)
RETURNS boolean
LANGUAGE sql STABLE
SET search_path = pg_catalog, public, pg_temp
AS $fn$
    SELECT coalesce((SELECT u.mfa_enabled FROM public.users AS u WHERE u.id = p_user_id), false)
        OR coalesce((SELECT t.mfa_required FROM public.tenants AS t WHERE t.id = p_tenant_id), false)
        OR EXISTS (SELECT 1
                   FROM public.user_memberships AS m
                   JOIN public.membership_roles AS r
                     ON r.tenant_id = m.tenant_id AND r.membership_id = m.id
                   WHERE m.tenant_id = p_tenant_id AND m.user_id = p_user_id
                     AND r.role_code = ANY (ARRAY['owner', 'hr_admin']));
$fn$;
REVOKE ALL ON FUNCTION auth_mfa_required(uuid, uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION auth_mfa_required(uuid, uuid) TO app_definer;

-- Revokes every live session of the user in EVERY tenant except p_keep_token_hash. Returns the count.
CREATE FUNCTION auth_revoke_all(p_user_id uuid, p_keep_token_hash bytea)
RETURNS integer
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
DECLARE
    v_count integer;
BEGIN
    UPDATE public.sessions AS s SET revoked_at = clock_timestamp()
    WHERE s.user_id = p_user_id AND s.revoked_at IS NULL
      AND s.token_hash IS DISTINCT FROM p_keep_token_hash;
    GET DIAGNOSTICS v_count = ROW_COUNT;
    RETURN v_count;
END
$fn$;
REVOKE ALL ON FUNCTION auth_revoke_all(uuid, bytea) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION auth_revoke_all(uuid, bytea) TO app_definer;

-- OIDC login state (ADR-0016 D6.2, ADR-0017 D2.4) -----------------------------------------------

-- Login start: stores one round trip. The row's id and its 10-minute expiry come from the database.
CREATE FUNCTION auth_login_state_put(p_state_hash bytea, p_binding_hash bytea, p_nonce text,
                                     p_code_verifier text, p_flow text, p_invite_token_hash bytea)
RETURNS void
LANGUAGE sql SECURITY DEFINER
SET search_path = pg_catalog, public, pg_temp
AS $fn$
    -- One clock reading for both columns (a column default is evaluated before the VALUES list).
    INSERT INTO public.auth_login_states (state_hash, binding_hash, nonce, code_verifier, flow,
                                          invite_token_hash, created_at, expires_at)
    SELECT p_state_hash, p_binding_hash, p_nonce, p_code_verifier, p_flow, p_invite_token_hash,
           c.now, c.now + interval '10 minutes'
    FROM (SELECT clock_timestamp() AS now) AS c;
$fn$;
SELECT migration_assign_definer('auth_login_state_put(bytea, bytea, text, text, text, bytea)', ARRAY['app_user']);

-- Callback: the row is DELETED on every use (success or failure: single use under concurrency, the
-- DELETE takes it exactly once). Answers only for the same browser binding and before expiry.
CREATE FUNCTION auth_login_state_take(p_state_hash bytea, p_binding_hash bytea)
RETURNS TABLE (nonce text, code_verifier text, flow text, invite_token_hash bytea, created_at timestamptz)
LANGUAGE plpgsql SECURITY DEFINER
SET search_path = pg_catalog, public, pg_temp
AS $fn$
#variable_conflict use_column
DECLARE
    v_row public.auth_login_states%ROWTYPE;
BEGIN
    DELETE FROM public.auth_login_states AS l WHERE l.state_hash = p_state_hash
    RETURNING l.* INTO v_row;
    IF NOT FOUND OR v_row.binding_hash IS DISTINCT FROM p_binding_hash
       OR v_row.expires_at <= clock_timestamp() THEN
        RETURN;
    END IF;
    RETURN QUERY SELECT v_row.nonce, v_row.code_verifier, v_row.flow, v_row.invite_token_hash, v_row.created_at;
END
$fn$;
SELECT migration_assign_definer('auth_login_state_take(bytea, bytea)', ARRAY['app_user']);

-- Users -----------------------------------------------------------------------------------------

-- After a valid ID token (D4.1, replaces ADR-0016 D6.6): our user for (issuer, sub). The caller
-- compares the token e-mail with `email` and logs a mismatch; it never writes users.email (D4.2).
CREATE FUNCTION auth_find_user_by_subject(p_issuer text, p_subject text)
RETURNS TABLE (user_id uuid, email text, mfa_enabled boolean, status text)
LANGUAGE sql STABLE SECURITY DEFINER
SET search_path = pg_catalog, public, pg_temp
AS $fn$
    SELECT u.id, u.email, u.mfa_enabled, u.status
    FROM public.users AS u
    WHERE u.kc_issuer = p_issuer AND u.kc_subject = p_subject;
$fn$;
SELECT migration_assign_definer('auth_find_user_by_subject(text, text)', ARRAY['app_user']);

-- Sessions --------------------------------------------------------------------------------------

-- Opens a session after a validated ID token (D7 "changed"): the user found by (issuer, sub), active,
-- with an active membership in that active tenant (the tenant comes from that check). MFA rule:
-- p_mfa_verified (from the checked acr) when required. p_authenticated_at = the token's auth_time
-- (refused if more than 5 min in the future); the absolute expiry counts from it, so a silent
-- Keycloak SSO reuse never extends a login, and a login with < 5 min left gets no session (D2.8).
-- p_replace_token_hash (re-auth rotation, AC-S1) is revoked only if it is the same user's session.
CREATE FUNCTION auth_create_session(p_issuer text, p_subject text, p_tenant_id uuid, p_token_hash bytea,
                                    p_authenticated_at timestamptz, p_mfa_verified boolean, p_kc_sid text,
                                    p_idle_s integer, p_absolute_s integer, p_replace_token_hash bytea)
RETURNS TABLE (session_id uuid, user_id uuid, expires_at timestamptz, idle_expires_at timestamptz)
LANGUAGE plpgsql SECURITY DEFINER
SET search_path = pg_catalog, public, pg_temp
AS $fn$
#variable_conflict use_column
DECLARE
    v_now constant timestamptz := clock_timestamp();
    v_user uuid;
    v_auth timestamptz;
    v_idle integer := least(greatest(coalesce(p_idle_s, 1800), 300), 3600);
    v_absolute integer := least(greatest(coalesce(p_absolute_s, 43200), 3600), 86400);
    v_expires timestamptz;
    v_idle_expires timestamptz;
    v_session uuid;
BEGIN
    IF p_authenticated_at IS NULL OR p_authenticated_at > v_now + interval '5 minutes' THEN
        RETURN;
    END IF;
    v_auth := least(p_authenticated_at, v_now);
    SELECT u.id INTO v_user FROM public.users AS u
    WHERE u.kc_issuer = p_issuer AND u.kc_subject = p_subject AND u.status = 'active';
    IF NOT FOUND THEN
        RETURN;
    END IF;
    PERFORM 1 FROM public.user_memberships AS m
    JOIN public.tenants AS tn ON tn.id = m.tenant_id AND tn.status = 'active'
    WHERE m.tenant_id = p_tenant_id AND m.user_id = v_user AND m.status = 'active';
    IF NOT FOUND THEN
        RETURN;
    END IF;
    IF NOT coalesce(p_mfa_verified, false) AND public.auth_mfa_required(v_user, p_tenant_id) THEN
        RETURN;
    END IF;
    v_expires := v_auth + make_interval(secs => v_absolute);
    IF v_expires < v_now + interval '5 minutes' THEN
        RETURN;
    END IF;
    v_idle_expires := least(v_now + make_interval(secs => v_idle), v_expires);

    IF p_replace_token_hash IS NOT NULL THEN
        UPDATE public.sessions AS s SET revoked_at = v_now
        WHERE s.token_hash = p_replace_token_hash AND s.user_id = v_user AND s.revoked_at IS NULL;
    END IF;
    INSERT INTO public.sessions AS s (token_hash, user_id, tenant_id, expires_at, authenticated_at, mfa_verified,
                                      idle_timeout_s, idle_expires_at, last_seen_at, kc_sid)
    VALUES (p_token_hash, v_user, p_tenant_id, v_expires, v_auth, coalesce(p_mfa_verified, false),
            v_idle, v_idle_expires, v_now, p_kc_sid)
    RETURNING s.id INTO v_session;
    RETURN QUERY SELECT v_session, v_user, v_expires, v_idle_expires;
END
$fn$;
SELECT migration_assign_definer(
    'auth_create_session(text, text, uuid, bytea, timestamptz, boolean, text, integer, integer, bytea)',
    ARRAY['app_user']);

-- Tenant switch = new session (A1.4). The old session must be live; the target needs an active
-- membership in an active tenant and, under the MFA rule, an MFA-verified old session (else the API
-- runs a step-up round trip). The new session keeps authenticated_at, mfa_verified and kc_sid; its
-- expiry never passes the old one nor authenticated_at + the target's absolute bound. The old
-- session is revoked.
CREATE FUNCTION auth_switch_session(p_old_token_hash bytea, p_tenant_id uuid, p_new_token_hash bytea,
                                    p_idle_s integer, p_absolute_s integer)
RETURNS TABLE (session_id uuid, tenant_id uuid, expires_at timestamptz, idle_expires_at timestamptz)
LANGUAGE plpgsql SECURITY DEFINER
SET search_path = pg_catalog, public, pg_temp
AS $fn$
#variable_conflict use_column
DECLARE
    v_now constant timestamptz := clock_timestamp();
    v_old public.sessions%ROWTYPE;
    v_idle integer := least(greatest(coalesce(p_idle_s, 1800), 300), 3600);
    v_absolute integer := least(greatest(coalesce(p_absolute_s, 43200), 3600), 86400);
    v_expires timestamptz;
    v_idle_expires timestamptz;
    v_session uuid;
BEGIN
    SELECT s.* INTO v_old FROM public.sessions AS s WHERE s.token_hash = p_old_token_hash FOR UPDATE;
    IF NOT FOUND OR v_old.revoked_at IS NOT NULL OR v_old.expires_at <= v_now OR v_old.idle_expires_at <= v_now THEN
        RETURN;
    END IF;
    PERFORM 1 FROM public.users AS u WHERE u.id = v_old.user_id AND u.status = 'active';
    IF NOT FOUND THEN
        RETURN;
    END IF;
    PERFORM 1 FROM public.user_memberships AS m
    JOIN public.tenants AS tn ON tn.id = m.tenant_id AND tn.status = 'active'
    WHERE m.tenant_id = p_tenant_id AND m.user_id = v_old.user_id AND m.status = 'active';
    IF NOT FOUND THEN
        RETURN;
    END IF;
    IF NOT v_old.mfa_verified AND public.auth_mfa_required(v_old.user_id, p_tenant_id) THEN
        RETURN;
    END IF;
    v_expires := least(v_old.authenticated_at + make_interval(secs => v_absolute), v_old.expires_at);
    IF v_expires <= v_now THEN
        RETURN;
    END IF;
    v_idle_expires := least(v_now + make_interval(secs => v_idle), v_expires);

    UPDATE public.sessions AS s SET revoked_at = v_now WHERE s.id = v_old.id;
    INSERT INTO public.sessions AS s (token_hash, user_id, tenant_id, expires_at, authenticated_at, mfa_verified,
                                      idle_timeout_s, idle_expires_at, last_seen_at, kc_sid)
    VALUES (p_new_token_hash, v_old.user_id, p_tenant_id, v_expires, v_old.authenticated_at,
            v_old.mfa_verified, v_idle, v_idle_expires, v_now, v_old.kc_sid)
    RETURNING s.id INTO v_session;
    RETURN QUERY SELECT v_session, p_tenant_id, v_expires, v_idle_expires;
END
$fn$;
SELECT migration_assign_definer('auth_switch_session(bytea, uuid, bytea, integer, integer)', ARRAY['app_user']);

-- Idle timeout: extends a live session to least(now + idle_timeout_s, expires_at). Writes at most
-- once per 60 s per session (a fresher last_seen_at returns the current value unchanged).
CREATE FUNCTION auth_session_touch(p_token_hash bytea)
RETURNS TABLE (idle_expires_at timestamptz)
LANGUAGE plpgsql SECURITY DEFINER
SET search_path = pg_catalog, public, pg_temp
AS $fn$
#variable_conflict use_column
DECLARE
    v_now constant timestamptz := clock_timestamp();
    v_session public.sessions%ROWTYPE;
    v_idle_expires timestamptz;
BEGIN
    SELECT s.* INTO v_session FROM public.sessions AS s WHERE s.token_hash = p_token_hash FOR UPDATE;
    IF NOT FOUND OR v_session.revoked_at IS NOT NULL OR v_session.expires_at <= v_now
       OR v_session.idle_expires_at <= v_now THEN
        RETURN;
    END IF;
    IF v_session.last_seen_at > v_now - interval '60 seconds' THEN
        RETURN QUERY SELECT v_session.idle_expires_at;
        RETURN;
    END IF;
    UPDATE public.sessions AS s
    SET last_seen_at = v_now,
        idle_expires_at = least(v_now + make_interval(secs => s.idle_timeout_s), s.expires_at)
    WHERE s.id = v_session.id
    RETURNING s.idle_expires_at INTO v_idle_expires;
    RETURN QUERY SELECT v_idle_expires;
END
$fn$;
SELECT migration_assign_definer('auth_session_touch(bytea)', ARRAY['app_user']);

-- Logout (our side; the Keycloak session is ended through the Admin API by the crate, D2.10).
CREATE FUNCTION auth_revoke_session(p_token_hash bytea)
RETURNS void
LANGUAGE sql SECURITY DEFINER
SET search_path = pg_catalog, public, pg_temp
AS $fn$
    UPDATE public.sessions AS s SET revoked_at = clock_timestamp()
    WHERE s.token_hash = p_token_hash AND s.revoked_at IS NULL;
$fn$;
SELECT migration_assign_definer('auth_revoke_session(bytea)', ARRAY['app_user']);

-- One call revokes the user's sessions in EVERY tenant (optionally keeping the caller's). Used by the
-- back-channel endpoint when a logout_token has no `sid`, and by the T-0099 platform disable.
CREATE FUNCTION auth_revoke_user_sessions(p_user_id uuid, p_keep_token_hash bytea)
RETURNS integer
LANGUAGE sql SECURITY DEFINER
SET search_path = pg_catalog, public, pg_temp
AS $fn$
    SELECT public.auth_revoke_all(p_user_id, p_keep_token_hash);
$fn$;
SELECT migration_assign_definer('auth_revoke_user_sessions(uuid, bytea)', ARRAY['app_user']);

-- Back-channel logout (D2.11): every live session of ours opened by that Keycloak user session, in
-- every tenant, for a user of that issuer only. Returns the count (0 for unknown input).
CREATE FUNCTION auth_revoke_sessions_by_kc_sid(p_issuer text, p_sid text)
RETURNS integer
LANGUAGE plpgsql SECURITY DEFINER
SET search_path = pg_catalog, public, pg_temp
AS $fn$
DECLARE
    v_count integer;
BEGIN
    UPDATE public.sessions AS s SET revoked_at = clock_timestamp()
    FROM public.users AS u
    WHERE u.id = s.user_id AND u.kc_issuer = p_issuer
      AND s.kc_sid = p_sid AND s.revoked_at IS NULL;
    GET DIAGNOSTICS v_count = ROW_COUNT;
    RETURN v_count;
END
$fn$;
SELECT migration_assign_definer('auth_revoke_sessions_by_kc_sid(text, text)', ARRAY['app_user']);

-- Back-channel logout_token `jti` single use (D2.11). true = first use (stored until p_expires_at,
-- clamped to 1–60 min from now); false = a replay of a jti that is still kept. Concurrent uses of
-- one jti: exactly one gets true (ON CONFLICT is atomic).
CREATE FUNCTION auth_backchannel_jti_use(p_jti_hash bytea, p_expires_at timestamptz)
RETURNS boolean
LANGUAGE plpgsql SECURITY DEFINER
SET search_path = pg_catalog, public, pg_temp
AS $fn$
DECLARE
    v_now constant timestamptz := clock_timestamp();
    v_expires constant timestamptz :=
        least(greatest(coalesce(p_expires_at, v_now), v_now + interval '1 minute'), v_now + interval '1 hour');
    v_fresh boolean;
BEGIN
    INSERT INTO public.auth_backchannel_jti AS j (jti_hash, created_at, expires_at)
    VALUES (p_jti_hash, v_now, v_expires)
    ON CONFLICT (jti_hash) DO UPDATE
        SET created_at = v_now, expires_at = v_expires
        WHERE j.expires_at <= v_now
    RETURNING true INTO v_fresh;
    RETURN coalesce(v_fresh, false);
END
$fn$;
SELECT migration_assign_definer('auth_backchannel_jti_use(bytea, timestamptz)', ARRAY['app_user']);

-- Keycloak event feed (D2.12) -------------------------------------------------------------------

-- The worker applies ONE polled event at a time, in order. It may only: revoke the subject's sessions
-- in every tenant, set the mfa_enabled mirror, and advance the high-water mark (nothing else, D7).
-- An event at or before the mark is not applied again (a re-poll must not revoke sessions opened
-- after it). Order = event time only: an event is skipped when it is older than the mark, or has the
-- mark's time and its id is already in ids_at_mark (QA F2: Keycloak ids are random, two events of
-- the same millisecond arrive in any order and both are applied, each exactly once). The worker
-- resumes from last_event_time inclusive (T-0093); re-polled events of that millisecond are no-ops. p_event_time NULL = heartbeat: a poll that found nothing new only sets polled_at.
-- Unknown subject: only the mark moves. Returns applied + the number of sessions revoked.
CREATE FUNCTION auth_idp_event_apply(p_issuer text, p_feed text, p_event_time timestamptz, p_event_id text,
                                     p_subject text, p_revoke boolean, p_mfa_enabled boolean)
RETURNS TABLE (applied boolean, sessions_revoked integer)
LANGUAGE plpgsql SECURITY DEFINER
SET search_path = pg_catalog, public, pg_temp
AS $fn$
DECLARE
    v_now constant timestamptz := clock_timestamp();
    v_mark public.auth_idp_event_marks%ROWTYPE;
    v_user uuid;
    v_revoked integer := 0;
BEGIN
    INSERT INTO public.auth_idp_event_marks AS k (issuer, feed, polled_at)
    VALUES (p_issuer, p_feed, v_now)
    ON CONFLICT (issuer, feed) DO NOTHING;
    SELECT k.* INTO v_mark FROM public.auth_idp_event_marks AS k
    WHERE k.issuer = p_issuer AND k.feed = p_feed FOR UPDATE;

    IF p_event_time IS NULL THEN
        UPDATE public.auth_idp_event_marks AS k SET polled_at = v_now
        WHERE k.issuer = p_issuer AND k.feed = p_feed;
        RETURN QUERY SELECT false, 0;
        RETURN;
    END IF;
    IF p_event_id IS NULL
       OR p_event_time < v_mark.last_event_time
       OR (p_event_time = v_mark.last_event_time AND p_event_id = ANY (v_mark.ids_at_mark)) THEN
        RETURN QUERY SELECT false, 0;
        RETURN;
    END IF;

    IF p_subject IS NOT NULL THEN
        SELECT u.id INTO v_user FROM public.users AS u
        WHERE u.kc_issuer = p_issuer AND u.kc_subject = p_subject FOR UPDATE;
        IF FOUND THEN
            IF coalesce(p_revoke, false) THEN
                v_revoked := public.auth_revoke_all(v_user, NULL);
            END IF;
            IF p_mfa_enabled IS NOT NULL THEN
                UPDATE public.users AS u SET mfa_enabled = p_mfa_enabled
                WHERE u.id = v_user AND u.mfa_enabled IS DISTINCT FROM p_mfa_enabled;
            END IF;
        END IF;
    END IF;
    UPDATE public.auth_idp_event_marks AS k
    SET ids_at_mark = CASE WHEN k.last_event_time = p_event_time THEN k.ids_at_mark || p_event_id
                           ELSE ARRAY[p_event_id] END,
        last_event_time = p_event_time, last_event_id = p_event_id, polled_at = v_now
    WHERE k.issuer = p_issuer AND k.feed = p_feed;
    RETURN QUERY SELECT true, v_revoked;
END
$fn$;
SELECT migration_assign_definer(
    'auth_idp_event_apply(text, text, timestamptz, text, text, boolean, boolean)', ARRAY['app_worker']);

-- Where the feed stands: the worker resumes from it; the API refuses sensitive actions when the last
-- poll is more than 15 min old (D2.12 "fail closed for the risky part only").
CREATE FUNCTION auth_idp_event_mark(p_issuer text)
RETURNS TABLE (feed text, last_event_time timestamptz, last_event_id text, polled_at timestamptz)
LANGUAGE sql STABLE SECURITY DEFINER
SET search_path = pg_catalog, public, pg_temp
AS $fn$
    SELECT k.feed, k.last_event_time, k.last_event_id, k.polled_at
    FROM public.auth_idp_event_marks AS k
    WHERE k.issuer = p_issuer
    ORDER BY k.feed;
$fn$;
SELECT migration_assign_definer('auth_idp_event_mark(text)', ARRAY['app_user', 'app_worker']);

-- Security events -------------------------------------------------------------------------------

-- Insert-only pre-tenant security event (platform view only; A2.4 rule 4). The source address is
-- cut to its /24 (IPv4) or /64 (IPv6) prefix here, so a full address can never be stored.
CREATE FUNCTION auth_security_event_record(p_kind text, p_user_id uuid, p_source inet, p_request_id uuid)
RETURNS void
LANGUAGE sql SECURITY DEFINER
SET search_path = pg_catalog, public, pg_temp
AS $fn$
    INSERT INTO public.auth_security_events (kind, user_id, source_prefix, request_id)
    VALUES (p_kind, p_user_id,
            CASE WHEN p_source IS NULL THEN NULL
                 WHEN family(p_source) = 4 THEN network(set_masklen(p_source, least(masklen(p_source), 24)))
                 ELSE network(set_masklen(p_source, least(masklen(p_source), 64))) END,
            p_request_id);
$fn$;
SELECT migration_assign_definer('auth_security_event_record(text, uuid, inet, uuid)', ARRAY['app_user', 'app_worker']);

-- Invites ---------------------------------------------------------------------------------------

-- Pre-auth read of ONE open, unexpired, unrevoked invite of an active tenant (definer_read policy).
-- Nothing about the inviter, nothing about whether the e-mail already has an account. A hash that
-- matches more than one row (per-tenant uniqueness only) answers nothing.
CREATE FUNCTION auth_invite_lookup(p_token_hash bytea)
RETURNS TABLE (invite_id uuid, tenant_id uuid, tenant_name_ar text, tenant_name_en text, email text,
               role_codes text[], expires_at timestamptz)
LANGUAGE sql STABLE SECURITY DEFINER
SET search_path = pg_catalog, public, pg_temp
AS $fn$
    SELECT i.id, i.tenant_id, t.name_ar, t.name_en, i.email, i.role_codes, i.expires_at
    FROM public.user_invites AS i
    JOIN public.tenants AS t ON t.id = i.tenant_id AND t.status = 'active'
    WHERE i.token_hash = p_token_hash
      AND i.accepted_at IS NULL AND i.revoked_at IS NULL AND i.expires_at > clock_timestamp()
      AND (SELECT count(*) FROM public.user_invites AS d WHERE d.token_hash = p_token_hash) = 1;
$fn$;
SELECT migration_assign_definer('auth_invite_lookup(bytea)', ARRAY['app_user']);

-- Invite acceptance after a validated Keycloak login (D7 "changed", D4.5). p_verified_email is the
-- e-mail the crate accepted as verified under the D4.5 rule; it must equal the invite e-mail.
--   * a user linked to (issuer, sub) exists → it must be active and its e-mail must equal the invite's;
--   * else ANY users row with the invite e-mail exists (linked to another account, or not linked at
--     all: a legacy / platform-created row) → refused. A link is NEVER made by e-mail (D4.1): one
--     tenant's invite must not decide a global identity that reaches the person's other tenants
--     (D4.7). Linking such a row is a platform action (T-0099), which creates rows with the link set;
--   * else the users row is created with a DB-generated id (Input rule; A2.5 (w)).
-- Then, under the invite tenant's RLS context (A2.4 rule 3, like jobs_finish): every role code must
-- exist in that tenant, the user must not be a member yet, the membership + roles are written and
-- the invite is closed (single use: of two parallel accepts exactly one passes). Never touches a
-- credential (AC-I3). Refusal = no row.
CREATE FUNCTION auth_invite_accept(p_token_hash bytea, p_issuer text, p_subject text, p_verified_email text)
RETURNS TABLE (user_id uuid, tenant_id uuid, membership_id uuid)
LANGUAGE plpgsql SECURITY DEFINER
SET search_path = pg_catalog, public, pg_temp
AS $fn$
#variable_conflict use_column
DECLARE
    v_now constant timestamptz := clock_timestamp();
    v_previous_tenant constant text := current_setting('app.tenant_id', true);
    v_invite public.user_invites%ROWTYPE;
    v_user_id uuid;
    v_status text;
    v_email text;
    v_membership uuid;
BEGIN
    IF p_issuer IS NULL OR p_subject IS NULL OR p_verified_email IS NULL THEN
        RETURN;
    END IF;
    SELECT i.* INTO v_invite FROM public.user_invites AS i
    WHERE i.token_hash = p_token_hash
      AND (SELECT count(*) FROM public.user_invites AS d WHERE d.token_hash = p_token_hash) = 1;
    IF NOT FOUND OR v_invite.email <> lower(btrim(p_verified_email)) THEN
        RETURN;
    END IF;

    PERFORM set_config('app.tenant_id', v_invite.tenant_id::text, true);
    -- Lock and re-check under the tenant context.
    SELECT i.* INTO v_invite FROM public.user_invites AS i
    WHERE i.id = v_invite.id AND i.tenant_id = v_invite.tenant_id FOR UPDATE;
    IF NOT FOUND OR v_invite.accepted_at IS NOT NULL OR v_invite.revoked_at IS NOT NULL
       OR v_invite.expires_at <= v_now
       OR NOT EXISTS (SELECT 1 FROM public.tenants AS t WHERE t.id = v_invite.tenant_id AND t.status = 'active')
       OR EXISTS (SELECT 1 FROM unnest(v_invite.role_codes) AS c(code)
                  WHERE NOT EXISTS (SELECT 1 FROM public.roles AS r
                                    WHERE r.tenant_id = v_invite.tenant_id AND r.code = c.code)) THEN
        PERFORM set_config('app.tenant_id', coalesce(v_previous_tenant, ''), true);
        RETURN;
    END IF;

    -- Named columns only: app_definer has no SELECT on users.password_hash (0011).
    SELECT u.id, u.status, u.email INTO v_user_id, v_status, v_email FROM public.users AS u
    WHERE u.kc_issuer = p_issuer AND u.kc_subject = p_subject FOR UPDATE;
    IF FOUND THEN
        IF v_status <> 'active' OR v_email <> v_invite.email THEN
            PERFORM set_config('app.tenant_id', coalesce(v_previous_tenant, ''), true);
            RETURN;
        END IF;
    ELSE
        -- Never link by e-mail (D4.1): an existing row with this e-mail, linked or not, refuses.
        -- (The INSERT below would also hit users.email UNIQUE; the explicit check keeps the rule
        -- visible and independent of that constraint.)
        PERFORM 1 FROM public.users AS u WHERE u.email = v_invite.email;
        IF FOUND THEN
            PERFORM set_config('app.tenant_id', coalesce(v_previous_tenant, ''), true);
            RETURN;
        END IF;
        BEGIN
            INSERT INTO public.users AS u (email, kc_issuer, kc_subject)
            VALUES (v_invite.email, p_issuer, p_subject)
            RETURNING u.id INTO v_user_id;
        EXCEPTION WHEN unique_violation THEN
            -- A parallel accept for the same e-mail or the same (issuer, sub) won the race.
            PERFORM set_config('app.tenant_id', coalesce(v_previous_tenant, ''), true);
            RETURN;
        END;
    END IF;

    IF EXISTS (SELECT 1 FROM public.user_memberships AS m
               WHERE m.tenant_id = v_invite.tenant_id AND m.user_id = v_user_id) THEN
        PERFORM set_config('app.tenant_id', coalesce(v_previous_tenant, ''), true);
        RETURN;
    END IF;
    INSERT INTO public.user_memberships AS m (tenant_id, user_id, status)
    VALUES (v_invite.tenant_id, v_user_id, 'active')
    RETURNING m.id INTO v_membership;
    INSERT INTO public.membership_roles (tenant_id, membership_id, role_code, role_id)
    SELECT v_invite.tenant_id, v_membership, r.code, r.id
    FROM public.roles AS r
    WHERE r.tenant_id = v_invite.tenant_id AND r.code = ANY (v_invite.role_codes);
    UPDATE public.user_invites AS i SET accepted_at = v_now
    WHERE i.id = v_invite.id AND i.tenant_id = v_invite.tenant_id;
    PERFORM set_config('app.tenant_id', coalesce(v_previous_tenant, ''), true);
    RETURN QUERY SELECT v_user_id, v_invite.tenant_id, v_membership;
END
$fn$;
SELECT migration_assign_definer('auth_invite_accept(bytea, text, text, text)', ARRAY['app_user']);

-- Housekeeping ----------------------------------------------------------------------------------

-- Retention: login states and jti rows once expired, security events after 90 days. Global work: a
-- plain worker timer calls it, not a queued job (jobs always carry a tenant).
CREATE FUNCTION auth_purge_expired()
RETURNS TABLE (login_states bigint, backchannel_jti bigint, security_events bigint)
LANGUAGE plpgsql SECURITY DEFINER
SET search_path = pg_catalog, public, pg_temp
AS $fn$
DECLARE
    v_now constant timestamptz := clock_timestamp();
    v_states bigint;
    v_jti bigint;
    v_events bigint;
BEGIN
    DELETE FROM public.auth_login_states AS l WHERE l.expires_at <= v_now;
    GET DIAGNOSTICS v_states = ROW_COUNT;
    DELETE FROM public.auth_backchannel_jti AS j WHERE j.expires_at <= v_now;
    GET DIAGNOSTICS v_jti = ROW_COUNT;
    DELETE FROM public.auth_security_events AS e WHERE e.occurred_at < v_now - interval '90 days';
    GET DIAGNOSTICS v_events = ROW_COUNT;
    RETURN QUERY SELECT v_states, v_jti, v_events;
END
$fn$;
SELECT migration_assign_definer('auth_purge_expired()', ARRAY['app_worker']);

-- Changed 0004 doors ----------------------------------------------------------------------------

-- auth_list_memberships gains `mfa_required` per tenant (the MFA rule for this user there), so the
-- API knows after the callback whether the chosen tenant needs a step-up round trip (D5). A changed
-- result signature is a new function (SYSTEM_FUNCTIONS.md rule): drop and assign again.
DROP FUNCTION auth_list_memberships(uuid);
CREATE FUNCTION auth_list_memberships(p_user_id uuid)
RETURNS TABLE (tenant_id uuid, tenant_name_ar text, tenant_name_en text, role_codes text[], mfa_required boolean)
LANGUAGE sql STABLE SECURITY DEFINER
SET search_path = pg_catalog, public, pg_temp
AS $fn$
    SELECT t.id,
           t.name_ar,
           t.name_en,
           coalesce(array_agg(r.role_code ORDER BY r.role_code) FILTER (WHERE r.role_code IS NOT NULL),
                    '{}'::text[]),
           public.auth_mfa_required(p_user_id, t.id)
    FROM public.user_memberships AS m
    JOIN public.tenants AS t ON t.id = m.tenant_id
    LEFT JOIN public.membership_roles AS r
           ON r.tenant_id = m.tenant_id AND r.membership_id = m.id
    WHERE m.user_id = p_user_id
      AND m.status = 'active'
      AND t.status = 'active'
    GROUP BY t.id, t.name_ar, t.name_en
    ORDER BY t.name_en, t.id;
$fn$;
SELECT migration_assign_definer('auth_list_memberships(uuid)', ARRAY['app_user']);

-- Same signatures, new bodies: replaced in place as their owner (the 0007 way).
--   auth_resolve_session: wall clock, idle timeout, and the MFA rule (a session whose tenant / roles /
--     mirror now require MFA while it is not MFA-verified does not resolve).
--   auth_find_user: superseded by auth_find_user_by_subject (ADR-0017 D7). Kept until the follow-up
--     drops it with users.password_hash (its consumers are outside claude-db's zone); it no longer
--     reads the hash (app_definer has no SELECT on that column), the column is always NULL.

GRANT CREATE ON SCHEMA public TO app_definer;
SET LOCAL ROLE app_definer;

CREATE OR REPLACE FUNCTION auth_resolve_session(p_token_hash bytea)
RETURNS TABLE (user_id uuid, tenant_id uuid, expires_at timestamptz)
LANGUAGE sql STABLE SECURITY DEFINER
SET search_path = pg_catalog, public, pg_temp
AS $fn$
    SELECT s.user_id, s.tenant_id, s.expires_at
    FROM public.sessions AS s
    JOIN public.users AS u ON u.id = s.user_id AND u.status = 'active'
    JOIN public.tenants AS t ON t.id = s.tenant_id AND t.status = 'active'
    JOIN public.user_memberships AS m
      ON m.tenant_id = s.tenant_id AND m.user_id = s.user_id AND m.status = 'active'
    WHERE s.token_hash = p_token_hash
      AND s.revoked_at IS NULL
      AND s.expires_at > clock_timestamp()
      AND s.idle_expires_at > clock_timestamp()
      AND (s.mfa_verified OR NOT public.auth_mfa_required(s.user_id, s.tenant_id));
$fn$;

CREATE OR REPLACE FUNCTION auth_find_user(p_email text)
RETURNS TABLE (user_id uuid, password_hash text, mfa_enabled boolean, status text)
LANGUAGE sql STABLE SECURITY DEFINER
SET search_path = pg_catalog, public, pg_temp
AS $fn$
    SELECT u.id, NULL::text, u.mfa_enabled, u.status
    FROM public.users AS u
    WHERE u.email = lower(btrim(p_email));
$fn$;

RESET ROLE;
REVOKE CREATE ON SCHEMA public FROM app_definer;
