-- T-0009 · Global identity tables (ADR-0002 A1.1): no tenant_id, no RLS, NO direct grants to the
-- runtime roles. They are read only through the auth_* SECURITY DEFINER functions.
-- Minimal columns for the platform skeleton; Phase 2 (platform-core) adds plan, timezone, currency,
-- locale, MFA secrets etc. through new migrations.

CREATE TABLE tenants (
    id          uuid        PRIMARY KEY,
    name_ar     text        NOT NULL CHECK (char_length(name_ar) BETWEEN 1 AND 200),
    name_en     text        NOT NULL CHECK (char_length(name_en) BETWEEN 1 AND 200),
    status      text        NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'suspended')),
    created_at  timestamptz NOT NULL DEFAULT now()
);
COMMENT ON TABLE tenants IS 'Global (ADR-0002 A1.1). One subscribing company. Read via definer functions only.';

CREATE TABLE users (
    id             uuid        PRIMARY KEY,
    -- Stored normalized (trimmed, lower case); auth_find_user normalizes its input the same way.
    email          text        NOT NULL UNIQUE
                               CHECK (email = lower(btrim(email)) AND char_length(email) BETWEEN 3 AND 254),
    password_hash  text        NOT NULL CHECK (char_length(password_hash) BETWEEN 1 AND 512),
    mfa_enabled    boolean     NOT NULL DEFAULT false,
    status         text        NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'disabled')),
    created_at     timestamptz NOT NULL DEFAULT now()
);
COMMENT ON TABLE users IS 'Global (ADR-0002 A1.1). Login identity only, no HR data. Read via auth_find_user only.';

GRANT SELECT ON tenants, users TO app_definer;
