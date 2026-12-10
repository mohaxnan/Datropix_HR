-- T-0090 · Phase 2 schema A, part 1: tables of the `tenancy` crate (spec platform-core §3, §7;
-- domain-model §1 and §10). Every table here is tenant-owned and follows the 0006 + 0007 pattern:
--   tenant_id NOT NULL + FK · id DEFAULT gen_random_uuid() · UNIQUE (tenant_id, id)
--   ENABLE + FORCE RLS · policy tenant_isolation (NULLIF expression) for USING and WITH CHECK
--   column-level INSERT / UPDATE grants that never include id, tenant_id (on UPDATE), created_at, updated_at
-- app_user and app_worker get the same rights (ADR-0002 A1.2).
-- "Who changed it" lives in audit_events (0010), written in the same transaction (spec §10); these
-- tables carry no app-asserted created_by / updated_by columns.

-- updated_at is set by the database, never by the caller. A plain (SECURITY INVOKER) trigger function:
-- owned by app_migrator, no EXECUTE for anyone (0001 default privileges); a trigger fires without it.
CREATE FUNCTION set_updated_at() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    NEW.updated_at := now();
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION set_updated_at() FROM PUBLIC;

-- Legal entities (establishments) of a tenant: gov fields #1-7 of knowledge/gov-integrations.md §8.
-- Identifiers are strings (leading zeros). Uniqueness is per tenant only: a key that spans tenants
-- would answer "this number exists in another company" (security S3).
CREATE TABLE legal_entities (
    id                         uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                  uuid        NOT NULL REFERENCES tenants (id),
    name_ar                    text        NOT NULL CHECK (char_length(name_ar) BETWEEN 1 AND 200),
    name_en                    text        NOT NULL CHECK (char_length(name_en) BETWEEN 1 AND 200),
    status                     text        NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'inactive')),
    -- #1 Unified National Number (700): 10 digits, starts with 7.
    unified_number             text        CHECK (unified_number ~ '^7[0-9]{9}$'),
    -- #2 Commercial Registration (legacy). CR no longer expires: the annual confirmation date is kept.
    cr_number                  text        CHECK (cr_number ~ '^[0-9]{1,20}$'),
    cr_confirmed_on            date,
    -- #3 MHRSD establishment number: labor office and sequence kept apart, plus the display form.
    mhrsd_office_code          text        CHECK (mhrsd_office_code ~ '^[0-9]{1,10}$'),
    mhrsd_sequence             text        CHECK (mhrsd_sequence ~ '^[0-9]{1,20}$'),
    mhrsd_establishment_no     text        GENERATED ALWAYS AS (mhrsd_office_code || '-' || mhrsd_sequence) STORED,
    -- #4 GOSI establishment registration number (per branch: branches come with a later card).
    gosi_registration_no       text        CHECK (gosi_registration_no ~ '^[0-9A-Za-z-]{1,30}$'),
    -- #5 Muqeem / MOI establishment number (exact identifier UNVERIFIED: nullable, loose format).
    muqeem_establishment_no    text        CHECK (muqeem_establishment_no ~ '^[0-9A-Za-z-]{1,30}$'),
    -- #6 Payroll IBAN, field-encrypted (ADR-0013): AES-256-GCM ciphertext, HMAC-SHA256 blind index,
    -- last 4 for display, tenant DEK version. All four together or none.
    payroll_iban_enc           bytea       CHECK (octet_length(payroll_iban_enc) BETWEEN 29 AND 512),
    payroll_iban_bidx          bytea       CHECK (octet_length(payroll_iban_bidx) = 32),
    payroll_iban_last4         text        CHECK (payroll_iban_last4 ~ '^[0-9A-Z]{4}$'),
    payroll_iban_key_version   integer     CHECK (payroll_iban_key_version >= 1),
    -- #6 bank SARIE id of the payroll bank.
    payroll_bank_sarie_id      text        CHECK (payroll_bank_sarie_id ~ '^[0-9A-Z]{1,12}$'),
    -- #7 National address of the establishment (structure of gov field #16). Not personal data.
    address_building_no        text        CHECK (address_building_no ~ '^[0-9]{4}$'),
    address_street             text        CHECK (char_length(address_street) BETWEEN 1 AND 200),
    address_district           text        CHECK (char_length(address_district) BETWEEN 1 AND 200),
    address_city               text        CHECK (char_length(address_city) BETWEEN 1 AND 100),
    address_postal_code        text        CHECK (address_postal_code ~ '^[0-9]{5}$'),
    address_additional_no      text        CHECK (address_additional_no ~ '^[0-9]{4}$'),
    address_short              text        CHECK (address_short ~ '^[A-Z]{4}[0-9]{4}$'),
    created_at                 timestamptz NOT NULL DEFAULT now(),
    updated_at                 timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, unified_number),
    CHECK ((mhrsd_office_code IS NULL) = (mhrsd_sequence IS NULL)),
    CHECK (num_nulls(payroll_iban_enc, payroll_iban_bidx, payroll_iban_last4, payroll_iban_key_version) IN (0, 4))
);
CREATE INDEX legal_entities_iban_bidx ON legal_entities (tenant_id, payroll_iban_bidx)
    WHERE payroll_iban_bidx IS NOT NULL;
