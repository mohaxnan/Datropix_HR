-- T-0090 · Phase 2 schema A, part 3: the append-only audit log of the `audit` crate
-- (spec platform-core §10; domain-model §1 AuditEvent; ADR-0013 §2 audit before/after).
--
-- Append-only, two layers:
--   1. Grants: the runtime roles may SELECT and INSERT (named columns) only. No UPDATE, DELETE,
--      TRUNCATE for any app role (tests/platform_schema.rs checks the privileges and the refusals).
--   2. Trigger: even the table owner cannot DELETE / TRUNCATE or change the skeleton. The one UPDATE
--      the trigger lets through is a crypto-shred: setting the encrypted PII columns to NULL and
--      changing nothing else (ADR-0013: legal destruction keeps the who/what/when skeleton). No
--      runtime role can run it today; the privacy center (later card) gets a narrow path for it.
--
-- Columns:
--   occurred_at   set by the database (wall clock), never by the caller
--   actor_*       who: kind + user + membership. No FKs: the skeleton must outlive the user / membership.
--   action        `module.resource.verb` style code, e.g. `tenancy.setting.update`
--   entity_*      what: type + id (id optional: e.g. a failed login has no entity row)
--   before_data / after_data          non-PII changed values (plain JSON)
--   before_pii_enc / after_pii_enc    PII changed values: AES-256-GCM ciphertext of a JSON object under the
--                                     tenant DEK (ADR-0013); pii_key_version = DEK version used
--   request_id, ip                    request correlation and client address

CREATE TABLE audit_events (
    id                   uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id            uuid        NOT NULL REFERENCES tenants (id),
    occurred_at          timestamptz NOT NULL DEFAULT clock_timestamp(),
    actor_kind           text        NOT NULL CHECK (actor_kind IN ('USER', 'SYSTEM', 'PLATFORM')),
    actor_user_id        uuid,
    actor_membership_id  uuid,
    action               text        NOT NULL CHECK (char_length(action) <= 100
                                                     AND action ~ '^[a-z][a-z0-9_]*(\.[a-z][a-z0-9_]*){1,3}$'),
    entity_type          text        NOT NULL CHECK (entity_type ~ '^[a-z][a-z0-9_]{0,62}$'),
    entity_id            uuid,
    before_data          jsonb       CHECK (jsonb_typeof(before_data) = 'object' AND octet_length(before_data::text) <= 65536),
    after_data           jsonb       CHECK (jsonb_typeof(after_data) = 'object' AND octet_length(after_data::text) <= 65536),
    before_pii_enc       bytea       CHECK (octet_length(before_pii_enc) BETWEEN 29 AND 65536),
    after_pii_enc        bytea       CHECK (octet_length(after_pii_enc) BETWEEN 29 AND 65536),
    pii_key_version      integer     CHECK (pii_key_version >= 1),
    request_id           uuid,
    ip                   inet,
    UNIQUE (tenant_id, id),
    -- A USER actor names the user; SYSTEM (jobs) and PLATFORM (platform admin) may not have one.
    CHECK (actor_kind <> 'USER' OR actor_user_id IS NOT NULL),
    -- The key version is present exactly when some PII ciphertext is.
    CHECK ((pii_key_version IS NOT NULL) = (before_pii_enc IS NOT NULL OR after_pii_enc IS NOT NULL))
);
CREATE INDEX audit_events_time ON audit_events (tenant_id, occurred_at DESC, id);
CREATE INDEX audit_events_entity ON audit_events (tenant_id, entity_type, entity_id, occurred_at DESC)
    WHERE entity_id IS NOT NULL;
CREATE INDEX audit_events_actor ON audit_events (tenant_id, actor_user_id, occurred_at DESC)
    WHERE actor_user_id IS NOT NULL;
COMMENT ON TABLE audit_events IS
    'Tenant-owned. Append-only audit log (who, what, when, before/after). PII values field-encrypted (ADR-0013).';

-- Layer 2: owner-proof append-only. Plain trigger functions (SECURITY INVOKER), no EXECUTE for anyone.
CREATE FUNCTION audit_events_append_only() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF TG_OP = 'UPDATE'
       AND NEW.before_pii_enc IS NULL AND NEW.after_pii_enc IS NULL AND NEW.pii_key_version IS NULL
       AND (to_jsonb(NEW) - ARRAY['before_pii_enc', 'after_pii_enc', 'pii_key_version'])
           = (to_jsonb(OLD) - ARRAY['before_pii_enc', 'after_pii_enc', 'pii_key_version']) THEN
        RETURN NEW; -- crypto-shred of the PII values: the skeleton is unchanged
    END IF;
    RAISE EXCEPTION 'audit_events is append-only (% refused)', TG_OP USING ERRCODE = '42501';
END
$fn$;
REVOKE ALL ON FUNCTION audit_events_append_only() FROM PUBLIC;

CREATE TRIGGER audit_events_append_only_row BEFORE UPDATE OR DELETE ON audit_events
    FOR EACH ROW EXECUTE FUNCTION audit_events_append_only();
CREATE TRIGGER audit_events_append_only_truncate BEFORE TRUNCATE ON audit_events
    FOR EACH STATEMENT EXECUTE FUNCTION audit_events_append_only();

-- RLS -------------------------------------------------------------------------------------------

ALTER TABLE audit_events ENABLE ROW LEVEL SECURITY;
ALTER TABLE audit_events FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON audit_events
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- Grants: read + append only -----------------------------------------------------------------

GRANT SELECT ON audit_events TO app_user, app_worker;
GRANT INSERT (tenant_id, actor_kind, actor_user_id, actor_membership_id, action, entity_type, entity_id,
              before_data, after_data, before_pii_enc, after_pii_enc, pii_key_version, request_id, ip)
    ON audit_events TO app_user, app_worker;
