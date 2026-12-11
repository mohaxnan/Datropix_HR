-- T-0109 · Phase 2 wave 2: the `secrets` crate's per-tenant keys (ADR-0013 points 1, 4, 5, 6 and its
-- 2026-12-11 amendment "one KMS key per tenant"; T-0040 AC-K1..K5), plus the tenant secrets store
-- (module-boundaries `secrets`: put / get / revoke by name).
--
-- Key hierarchy (envelope encryption):
--   tenant_keks        one key-encryption key (KEK) per tenant: in staging/production its own AWS KMS
--                      key (`kek_ref` = the key's alias), in local/test a key derived from the local
--                      dev key. Never key material, only the reference.
--   tenant_data_keys   per-tenant data keys (DEKs) per purpose and version, stored only WRAPPED by the
--                      tenant's KEK with the context tenant + purpose + version.
--   tenant_secrets     named tenant secrets (connector sessions, API credentials), sealed with the
--                      tenant's `field_enc` DEK.
--
-- Purposes of a data key (a key is never used for two purposes, T-0040 TM-43 / AC-K3):
--   field_enc    AES-256-GCM data key for encrypted columns (`enc`), audit PII and tenant_secrets
--   blind_index  HMAC-SHA256 key for exact-match search columns (`bidx`)
--
-- Data key lifecycle (trigger below, also for the table owner):
--   active        exactly one per (tenant, purpose); new data is encrypted with it
--   decrypt_only  an older version after a rotation; still opens old data (point 6)
--   destroyed     crypto-shred (only through the `secrets_shred_tenant` door): `wrapped_key` is gone.
--
-- What a crypto-shred destroys, and when (corrects the first version of this file):
--   * the LIVE database: at once, in the shred transaction (every wrapped DEK of the tenant is erased,
--     the tenant's KEK row is marked `shredded`, no key can ever be created for it again);
--   * BACKUPS: a backup still holds the wrapped DEKs, but they unwrap only with the tenant's own KMS
--     key. After the shred the worker schedules that key's deletion in KMS (`deletion_requested_at`):
--     from that moment KMS refuses to use it, and when the KMS waiting period ends
--     (`deletion_due_at`, 7–30 days) the key is gone and every backup of the tenant is unreadable
--     for good. Until then only KMS CancelKeyDeletion (never granted to the runtime) could revive it.
--   * local/test: the local KEK cannot be destroyed; it is refused in staging/production.
--
-- Doors (SECURITY DEFINER, owner app_definer, rows in backend/crates/db/SYSTEM_FUNCTIONS.md):
--   secrets_register_tenant_kek(kek_ref)        app_user, app_worker   first use / tenant create
--   secrets_shred_tenant(requested_by, request) app_worker             the ONLY way to destroy keys
--   secrets_record_kek_deletion(pending_days)   app_worker             KMS deletion accepted
-- The runtime roles cannot write tenant_keks at all, and cannot write `wrapped_key` / `destroyed_at`
-- of tenant_data_keys (security review H1 of PR #247).

-- tenant_keks -----------------------------------------------------------------------------------

CREATE TABLE tenant_keks (
    id                     uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id              uuid        NOT NULL UNIQUE REFERENCES tenants (id),
    kek_ref                text        CHECK (char_length(kek_ref) BETWEEN 1 AND 512),
    status                 text        NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'shredded')),
    created_at             timestamptz NOT NULL DEFAULT clock_timestamp(),
    shredded_at            timestamptz,
    deletion_requested_at  timestamptz,
    deletion_due_at        timestamptz,
    UNIQUE (tenant_id, id),
    -- A tenant shredded before it ever had a KEK keeps a tombstone without a reference.
    CHECK (kek_ref IS NOT NULL OR status = 'shredded'),
    CHECK ((status = 'shredded') = (shredded_at IS NOT NULL)),
    CHECK (deletion_requested_at IS NULL OR (status = 'shredded' AND kek_ref IS NOT NULL)),
    CHECK ((deletion_requested_at IS NULL) = (deletion_due_at IS NULL)),
    CHECK (deletion_due_at IS NULL OR deletion_due_at >= deletion_requested_at + interval '7 days')
);
COMMENT ON TABLE tenant_keks IS
    'Tenant-owned. The tenant''s key-encryption key reference (KMS key per tenant, ADR-0013 amendment). Written by secrets_* doors only.';

-- Lifecycle guard. Plain trigger function (SECURITY INVOKER), no EXECUTE for anyone. The doors run
-- as app_definer; every other writer (including the table owner) may only add an active row.
CREATE FUNCTION tenant_keks_lifecycle() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF TG_OP = 'DELETE' OR TG_OP = 'TRUNCATE' THEN
        RAISE EXCEPTION 'tenant_keks rows are never deleted (% refused)', TG_OP USING ERRCODE = '42501';
    END IF;
    IF TG_OP = 'INSERT' THEN
        IF current_user <> 'app_definer'
           AND (NEW.status <> 'active' OR NEW.shredded_at IS NOT NULL OR NEW.deletion_requested_at IS NOT NULL) THEN
            RAISE EXCEPTION 'a tenant KEK starts active' USING ERRCODE = '42501';
        END IF;
        RETURN NEW;
    END IF;
    -- UPDATE
    IF NEW.id <> OLD.id OR NEW.tenant_id <> OLD.tenant_id OR NEW.kek_ref IS DISTINCT FROM OLD.kek_ref
       OR NEW.created_at <> OLD.created_at THEN
        RAISE EXCEPTION 'a tenant KEK reference never changes' USING ERRCODE = '42501';
    END IF;
    IF current_user <> 'app_definer' THEN
        RAISE EXCEPTION 'tenant_keks changes only through the secrets doors' USING ERRCODE = '42501';
    END IF;
    IF OLD.status = 'shredded' AND (NEW.status <> 'shredded' OR NEW.shredded_at <> OLD.shredded_at) THEN
        RAISE EXCEPTION 'a shredded tenant KEK is final' USING ERRCODE = '42501';
    END IF;
    IF OLD.deletion_requested_at IS NOT NULL
       AND (NEW.deletion_requested_at <> OLD.deletion_requested_at OR NEW.deletion_due_at <> OLD.deletion_due_at) THEN
        RAISE EXCEPTION 'a KMS deletion request is recorded once' USING ERRCODE = '42501';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION tenant_keks_lifecycle() FROM PUBLIC;

CREATE TRIGGER tenant_keks_lifecycle_row BEFORE INSERT OR UPDATE OR DELETE ON tenant_keks
    FOR EACH ROW EXECUTE FUNCTION tenant_keks_lifecycle();
CREATE TRIGGER tenant_keks_lifecycle_truncate BEFORE TRUNCATE ON tenant_keks
    FOR EACH STATEMENT EXECUTE FUNCTION tenant_keks_lifecycle();

-- tenant_data_keys ------------------------------------------------------------------------------
--
-- `kek_id` = the tenant KEK reference the key was wrapped with. `encryptions` counts AES-GCM
-- encryptions under a field_enc version, so the crate rotates well before the 2^32 random-nonce
-- limit (AC-K2). It only ever grows.

CREATE TABLE tenant_data_keys (
    id            uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id     uuid        NOT NULL REFERENCES tenants (id),
    purpose       text        NOT NULL CHECK (purpose IN ('field_enc', 'blind_index')),
    version       integer     NOT NULL CHECK (version >= 1),
    status        text        NOT NULL CHECK (status IN ('active', 'decrypt_only', 'destroyed')),
    kek_id        text        NOT NULL CHECK (char_length(kek_id) BETWEEN 1 AND 512),
    wrapped_key   bytea       CHECK (octet_length(wrapped_key) BETWEEN 32 AND 4096),
    encryptions   bigint      NOT NULL DEFAULT 0 CHECK (encryptions >= 0),
    created_at    timestamptz NOT NULL DEFAULT clock_timestamp(),
    destroyed_at  timestamptz,
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, purpose, version),
    CHECK ((status = 'destroyed') = (wrapped_key IS NULL)),
    CHECK ((status = 'destroyed') = (destroyed_at IS NOT NULL))
);
CREATE UNIQUE INDEX tenant_data_keys_one_active ON tenant_data_keys (tenant_id, purpose)
    WHERE status = 'active';
