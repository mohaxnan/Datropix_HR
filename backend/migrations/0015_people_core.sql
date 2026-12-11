-- T-0117 · People core (domain-model §2, gov fields §7 / §10): tables of the `people` crate.
--   org_units           the company's organisation tree (parent_id, no cycles: checked by the crate)
--   positions           job titles ar/en + SSCO occupation code
--   employees           one person employed by ONE legal entity; identity numbers + IBAN field-encrypted
--   identity_documents  national ID / iqama / passport / …: number encrypted, issue/expiry DATE + Hijri as written
--   contracts           employment contracts: type, dates, probation end, weekly hours, pay in halalas
--   employment_events   append-only employment history (HIRE, TRANSFER, …)
-- Every table is tenant-owned and follows the 0006 + 0007 + 0008 pattern: tenant_id NOT NULL + FK,
-- id DEFAULT gen_random_uuid(), UNIQUE (tenant_id, id), composite FKs, ENABLE + FORCE RLS, policy
-- tenant_isolation, column-level grants without id / tenant_id (UPDATE) / timestamps. app_user and
-- app_worker get the same rights (ADR-0002 A1.2).
--
-- Field encryption (ADR-0013, secrets crate): `<x>_enc` = AES-256-GCM ciphertext bound to tenant + table +
-- column + row id; `<x>_bidx` = HMAC-SHA256 blind index (32 bytes) for exact-match search. Both are set
-- together or neither. The row id is part of the binding, so the crate inserts the row first and writes
-- the ciphertext in the same transaction.
-- Enum values are stored as the API codes (UPPER_SNAKE).
-- Hijri: `<date>_hijri` is the value as written when the source document is Hijri (CONSTRAINTS §6); the
-- calendar source is HIJRI exactly when it is not null. The DATE column always holds the Gregorian value.

-- org_units -------------------------------------------------------------------------------------

CREATE TABLE org_units (
    id          uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id   uuid        NOT NULL REFERENCES tenants (id),
    code        text        CHECK (code ~ '^[A-Za-z0-9_-]{1,30}$'),
    name_ar     text        NOT NULL CHECK (char_length(name_ar) BETWEEN 1 AND 200),
    name_en     text        NOT NULL CHECK (char_length(name_en) BETWEEN 1 AND 200),
    parent_id   uuid,
    created_at  timestamptz NOT NULL DEFAULT now(),
    updated_at  timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, code),
    CHECK (parent_id IS DISTINCT FROM id),
    FOREIGN KEY (tenant_id, parent_id) REFERENCES org_units (tenant_id, id)
);
CREATE INDEX org_units_parent ON org_units (tenant_id, parent_id);
CREATE TRIGGER org_units_updated_at BEFORE UPDATE ON org_units
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE org_units IS 'Tenant-owned. Organisation tree of a company (departments, sections).';

-- positions -------------------------------------------------------------------------------------

CREATE TABLE positions (
    id          uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id   uuid        NOT NULL REFERENCES tenants (id),
    title_ar    text        NOT NULL CHECK (char_length(title_ar) BETWEEN 1 AND 200),
    title_en    text        NOT NULL CHECK (char_length(title_en) BETWEEN 1 AND 200),
    -- Saudi Standard Classification of Occupations code (gov field: contract SSCO code).
    ssco_code   text        CHECK (ssco_code ~ '^[0-9]{4,10}$'),
    created_at  timestamptz NOT NULL DEFAULT now(),
    updated_at  timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id)
);
CREATE TRIGGER positions_updated_at BEFORE UPDATE ON positions
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE positions IS 'Tenant-owned. Job titles ar/en with the SSCO occupation code.';

-- employees -------------------------------------------------------------------------------------

