-- T-0245 · Session client kind (written by claude-backend, 0075 given by claude-orch; claude-db sign-off needed).
-- Which client a session was opened through: WEB (the browser app) or MOBILE_APP (the phone app, Phase 5).
-- The server writes it at sign-in from the OIDC client the ID token was checked against; never from a request.
--
-- Expand only. Every existing session was opened by the web client, so the column default WEB is true for them
-- and nobody is signed out. WEB is also the kind with fewer rights (T-0242: only an app session may punch as the
-- phone), so the default never widens what a session may do.
--
--   sessions.client_kind            new column, NOT NULL DEFAULT 'WEB', CHECK WEB / MOBILE_APP
--   auth_create_session             new signature: + p_client_kind text DEFAULT 'WEB' (last). The 10-argument
--                                   version is dropped; a caller that sends 10 arguments (the binary before this
--                                   change during a deploy) gets WEB through the parameter default.
--   auth_switch_session             same signature, new body: the new session keeps the old one's kind
--   auth_resolve_session            result + client_kind (a changed result = drop + create + assign again, the
--                                   0012 auth_list_memberships way); same filters as 0012

ALTER TABLE sessions
    ADD COLUMN client_kind text NOT NULL DEFAULT 'WEB'
        CONSTRAINT sessions_client_kind_known CHECK (client_kind IN ('WEB', 'MOBILE_APP'));
COMMENT ON COLUMN sessions.client_kind IS
    'T-0245: client the session was opened through (WEB / MOBILE_APP), set by auth_create_session from the checked OIDC client; a switch keeps it.';

GRANT INSERT (client_kind) ON sessions TO app_definer;

DROP FUNCTION auth_create_session(text, text, uuid, bytea, timestamptz, boolean, text, integer, integer, bytea);

-- Same rules as 0012; the one change: the session row records p_client_kind (unknown kind: the CHECK refuses).
CREATE FUNCTION auth_create_session(p_issuer text, p_subject text, p_tenant_id uuid, p_token_hash bytea,
                                    p_authenticated_at timestamptz, p_mfa_verified boolean, p_kc_sid text,
                                    p_idle_s integer, p_absolute_s integer, p_replace_token_hash bytea,
                                    p_client_kind text DEFAULT 'WEB')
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
                                      idle_timeout_s, idle_expires_at, last_seen_at, kc_sid, client_kind)
    VALUES (p_token_hash, v_user, p_tenant_id, v_expires, v_auth, coalesce(p_mfa_verified, false),
            v_idle, v_idle_expires, v_now, p_kc_sid, p_client_kind)
    RETURNING s.id INTO v_session;
    RETURN QUERY SELECT v_session, v_user, v_expires, v_idle_expires;
END
$fn$;
SELECT migration_assign_definer(
    'auth_create_session(text, text, uuid, bytea, timestamptz, boolean, text, integer, integer, bytea, text)',
    ARRAY['app_user']);

DROP FUNCTION auth_resolve_session(bytea);

CREATE FUNCTION auth_resolve_session(p_token_hash bytea)
RETURNS TABLE (user_id uuid, tenant_id uuid, expires_at timestamptz, client_kind text)
LANGUAGE sql STABLE SECURITY DEFINER
SET search_path = pg_catalog, public, pg_temp
AS $fn$
    SELECT s.user_id, s.tenant_id, s.expires_at, s.client_kind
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
SELECT migration_assign_definer('auth_resolve_session(bytea)', ARRAY['app_user']);

-- Same signature, new body (replaced in place as its owner, the 0007 / 0012 way): the one change is that the
-- new session copies the old one's client_kind (a company switch never changes the client).
GRANT CREATE ON SCHEMA public TO app_definer;
SET LOCAL ROLE app_definer;

CREATE OR REPLACE FUNCTION auth_switch_session(p_old_token_hash bytea, p_tenant_id uuid, p_new_token_hash bytea,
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
                                      idle_timeout_s, idle_expires_at, last_seen_at, kc_sid, client_kind)
    VALUES (p_new_token_hash, v_old.user_id, p_tenant_id, v_expires, v_old.authenticated_at,
            v_old.mfa_verified, v_idle, v_idle_expires, v_now, v_old.kc_sid, v_old.client_kind)
    RETURNING s.id INTO v_session;
    RETURN QUERY SELECT v_session, p_tenant_id, v_expires, v_idle_expires;
END
$fn$;

RESET ROLE;
REVOKE CREATE ON SCHEMA public FROM app_definer;