COMMENT ON TABLE tenant_data_keys IS
    'Tenant-owned. Wrapped per-tenant data keys (ADR-0013). Destroyed only by secrets_shred_tenant (crypto-shred).';

-- Lifecycle guard. Plain trigger function (SECURITY INVOKER), no EXECUTE for anyone.
-- A new key takes the tenant's shred lock in SHARED mode and then re-reads tenant_keks (a new snapshot
-- per statement): a key inserted concurrently with a shred either commits before the shred (and is
-- destroyed by it) or waits and is refused (security review L1).
CREATE FUNCTION tenant_data_keys_lifecycle() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
DECLARE
    v_status text;
    v_ref text;
BEGIN
    IF TG_OP = 'INSERT' THEN
        IF NEW.status <> 'active' OR NEW.encryptions <> 0 OR NEW.destroyed_at IS NOT NULL THEN
            RAISE EXCEPTION 'a new data key starts active and unused' USING ERRCODE = '23514';
        END IF;
        PERFORM pg_advisory_xact_lock_shared(hashtextextended('secrets.shred.' || NEW.tenant_id::text, 0));
        SELECT k.status, k.kek_ref INTO v_status, v_ref FROM tenant_keks AS k WHERE k.tenant_id = NEW.tenant_id;
        IF v_status = 'shredded' OR EXISTS (SELECT 1 FROM tenant_data_keys
                                            WHERE tenant_id = NEW.tenant_id AND status = 'destroyed') THEN
            RAISE EXCEPTION 'tenant keys were destroyed (crypto-shred is final)' USING ERRCODE = '42501';
        END IF;
        IF v_ref IS NOT NULL AND v_ref <> NEW.kek_id THEN
            RAISE EXCEPTION 'a data key is wrapped by its tenant''s KEK' USING ERRCODE = '42501';
        END IF;
        RETURN NEW;
    END IF;
    IF TG_OP = 'DELETE' OR TG_OP = 'TRUNCATE' THEN
        RAISE EXCEPTION 'tenant_data_keys rows are never deleted (% refused)', TG_OP USING ERRCODE = '42501';
    END IF;
    -- UPDATE
    IF OLD.status = 'destroyed' THEN
        RAISE EXCEPTION 'a destroyed data key is final' USING ERRCODE = '42501';
    END IF;
    IF NEW.id <> OLD.id OR NEW.tenant_id <> OLD.tenant_id OR NEW.purpose <> OLD.purpose
       OR NEW.version <> OLD.version OR NEW.kek_id <> OLD.kek_id OR NEW.created_at <> OLD.created_at
       OR NEW.encryptions < OLD.encryptions THEN
        RAISE EXCEPTION 'only the lifecycle of a data key may change' USING ERRCODE = '42501';
    END IF;
    IF NEW.status = 'destroyed' THEN
        IF current_user <> 'app_definer' THEN
            RAISE EXCEPTION 'data keys are destroyed only through secrets_shred_tenant' USING ERRCODE = '42501';
        END IF;
        RETURN NEW; -- the CHECKs require wrapped_key NULL and destroyed_at set
    END IF;
    IF NEW.wrapped_key IS DISTINCT FROM OLD.wrapped_key
       OR (NEW.status <> OLD.status AND NOT (OLD.status = 'active' AND NEW.status = 'decrypt_only')) THEN
        RAISE EXCEPTION 'data key transition %->% refused', OLD.status, NEW.status USING ERRCODE = '42501';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION tenant_data_keys_lifecycle() FROM PUBLIC;