CREATE TABLE employees (
    id                    uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id             uuid        NOT NULL REFERENCES tenants (id),
    -- Display code, unique within the company (NOT an identity across systems).
    employee_code         text        NOT NULL CHECK (employee_code ~ '^[A-Za-z0-9_-]{1,30}$'),
    first_name_ar         text        NOT NULL CHECK (char_length(first_name_ar) BETWEEN 1 AND 100),
    second_name_ar        text        CHECK (char_length(second_name_ar) BETWEEN 1 AND 100),
    third_name_ar         text        CHECK (char_length(third_name_ar) BETWEEN 1 AND 100),
    family_name_ar        text        NOT NULL CHECK (char_length(family_name_ar) BETWEEN 1 AND 100),
    first_name_en         text        NOT NULL CHECK (char_length(first_name_en) BETWEEN 1 AND 100),
    second_name_en        text        CHECK (char_length(second_name_en) BETWEEN 1 AND 100),
    third_name_en         text        CHECK (char_length(third_name_en) BETWEEN 1 AND 100),
    family_name_en        text        NOT NULL CHECK (char_length(family_name_en) BETWEEN 1 AND 100),
    -- Identity numbers and IBAN: encrypted + blind index (ADR-0013), never plaintext.
    national_id_enc       bytea       CHECK (octet_length(national_id_enc) BETWEEN 29 AND 512),
    national_id_bidx      bytea       CHECK (octet_length(national_id_bidx) = 32),
    iqama_number_enc      bytea       CHECK (octet_length(iqama_number_enc) BETWEEN 29 AND 512),
    iqama_number_bidx     bytea       CHECK (octet_length(iqama_number_bidx) = 32),
    passport_number_enc   bytea       CHECK (octet_length(passport_number_enc) BETWEEN 29 AND 512),
    passport_number_bidx  bytea       CHECK (octet_length(passport_number_bidx) = 32),
    iban_enc              bytea       CHECK (octet_length(iban_enc) BETWEEN 29 AND 512),
    iban_bidx             bytea       CHECK (octet_length(iban_bidx) = 32),
    -- ISO 3166-1 alpha-3 (SAU, EGY, …).
    nationality           text        NOT NULL CHECK (nationality ~ '^[A-Z]{3}$'),
    gender                text        NOT NULL CHECK (gender IN ('MALE', 'FEMALE')),
    birth_date            date,
    birth_date_hijri      text        CHECK (birth_date_hijri ~ '^(1[3-5][0-9]{2}|1600)-(0[1-9]|1[0-2])-(0[1-9]|[12][0-9]|30)$'),
    mobile                text        CHECK (mobile ~ '^\+?[0-9]{8,15}$'),
    status                text        NOT NULL DEFAULT 'ACTIVE' CHECK (status IN ('ACTIVE', 'INACTIVE')),
    hire_date             date        NOT NULL,
    end_date              date,
    legal_entity_id       uuid        NOT NULL,
    org_unit_id           uuid,
    position_id           uuid,
    manager_id            uuid,
    created_at            timestamptz NOT NULL DEFAULT now(),
    updated_at            timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, employee_code),
    CHECK (num_nulls(national_id_enc, national_id_bidx) IN (0, 2)),
    CHECK (num_nulls(iqama_number_enc, iqama_number_bidx) IN (0, 2)),
    CHECK (num_nulls(passport_number_enc, passport_number_bidx) IN (0, 2)),
    CHECK (num_nulls(iban_enc, iban_bidx) IN (0, 2)),
    CHECK (birth_date_hijri IS NULL OR birth_date IS NOT NULL),
    CHECK ((status = 'INACTIVE') = (end_date IS NOT NULL)),
    CHECK (end_date IS NULL OR end_date >= hire_date),
    CHECK (manager_id IS DISTINCT FROM id),
    FOREIGN KEY (tenant_id, legal_entity_id) REFERENCES legal_entities (tenant_id, id),
    FOREIGN KEY (tenant_id, org_unit_id) REFERENCES org_units (tenant_id, id),
    FOREIGN KEY (tenant_id, position_id) REFERENCES positions (tenant_id, id),
    FOREIGN KEY (tenant_id, manager_id) REFERENCES employees (tenant_id, id)
);
-- One person once per company (exact match through the blind index).
CREATE UNIQUE INDEX employees_national_id_bidx ON employees (tenant_id, national_id_bidx)
    WHERE national_id_bidx IS NOT NULL;
CREATE UNIQUE INDEX employees_iqama_number_bidx ON employees (tenant_id, iqama_number_bidx)
    WHERE iqama_number_bidx IS NOT NULL;
CREATE INDEX employees_passport_number_bidx ON employees (tenant_id, passport_number_bidx)
    WHERE passport_number_bidx IS NOT NULL;
CREATE INDEX employees_iban_bidx ON employees (tenant_id, iban_bidx) WHERE iban_bidx IS NOT NULL;
CREATE INDEX employees_legal_entity ON employees (tenant_id, legal_entity_id);
CREATE INDEX employees_org_unit ON employees (tenant_id, org_unit_id);
CREATE INDEX employees_position ON employees (tenant_id, position_id);
CREATE INDEX employees_manager ON employees (tenant_id, manager_id);
CREATE TRIGGER employees_updated_at BEFORE UPDATE ON employees
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE employees IS
    'Tenant-owned. Employees (domain-model §2). Identity numbers and IBAN field-encrypted + blind index (ADR-0013).';

-- identity_documents ----------------------------------------------------------------------------

