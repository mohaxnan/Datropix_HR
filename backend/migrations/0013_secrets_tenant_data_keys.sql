-- T-0109 · Phase 2 wave 2: the `secrets` crate's per-tenant data keys (ADR-0013 points 1, 4, 5, 6;
-- T-0040 AC-K1..K5).
--
-- One row = one version of one tenant key. The key itself is never stored in plaintext: `wrapped_key`
-- is the key encrypted by the key-encryption key (AWS KMS in staging/production, a local dev key in
-- local/test), with the encryption context tenant + purpose + version. Without the KEK a row is useless.
--
-- Purposes (a key is never used for two purposes, T-0040 TM-43 / AC-K3):
--   field_enc    AES-256-GCM data key for encrypted columns (`enc`) and audit PII before/after
--   blind_index  HMAC-SHA256 key for exact-match search columns (`bidx`)
--
-- Lifecycle (enforced by the trigger below, also for the table owner):
--   active        exactly one per (tenant, purpose); new data is encrypted with it
--   decrypt_only  an older version after a rotation; still opens old data (point 6)
--   destroyed     crypto-shred: wrapped_key is gone, so every ciphertext under it in the database AND in
--                 every backup is unreadable (point 1). Final: a destroyed row never changes again, and
--                 a tenant with a destroyed key cannot get a new key (the tombstone stays).
--
-- `encryptions` counts AES-GCM encryptions under a field_enc version, so the crate rotates well before
-- the 2^32 random-nonce limit (AC-K2). It only ever grows.
--
-- Grants: the runtime roles read rows, insert new versions and change the lifecycle columns only.
-- No DELETE (a tombstone must survive), no UPDATE of tenant/purpose/version/kek_id.

CREATE TABLE tenant_data_keys (
    id            uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id     uuid        NOT NULL REFERENCES tenants (id),
    purpose       text        NOT NULL CHECK (purpose IN ('field_enc', 'blind_index')),
    version       integer     NOT NULL CHECK (version >= 1),
    status        text        NOT NULL CHECK (status IN ('active', 'decrypt_only', 'destroyed')),
    kek_id        text        NOT NULL CHECK (char_length(kek_id) BETWEEN 1 AND 256),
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
    'Tenant-owned. Wrapped per-tenant data keys (ADR-0013). Destroying a row crypto-shreds the tenant data under it.';

-- Lifecycle guard. Plain trigger functions (SECURITY INVOKER), no EXECUTE for anyone.
CREATE FUNCTION tenant_data_keys_lifecycle() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF TG_OP = 'INSERT' THEN
        IF NEW.status <> 'active' OR NEW.encryptions <> 0 OR NEW.destroyed_at IS NOT NULL THEN
            RAISE EXCEPTION 'a new data key starts active and unused' USING ERRCODE = '23514';
        END IF;
        IF EXISTS (SELECT 1 FROM tenant_data_keys
                   WHERE tenant_id = NEW.tenant_id AND status = 'destroyed') THEN
            RAISE EXCEPTION 'tenant keys were destroyed (crypto-shred is final)' USING ERRCODE = '42501';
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

-- RLS -------------------------------------------------------------------------------------------

ALTER TABLE tenant_data_keys ENABLE ROW LEVEL SECURITY;
ALTER TABLE tenant_data_keys FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON tenant_data_keys
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- Grants ------------------------------------------------------------------------------------------

GRANT SELECT ON tenant_data_keys TO app_user, app_worker;
GRANT INSERT (tenant_id, purpose, version, status, kek_id, wrapped_key)
    ON tenant_data_keys TO app_user, app_worker;
GRANT UPDATE (status, wrapped_key, encryptions, destroyed_at)
    ON tenant_data_keys TO app_user, app_worker;