CREATE TRIGGER tenant_data_keys_lifecycle_row BEFORE INSERT OR UPDATE OR DELETE ON tenant_data_keys
    FOR EACH ROW EXECUTE FUNCTION tenant_data_keys_lifecycle();
CREATE TRIGGER tenant_data_keys_lifecycle_truncate BEFORE TRUNCATE ON tenant_data_keys
    FOR EACH STATEMENT EXECUTE FUNCTION tenant_data_keys_lifecycle();

-- tenant_secrets --------------------------------------------------------------------------------
--
-- One row = one version of one named secret. `ciphertext` = AES-256-GCM under the tenant's field_enc
-- key, AAD = tenant + table + column + name + version. put = revoke the active version + insert the
-- next; revoke = erase the ciphertext (final). Reads are audited by the crate.

CREATE TABLE tenant_secrets (
    id          uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id   uuid        NOT NULL REFERENCES tenants (id),
    name        text        NOT NULL CHECK (name ~ '^[a-z][a-z0-9_.-]{0,127}$'),
    version     integer     NOT NULL CHECK (version >= 1),
    status      text        NOT NULL CHECK (status IN ('active', 'revoked')),
    ciphertext  bytea       CHECK (octet_length(ciphertext) BETWEEN 33 AND 65536),
    created_at  timestamptz NOT NULL DEFAULT clock_timestamp(),
    revoked_at  timestamptz,
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, name, version),
    CHECK ((status = 'revoked') = (ciphertext IS NULL)),
    CHECK ((status = 'revoked') = (revoked_at IS NOT NULL))
);
CREATE UNIQUE INDEX tenant_secrets_one_active ON tenant_secrets (tenant_id, name) WHERE status = 'active';
COMMENT ON TABLE tenant_secrets IS
    'Tenant-owned. Named tenant secrets (connector sessions, credentials), field-encrypted (ADR-0013). Revoked = erased.';