CREATE TABLE identity_documents (
    id                 uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id          uuid        NOT NULL REFERENCES tenants (id),
    employee_id        uuid        NOT NULL,
    document_type      text        NOT NULL CHECK (document_type IN ('NATIONAL_ID', 'IQAMA', 'PASSPORT',
                                       'BORDER_NUMBER', 'WORK_PERMIT', 'DRIVING_LICENSE', 'HEALTH_CERTIFICATE', 'OTHER')),
    number_enc         bytea       CHECK (octet_length(number_enc) BETWEEN 29 AND 512),
    number_bidx        bytea       CHECK (octet_length(number_bidx) = 32),
    issue_date         date,
    issue_date_hijri   text        CHECK (issue_date_hijri ~ '^(1[3-5][0-9]{2}|1600)-(0[1-9]|1[0-2])-(0[1-9]|[12][0-9]|30)$'),
    expiry_date        date,
    expiry_date_hijri  text        CHECK (expiry_date_hijri ~ '^(1[3-5][0-9]{2}|1600)-(0[1-9]|1[0-2])-(0[1-9]|[12][0-9]|30)$'),
    issue_place        text        CHECK (char_length(issue_place) BETWEEN 1 AND 100),
    created_at         timestamptz NOT NULL DEFAULT now(),
    updated_at         timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CHECK (num_nulls(number_enc, number_bidx) IN (0, 2)),
    CHECK (issue_date_hijri IS NULL OR issue_date IS NOT NULL),
    CHECK (expiry_date_hijri IS NULL OR expiry_date IS NOT NULL),
    CHECK (expiry_date IS NULL OR issue_date IS NULL OR expiry_date >= issue_date),
    FOREIGN KEY (tenant_id, employee_id) REFERENCES employees (tenant_id, id)
);
CREATE INDEX identity_documents_employee ON identity_documents (tenant_id, employee_id);
CREATE INDEX identity_documents_expiry ON identity_documents (tenant_id, expiry_date)
    WHERE expiry_date IS NOT NULL;
CREATE TRIGGER identity_documents_updated_at BEFORE UPDATE ON identity_documents
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE identity_documents IS
    'Tenant-owned. Identity documents of an employee; number field-encrypted + blind index (ADR-0013); expiry tracking.';

-- contracts -------------------------------------------------------------------------------------

CREATE TABLE contracts (
    id                  uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id           uuid        NOT NULL REFERENCES tenants (id),
    employee_id         uuid        NOT NULL,
    contract_type       text        NOT NULL CHECK (contract_type IN ('FIXED', 'INDEFINITE')),
    start_date          date        NOT NULL,
    end_date            date,
    probation_end_date  date,
    weekly_hours        integer     NOT NULL CHECK (weekly_hours BETWEEN 1 AND 72),
    -- Money: integer halalas (CONSTRAINTS §6).
    basic_salary        bigint      NOT NULL CHECK (basic_salary >= 0),
    housing_allowance   bigint      NOT NULL DEFAULT 0 CHECK (housing_allowance >= 0),
    other_allowances    bigint      NOT NULL DEFAULT 0 CHECK (other_allowances >= 0),
    created_at          timestamptz NOT NULL DEFAULT now(),
    updated_at          timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CHECK ((contract_type = 'FIXED') = (end_date IS NOT NULL)),
    CHECK (end_date IS NULL OR end_date >= start_date),
    CHECK (probation_end_date IS NULL OR probation_end_date >= start_date),
    FOREIGN KEY (tenant_id, employee_id) REFERENCES employees (tenant_id, id)
);
CREATE INDEX contracts_employee ON contracts (tenant_id, employee_id, start_date);
CREATE TRIGGER contracts_updated_at BEFORE UPDATE ON contracts
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE contracts IS 'Tenant-owned. Employment contracts; pay components in integer halalas.';

-- employment_events (append-only) ---------------------------------------------------------------

CREATE TABLE employment_events (
    id              uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       uuid        NOT NULL REFERENCES tenants (id),
    employee_id     uuid        NOT NULL,
    event_type      text        NOT NULL CHECK (event_type IN ('HIRE', 'TRANSFER', 'POSITION_CHANGE',
                                    'MANAGER_CHANGE', 'SALARY_CHANGE', 'CONTRACT_CHANGE', 'TERMINATION')),
    effective_date  date        NOT NULL,
    -- [{field, before, after}] — never identity numbers or IBAN.
    changes         jsonb       NOT NULL DEFAULT '[]'::jsonb
                                CHECK (jsonb_typeof(changes) = 'array' AND octet_length(changes::text) <= 16384),
    created_at      timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    FOREIGN KEY (tenant_id, employee_id) REFERENCES employees (tenant_id, id)
);
CREATE INDEX employment_events_employee ON employment_events (tenant_id, employee_id, created_at);
COMMENT ON TABLE employment_events IS 'Tenant-owned. Append-only employment history of an employee.';

