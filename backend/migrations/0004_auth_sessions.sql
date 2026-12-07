-- T-0009 · Sessions (global, ADR-0002 A1.1) and the three auth SECURITY DEFINER functions
-- (A1.3, A1.7). Each function: SET search_path, schema-qualified names, minimal columns,
-- EXECUTE for app_user only (set by migration_assign_definer), owned by app_definer, listed in
-- backend/crates/db/SYSTEM_FUNCTIONS.md.

CREATE TABLE sessions (
    id          uuid        PRIMARY KEY,
    -- SHA-256 of the session token; the token itself is never stored.
    token_hash  bytea       NOT NULL UNIQUE CHECK (octet_length(token_hash) = 32),
    user_id     uuid        NOT NULL,
    tenant_id   uuid        NOT NULL,
    created_at  timestamptz NOT NULL DEFAULT now(),
    expires_at  timestamptz NOT NULL,
    revoked_at  timestamptz,
    CHECK (expires_at > created_at),
    -- A session is bound to exactly ONE tenant the user is a member of (A1.4).
    FOREIGN KEY (tenant_id, user_id) REFERENCES user_memberships (tenant_id, user_id) ON DELETE CASCADE
);
COMMENT ON TABLE sessions IS 'Global (ADR-0002 A1.1). No direct grants; resolved via auth_resolve_session only.';
CREATE INDEX sessions_user_id ON sessions (user_id);

GRANT SELECT ON sessions TO app_definer;

-- Login step 1: identity by e-mail. No tenant data.
CREATE FUNCTION auth_find_user(p_email text)
RETURNS TABLE (user_id uuid, password_hash text, mfa_enabled boolean, status text)
LANGUAGE sql STABLE SECURITY DEFINER
SET search_path = pg_catalog, public, pg_temp
AS $fn$
    SELECT u.id, u.password_hash, u.mfa_enabled, u.status
    FROM public.users AS u
    WHERE u.email = lower(btrim(p_email));
$fn$;
SELECT migration_assign_definer('auth_find_user(text)', ARRAY['app_user']);

-- Login step 2: the tenants this user may enter (active membership in an active tenant).
CREATE FUNCTION auth_list_memberships(p_user_id uuid)
RETURNS TABLE (tenant_id uuid, tenant_name_ar text, tenant_name_en text, role_codes text[])
LANGUAGE sql STABLE SECURITY DEFINER
SET search_path = pg_catalog, public, pg_temp
AS $fn$
    SELECT t.id,
           t.name_ar,
           t.name_en,
           coalesce(array_agg(r.role_code ORDER BY r.role_code) FILTER (WHERE r.role_code IS NOT NULL),
                    '{}'::text[])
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

-- Every request: token hash -> (user, tenant, expiry). Unknown, expired, revoked, or a disabled user /
-- suspended tenant / suspended membership all resolve to NO row.
CREATE FUNCTION auth_resolve_session(p_token_hash bytea)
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
      AND s.expires_at > now();
$fn$;
SELECT migration_assign_definer('auth_resolve_session(bytea)', ARRAY['app_user']);