CREATE FUNCTION tenant_secrets_lifecycle() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF TG_OP = 'DELETE' OR TG_OP = 'TRUNCATE' THEN
        RAISE EXCEPTION 'tenant_secrets rows are never deleted (% refused)', TG_OP USING ERRCODE = '42501';
    END IF;
    IF TG_OP = 'INSERT' THEN
        IF NEW.status <> 'active' OR NEW.revoked_at IS NOT NULL THEN
            RAISE EXCEPTION 'a new secret version starts active' USING ERRCODE = '23514';
        END IF;
        RETURN NEW;
    END IF;
    IF OLD.status = 'revoked' THEN
        RAISE EXCEPTION 'a revoked secret is final' USING ERRCODE = '42501';
    END IF;
    IF NEW.id <> OLD.id OR NEW.tenant_id <> OLD.tenant_id OR NEW.name <> OLD.name
       OR NEW.version <> OLD.version OR NEW.created_at <> OLD.created_at
       OR (NEW.status = 'active' AND NEW.ciphertext IS DISTINCT FROM OLD.ciphertext) THEN
        RAISE EXCEPTION 'only revoking a secret is allowed' USING ERRCODE = '42501';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION tenant_secrets_lifecycle() FROM PUBLIC;

CREATE TRIGGER tenant_secrets_lifecycle_row BEFORE INSERT OR UPDATE OR DELETE ON tenant_secrets
    FOR EACH ROW EXECUTE FUNCTION tenant_secrets_lifecycle();
CREATE TRIGGER tenant_secrets_lifecycle_truncate BEFORE TRUNCATE ON tenant_secrets
    FOR EACH STATEMENT EXECUTE FUNCTION tenant_secrets_lifecycle();