-- RLS -------------------------------------------------------------------------------------------

ALTER TABLE org_units ENABLE ROW LEVEL SECURITY;
ALTER TABLE org_units FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON org_units
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE positions ENABLE ROW LEVEL SECURITY;
ALTER TABLE positions FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON positions
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE employees ENABLE ROW LEVEL SECURITY;
ALTER TABLE employees FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON employees
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE identity_documents ENABLE ROW LEVEL SECURITY;
ALTER TABLE identity_documents FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON identity_documents
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE contracts ENABLE ROW LEVEL SECURITY;
ALTER TABLE contracts FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON contracts
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE employment_events ENABLE ROW LEVEL SECURITY;
ALTER TABLE employment_events FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON employment_events
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- Grants ----------------------------------------------------------------------------------------
-- Employees and contracts are never deleted (history, payroll); an employee is deactivated
-- (status INACTIVE + end_date). Org units, positions and identity documents may be deleted (the FKs
-- refuse while anything still references them). Employment events are append-only.

GRANT SELECT ON org_units, positions, employees, identity_documents, contracts, employment_events
    TO app_user, app_worker;

GRANT INSERT (tenant_id, code, name_ar, name_en, parent_id) ON org_units TO app_user, app_worker;
GRANT UPDATE (code, name_ar, name_en, parent_id) ON org_units TO app_user, app_worker;
GRANT DELETE ON org_units TO app_user, app_worker;

GRANT INSERT (tenant_id, title_ar, title_en, ssco_code) ON positions TO app_user, app_worker;
GRANT UPDATE (title_ar, title_en, ssco_code) ON positions TO app_user, app_worker;
GRANT DELETE ON positions TO app_user, app_worker;

GRANT INSERT (tenant_id, employee_code, first_name_ar, second_name_ar, third_name_ar, family_name_ar,
              first_name_en, second_name_en, third_name_en, family_name_en,
              national_id_enc, national_id_bidx, iqama_number_enc, iqama_number_bidx,
              passport_number_enc, passport_number_bidx, iban_enc, iban_bidx,
              nationality, gender, birth_date, birth_date_hijri, mobile, status, hire_date, end_date,
              legal_entity_id, org_unit_id, position_id, manager_id)
    ON employees TO app_user, app_worker;
GRANT UPDATE (employee_code, first_name_ar, second_name_ar, third_name_ar, family_name_ar,
              first_name_en, second_name_en, third_name_en, family_name_en,
              national_id_enc, national_id_bidx, iqama_number_enc, iqama_number_bidx,
              passport_number_enc, passport_number_bidx, iban_enc, iban_bidx,
              nationality, gender, birth_date, birth_date_hijri, mobile, status, hire_date, end_date,
              legal_entity_id, org_unit_id, position_id, manager_id)
    ON employees TO app_user, app_worker;

GRANT INSERT (tenant_id, employee_id, document_type, number_enc, number_bidx, issue_date, issue_date_hijri,
              expiry_date, expiry_date_hijri, issue_place)
    ON identity_documents TO app_user, app_worker;
GRANT UPDATE (document_type, number_enc, number_bidx, issue_date, issue_date_hijri,
              expiry_date, expiry_date_hijri, issue_place)
    ON identity_documents TO app_user, app_worker;
GRANT DELETE ON identity_documents TO app_user, app_worker;

GRANT INSERT (tenant_id, employee_id, contract_type, start_date, end_date, probation_end_date, weekly_hours,
              basic_salary, housing_allowance, other_allowances)
    ON contracts TO app_user, app_worker;
GRANT UPDATE (contract_type, start_date, end_date, probation_end_date, weekly_hours,
              basic_salary, housing_allowance, other_allowances)
    ON contracts TO app_user, app_worker;

GRANT INSERT (tenant_id, employee_id, event_type, effective_date, changes)
    ON employment_events TO app_user, app_worker;

-- Permission catalog (global, no runtime grant): the codes the people crate checks.
INSERT INTO permissions (code, module, description)
VALUES ('people.employee.read', 'people', 'View employees, org units, positions, documents, contracts and history'),
       ('people.employee.write', 'people', 'Create and change employees, org units, positions, documents and contracts')
ON CONFLICT (code) DO NOTHING;