CREATE TRIGGER legal_entities_updated_at BEFORE UPDATE ON legal_entities
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE legal_entities IS
    'Tenant-owned. Establishments of a company (gov fields #1-7 + national address). IBAN field-encrypted (ADR-0013).';

-- Company settings (spec §7): one typed value per key. value_type says what the JSON holds; the
-- service layer owns the key list, defaults and per-key validation (schema_version per key).
CREATE TABLE tenant_settings (
    id              uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       uuid        NOT NULL REFERENCES tenants (id),
    key             text        NOT NULL CHECK (char_length(key) <= 100
                                                AND key ~ '^[a-z][a-z0-9_]*(\.[a-z][a-z0-9_]*)*$'),
    value_type      text        NOT NULL CHECK (value_type IN
                                    ('string', 'integer', 'boolean', 'string_list', 'integer_list', 'object')),
    value           jsonb       NOT NULL CHECK (octet_length(value::text) <= 16384),
    schema_version  integer     NOT NULL DEFAULT 1 CHECK (schema_version >= 1),
    created_at      timestamptz NOT NULL DEFAULT now(),
    updated_at      timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, key),
    CHECK (CASE value_type
        WHEN 'string'       THEN jsonb_typeof(value) = 'string'
        WHEN 'integer'      THEN jsonb_typeof(value) = 'number' AND jsonb_path_match(value, '$.floor() == $')
        WHEN 'boolean'      THEN jsonb_typeof(value) = 'boolean'
        WHEN 'string_list'  THEN jsonb_typeof(value) = 'array'
                                 AND NOT jsonb_path_exists(value, '$[*] ? (@.type() != "string")')
        WHEN 'integer_list' THEN jsonb_typeof(value) = 'array'
                                 AND NOT jsonb_path_exists(value, '$[*] ? (@.type() != "number" || @.floor() != @)')
        WHEN 'object'       THEN jsonb_typeof(value) = 'object'
    END)
);
CREATE TRIGGER tenant_settings_updated_at BEFORE UPDATE ON tenant_settings
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE tenant_settings IS 'Tenant-owned. Typed company settings (spec §7); key list and defaults live in the tenancy crate.';

-- Feature flags per tenant. source: PLAN = set from the subscription plan, TENANT = tenant override.
-- A key without a row means "the default in code".
CREATE TABLE feature_flags (
    id          uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id   uuid        NOT NULL REFERENCES tenants (id),
    key         text        NOT NULL CHECK (char_length(key) <= 100
                                            AND key ~ '^[a-z][a-z0-9_]*(\.[a-z][a-z0-9_]*)*$'),
    enabled     boolean     NOT NULL,
    source      text        NOT NULL DEFAULT 'TENANT' CHECK (source IN ('PLAN', 'TENANT')),
    created_at  timestamptz NOT NULL DEFAULT now(),
    updated_at  timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, key)
);
CREATE TRIGGER feature_flags_updated_at BEFORE UPDATE ON feature_flags
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE feature_flags IS 'Tenant-owned. Feature flag values per tenant (plan-derived or tenant override).';

-- RLS -------------------------------------------------------------------------------------------

ALTER TABLE legal_entities ENABLE ROW LEVEL SECURITY;
ALTER TABLE legal_entities FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON legal_entities
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE tenant_settings ENABLE ROW LEVEL SECURITY;
ALTER TABLE tenant_settings FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON tenant_settings
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE feature_flags ENABLE ROW LEVEL SECURITY;
ALTER TABLE feature_flags FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON feature_flags
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- Grants ----------------------------------------------------------------------------------------
-- Legal entities are deactivated (status), never deleted: employees and payroll will reference them.

GRANT SELECT ON legal_entities, tenant_settings, feature_flags TO app_user, app_worker;

GRANT INSERT (tenant_id, name_ar, name_en, status, unified_number, cr_number, cr_confirmed_on,
              mhrsd_office_code, mhrsd_sequence, gosi_registration_no, muqeem_establishment_no,
              payroll_iban_enc, payroll_iban_bidx, payroll_iban_last4, payroll_iban_key_version,
              payroll_bank_sarie_id, address_building_no, address_street, address_district, address_city,
              address_postal_code, address_additional_no, address_short)
    ON legal_entities TO app_user, app_worker;
GRANT UPDATE (name_ar, name_en, status, unified_number, cr_number, cr_confirmed_on,
              mhrsd_office_code, mhrsd_sequence, gosi_registration_no, muqeem_establishment_no,
              payroll_iban_enc, payroll_iban_bidx, payroll_iban_last4, payroll_iban_key_version,
              payroll_bank_sarie_id, address_building_no, address_street, address_district, address_city,
              address_postal_code, address_additional_no, address_short)
    ON legal_entities TO app_user, app_worker;

-- A setting's key and type are fixed once written; a new type = new schema_version via DELETE + INSERT.
GRANT INSERT (tenant_id, key, value_type, value, schema_version) ON tenant_settings TO app_user, app_worker;
GRANT UPDATE (value, schema_version) ON tenant_settings TO app_user, app_worker;
GRANT DELETE ON tenant_settings TO app_user, app_worker;

GRANT INSERT (tenant_id, key, enabled, source) ON feature_flags TO app_user, app_worker;
GRANT UPDATE (enabled, source) ON feature_flags TO app_user, app_worker;
GRANT DELETE ON feature_flags TO app_user, app_worker;