-- RLS (the doors run under the caller's tenant context too) ------------------------------------

ALTER TABLE tenant_keks ENABLE ROW LEVEL SECURITY;
ALTER TABLE tenant_keks FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON tenant_keks
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE tenant_data_keys ENABLE ROW LEVEL SECURITY;
ALTER TABLE tenant_data_keys FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON tenant_data_keys
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE tenant_secrets ENABLE ROW LEVEL SECURITY;
ALTER TABLE tenant_secrets FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON tenant_secrets
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- Grants ------------------------------------------------------------------------------------------

-- Runtime: read; tenant_keks only through the doors; data keys: new versions, rotation and the
-- nonce counter only (no wrapped_key / destroyed_at: no shred outside the door).
GRANT SELECT ON tenant_keks, tenant_data_keys, tenant_secrets TO app_user, app_worker;
GRANT INSERT (tenant_id, purpose, version, status, kek_id, wrapped_key)
    ON tenant_data_keys TO app_user, app_worker;
GRANT UPDATE (status, encryptions) ON tenant_data_keys TO app_user, app_worker;
GRANT INSERT (tenant_id, name, version, status, ciphertext) ON tenant_secrets TO app_user, app_worker;
GRANT UPDATE (status, ciphertext, revoked_at) ON tenant_secrets TO app_user, app_worker;

-- app_definer: exactly what the three doors need.
GRANT SELECT ON tenant_keks, tenant_data_keys TO app_definer;
GRANT INSERT (tenant_id, kek_ref, status, shredded_at) ON tenant_keks TO app_definer;
GRANT UPDATE (status, shredded_at, deletion_requested_at, deletion_due_at) ON tenant_keks TO app_definer;
GRANT UPDATE (status, wrapped_key, destroyed_at) ON tenant_data_keys TO app_definer;
GRANT INSERT (tenant_id, actor_kind, actor_user_id, actor_membership_id, action, entity_type, after_data, request_id)
    ON audit_events TO app_definer;

-- Doors -------------------------------------------------------------------------------------------

-- First use / tenant creation: records the tenant's KEK reference (the crate created the KMS key, or
-- found it by its alias). Idempotent and race-safe: returns the STORED reference (a concurrent first
-- use may have won; the caller then uses that one). NULL = the tenant was shredded (no new keys ever).
CREATE FUNCTION secrets_register_tenant_kek(p_kek_ref text)
RETURNS text
LANGUAGE plpgsql SECURITY DEFINER
SET search_path = pg_catalog, public, pg_temp
AS $fn$
DECLARE
    v_tenant uuid := NULLIF(current_setting('app.tenant_id', true), '')::uuid;
    v_status text;
    v_ref text;
BEGIN
    IF v_tenant IS NULL OR p_kek_ref IS NULL OR char_length(p_kek_ref) NOT BETWEEN 1 AND 512 THEN
        RAISE EXCEPTION 'secrets_register_tenant_kek needs a tenant transaction and a reference'
            USING ERRCODE = '22023';
    END IF;
    PERFORM pg_advisory_xact_lock_shared(hashtextextended('secrets.shred.' || v_tenant::text, 0));
    INSERT INTO public.tenant_keks (tenant_id, kek_ref) VALUES (v_tenant, p_kek_ref)
    ON CONFLICT (tenant_id) DO NOTHING;
    SELECT k.status, k.kek_ref INTO v_status, v_ref FROM public.tenant_keks AS k WHERE k.tenant_id = v_tenant;
    IF v_status IS DISTINCT FROM 'active' THEN
        RETURN NULL;
    END IF;
    RETURN v_ref;
END
$fn$;
SELECT migration_assign_definer('secrets_register_tenant_kek(text)', ARRAY['app_user', 'app_worker']);

-- Crypto-shred of the transaction's tenant (ADR-0013 point 1). The ONLY way to destroy keys.
-- Permission: p_requested_by must be an active member of this tenant holding the company-wide
-- `owner` role (the person who asked for the tenant's deletion). Otherwise: no row (refusal).
-- Effects, in the caller's transaction: every data key version destroyed (wrapped key erased), the
-- KEK row marked shredded (tombstone: no key can be created again), one audit event
-- `security_alert.data_key.destroy` by the requester. Idempotent: a second call destroys nothing,
-- writes no audit row and returns 0. Returns the KEK reference whose KMS deletion the caller then
-- schedules (NULL when the tenant never had one).
CREATE FUNCTION secrets_shred_tenant(p_requested_by uuid, p_request_id uuid)
RETURNS TABLE (versions_destroyed integer, kek_ref text)
LANGUAGE plpgsql SECURITY DEFINER
SET search_path = pg_catalog, public, pg_temp
AS $fn$
#variable_conflict use_column
DECLARE
    v_tenant uuid := NULLIF(current_setting('app.tenant_id', true), '')::uuid;
    v_membership uuid;
    v_was text;
    v_ref text;
    v_count integer;
BEGIN
    IF v_tenant IS NULL OR p_requested_by IS NULL THEN
        RAISE EXCEPTION 'secrets_shred_tenant needs a tenant transaction and a requester' USING ERRCODE = '22023';
    END IF;
    SELECT m.id INTO v_membership
    FROM public.user_memberships AS m
    JOIN public.membership_roles AS r ON r.tenant_id = m.tenant_id AND r.membership_id = m.id
    WHERE m.tenant_id = v_tenant AND m.user_id = p_requested_by AND m.status = 'active'
      AND r.role_code = 'owner' AND r.scope = 'ALL'
    ORDER BY m.id
    LIMIT 1;
    IF NOT FOUND THEN
        RETURN;
    END IF;
    -- Exclusive per-tenant lock: no data key or KEK registration can slip in during the shred.
    PERFORM pg_advisory_xact_lock(hashtextextended('secrets.shred.' || v_tenant::text, 0));
    SELECT k.status, k.kek_ref INTO v_was, v_ref FROM public.tenant_keks AS k WHERE k.tenant_id = v_tenant;
    IF v_was = 'shredded' THEN
        RETURN QUERY SELECT 0, v_ref;
        RETURN;
    END IF;
    IF v_was IS NULL THEN
        INSERT INTO public.tenant_keks (tenant_id, kek_ref, status, shredded_at)
        VALUES (v_tenant, NULL, 'shredded', clock_timestamp());
    ELSE
        UPDATE public.tenant_keks AS k SET status = 'shredded', shredded_at = clock_timestamp()
        WHERE k.tenant_id = v_tenant;
    END IF;
    UPDATE public.tenant_data_keys AS d
    SET status = 'destroyed', wrapped_key = NULL, destroyed_at = clock_timestamp()
    WHERE d.tenant_id = v_tenant AND d.status <> 'destroyed';
    GET DIAGNOSTICS v_count = ROW_COUNT;
    INSERT INTO public.audit_events (tenant_id, actor_kind, actor_user_id, actor_membership_id, action,
                                     entity_type, after_data, request_id)
    VALUES (v_tenant, 'USER', p_requested_by, v_membership, 'security_alert.data_key.destroy',
            'tenant_data_key',
            jsonb_build_object('versions_destroyed', v_count,
                               'kek_deletion', CASE WHEN v_ref IS NULL THEN 'none' ELSE 'to_schedule' END),
            p_request_id);
    RETURN QUERY SELECT v_count, v_ref;
END
$fn$;
SELECT migration_assign_definer('secrets_shred_tenant(uuid, uuid)', ARRAY['app_worker']);

-- After KMS accepted ScheduleKeyDeletion for the shredded tenant's KEK: records when the key will be
-- gone (now + p_pending_days, KMS allows 7..30). Once only; false when there is nothing to record.
CREATE FUNCTION secrets_record_kek_deletion(p_pending_days integer)
RETURNS boolean
LANGUAGE plpgsql SECURITY DEFINER
SET search_path = pg_catalog, public, pg_temp
AS $fn$
DECLARE
    v_tenant uuid := NULLIF(current_setting('app.tenant_id', true), '')::uuid;
    v_now constant timestamptz := clock_timestamp();
BEGIN
    IF v_tenant IS NULL OR p_pending_days IS NULL OR p_pending_days NOT BETWEEN 7 AND 30 THEN
        RAISE EXCEPTION 'secrets_record_kek_deletion needs a tenant transaction and 7..30 days'
            USING ERRCODE = '22023';
    END IF;
    UPDATE public.tenant_keks AS k
    SET deletion_requested_at = v_now, deletion_due_at = v_now + make_interval(days => p_pending_days)
    WHERE k.tenant_id = v_tenant AND k.status = 'shredded' AND k.kek_ref IS NOT NULL
      AND k.deletion_requested_at IS NULL;
    RETURN FOUND;
END
$fn$;
SELECT migration_assign_definer('secrets_record_kek_deletion(integer)', ARRAY['app_worker']);
