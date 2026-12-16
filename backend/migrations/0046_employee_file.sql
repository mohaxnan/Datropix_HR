-- 0046 — T-0200 slice 1: an employee file an HR person can work from.
--
-- (1) work_locations: the company's own list of places of work. One that was used is archived, never deleted.
-- (2) employees: work e-mail, work phone + extension, work location. All nullable without a default: no existing row
--     changes and the previous release keeps working. A work e-mail is unique among the ACTIVE people of ONE company.
-- (3) employee_private_details, employee_emergency_contacts, employee_dependants: home, emergency and family data,
--     apart from `employees`, read and written only with people.personal.{read,write}. Names, phones, addresses and
--     numbers are AES-256-GCM ciphertext bound to tenant + table + column + row id (ADR-0013), WITHOUT a blind index:
--     nobody searches by them. Addresses are sealed as one JSON text each. As in 0015 the row is written first and the
--     ciphertext next in the same transaction (the binding needs the row id), so the columns are nullable.
--     A dependant has at least one purpose (PDPL: no purpose, no record). No religion, marital status or health data.
-- (4) employee_qualifications: education and professional licences.
-- (5) employment_changes: a change of unit, position, manager or work location with an effective date and a reason.
--     SCHEDULED → APPLIED / CANCELLED / FAILED, decided once (trigger); what was asked never changes (no UPDATE grant).
-- (6) employment_events: the reason and the change behind a history line.
-- Nothing here is deleted automatically: the retention period after leaving is not decided (counsel, Q13).
-- Additive; no data is written except the permission catalog.
--
-- Written by claude-db (card T-0200; 0046 given by claude-orch; 0041 = #412, 0042 = #415, 0043 = T-0198d, 0044 = T-0170, 0045 = T-0199).

-- work_locations --------------------------------------------------------------------------------

CREATE TABLE work_locations (
    id          uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id   uuid        NOT NULL REFERENCES tenants (id),
    code        text        CHECK (code ~ '^[A-Za-z0-9_-]{1,30}$'),
    name_ar     text        NOT NULL CHECK (char_length(name_ar) BETWEEN 1 AND 200),
    name_en     text        NOT NULL CHECK (char_length(name_en) BETWEEN 1 AND 200),
    city        text        CHECK (char_length(city) BETWEEN 1 AND 100),
    status      text        NOT NULL DEFAULT 'ACTIVE' CHECK (status IN ('ACTIVE', 'ARCHIVED')),
    created_at  timestamptz NOT NULL DEFAULT now(),
    updated_at  timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT work_locations_code_key UNIQUE (tenant_id, code)
);
CREATE TRIGGER work_locations_updated_at BEFORE UPDATE ON work_locations
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE work_locations IS 'Tenant-owned. Places of work of a company (T-0200); archived, never deleted.';

-- employees: business contact and place of work -------------------------------------------------

ALTER TABLE employees
    ADD COLUMN work_email            text,
    ADD COLUMN work_phone            text,
    ADD COLUMN work_phone_extension  text,
    ADD COLUMN work_location_id      uuid,
    ADD CONSTRAINT employees_work_email_format CHECK (
        char_length(work_email) <= 254 AND work_email = lower(work_email)
        AND work_email ~ '^[^@[:space:]]+@[^@[:space:]]+\.[^@[:space:]]+$'),
    ADD CONSTRAINT employees_work_phone_format CHECK (work_phone ~ '^\+?[0-9]{8,15}$'),
    ADD CONSTRAINT employees_work_phone_extension_format CHECK (work_phone_extension ~ '^[0-9]{1,6}$'),
    ADD CONSTRAINT employees_extension_needs_phone CHECK (work_phone_extension IS NULL OR work_phone IS NOT NULL),
    ADD CONSTRAINT employees_work_location_fk
        FOREIGN KEY (tenant_id, work_location_id) REFERENCES work_locations (tenant_id, id);
CREATE UNIQUE INDEX employees_work_email_active ON employees (tenant_id, work_email)
    WHERE work_email IS NOT NULL AND status = 'ACTIVE';
CREATE INDEX employees_work_location ON employees (tenant_id, work_location_id) WHERE work_location_id IS NOT NULL;
COMMENT ON COLUMN employees.work_email IS 'Business address, lower case; unique among the ACTIVE employees of the company.';

-- employee_private_details (at most one row per employee) ---------------------------------------

CREATE TABLE employee_private_details (
    id                        uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                 uuid        NOT NULL REFERENCES tenants (id),
    employee_id               uuid        NOT NULL,
    personal_email_enc        bytea       CHECK (octet_length(personal_email_enc) BETWEEN 29 AND 1024),
    national_address_enc      bytea       CHECK (octet_length(national_address_enc) BETWEEN 29 AND 8192),
    home_country_address_enc  bytea       CHECK (octet_length(home_country_address_enc) BETWEEN 29 AND 8192),
    created_at                timestamptz NOT NULL DEFAULT now(),
    updated_at                timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT employee_private_details_one_per_employee UNIQUE (tenant_id, employee_id),
    CONSTRAINT employee_private_details_employee_fk
        FOREIGN KEY (tenant_id, employee_id) REFERENCES employees (tenant_id, id)
);
CREATE TRIGGER employee_private_details_updated_at BEFORE UPDATE ON employee_private_details
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE employee_private_details IS
    'Tenant-owned. Personal e-mail and home addresses of an employee, field-encrypted (T-0200, ADR-0013).';

-- employee_emergency_contacts -------------------------------------------------------------------

CREATE TABLE employee_emergency_contacts (
    id               uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id        uuid        NOT NULL REFERENCES tenants (id),
    employee_id      uuid        NOT NULL,
    call_order       integer     NOT NULL CHECK (call_order BETWEEN 1 AND 5),
    relationship     text        NOT NULL CHECK (relationship IN ('SPOUSE', 'PARENT', 'SIBLING', 'CHILD', 'RELATIVE',
                                                                  'FRIEND', 'OTHER')),
    name_enc         bytea       CHECK (octet_length(name_enc) BETWEEN 29 AND 2048),
    phone_enc        bytea       CHECK (octet_length(phone_enc) BETWEEN 29 AND 512),
    second_phone_enc bytea       CHECK (octet_length(second_phone_enc) BETWEEN 29 AND 512),
    created_at       timestamptz NOT NULL DEFAULT now(),
    updated_at       timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT employee_emergency_contacts_employee_fk
        FOREIGN KEY (tenant_id, employee_id) REFERENCES employees (tenant_id, id)
);
CREATE INDEX employee_emergency_contacts_employee ON employee_emergency_contacts (tenant_id, employee_id, call_order);
CREATE TRIGGER employee_emergency_contacts_updated_at BEFORE UPDATE ON employee_emergency_contacts
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE employee_emergency_contacts IS
    'Tenant-owned. Whom to call in an emergency; another person''s data: name and phones field-encrypted (T-0200).';

-- employee_dependants ---------------------------------------------------------------------------

CREATE TABLE employee_dependants (
    id                   uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id            uuid        NOT NULL REFERENCES tenants (id),
    employee_id          uuid        NOT NULL,
    relationship         text        NOT NULL CHECK (relationship IN ('HUSBAND', 'WIFE', 'SON', 'DAUGHTER', 'FATHER',
                                                                      'MOTHER', 'OTHER')),
    name_enc             bytea       CHECK (octet_length(name_enc) BETWEEN 29 AND 2048),
    identity_number_enc  bytea       CHECK (octet_length(identity_number_enc) BETWEEN 29 AND 512),
    birth_date           date,
    birth_date_hijri     text        CHECK (birth_date_hijri ~ '^(1[3-5][0-9]{2}|1600)-(0[1-9]|1[0-2])-(0[1-9]|[12][0-9]|30)$'),
    -- Why the company keeps this person's data: at least one.
    purposes             text[]      NOT NULL,
    created_at           timestamptz NOT NULL DEFAULT now(),
    updated_at           timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT employee_dependants_purpose CHECK (
        cardinality(purposes) >= 1 AND cardinality(purposes) <= 3 AND array_position(purposes, NULL) IS NULL
        AND purposes <@ ARRAY['MEDICAL_INSURANCE', 'TRAVEL_TICKET', 'RESIDENCE_FEES']),
    CONSTRAINT employee_dependants_hijri_with_date CHECK (birth_date_hijri IS NULL OR birth_date IS NOT NULL),
    CONSTRAINT employee_dependants_employee_fk
        FOREIGN KEY (tenant_id, employee_id) REFERENCES employees (tenant_id, id)
);
CREATE INDEX employee_dependants_employee ON employee_dependants (tenant_id, employee_id, created_at);
CREATE TRIGGER employee_dependants_updated_at BEFORE UPDATE ON employee_dependants
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE employee_dependants IS
    'Tenant-owned. Family members kept for a stated purpose; name and number field-encrypted (T-0200).';

-- employee_qualifications -----------------------------------------------------------------------

CREATE TABLE employee_qualifications (
    id           uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id    uuid        NOT NULL REFERENCES tenants (id),
    employee_id  uuid        NOT NULL,
    level        text        NOT NULL CHECK (level IN ('SECONDARY', 'DIPLOMA', 'BACHELOR', 'HIGHER_DIPLOMA', 'MASTER',
                                                       'DOCTORATE', 'PROFESSIONAL_LICENSE', 'TRAINING', 'OTHER')),
    subject      text        NOT NULL CHECK (char_length(subject) BETWEEN 1 AND 200),
    institution  text        CHECK (char_length(institution) BETWEEN 1 AND 200),
    country      text        CHECK (country ~ '^[A-Z]{3}$'),
    obtained_on  date,
    expires_on   date,
    created_at   timestamptz NOT NULL DEFAULT now(),
    updated_at   timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT employee_qualifications_dates CHECK (expires_on IS NULL OR obtained_on IS NULL OR expires_on >= obtained_on),
    CONSTRAINT employee_qualifications_employee_fk
        FOREIGN KEY (tenant_id, employee_id) REFERENCES employees (tenant_id, id)
);
CREATE INDEX employee_qualifications_employee ON employee_qualifications (tenant_id, employee_id);
CREATE INDEX employee_qualifications_expiry ON employee_qualifications (tenant_id, expires_on)
    WHERE expires_on IS NOT NULL;
CREATE TRIGGER employee_qualifications_updated_at BEFORE UPDATE ON employee_qualifications
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE employee_qualifications IS 'Tenant-owned. Education and professional licences of an employee (T-0200).';

-- employment_changes ----------------------------------------------------------------------------

CREATE TABLE employment_changes (
    id                          uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                   uuid        NOT NULL REFERENCES tenants (id),
    employee_id                 uuid        NOT NULL,
    effective_date              date        NOT NULL,
    reason                      text        NOT NULL CHECK (char_length(reason) BETWEEN 3 AND 500),
    -- Which fields change; the column of a field that does not change is NULL. NULL of a listed field = cleared.
    fields                      text[]      NOT NULL,
    org_unit_id                 uuid,
    position_id                 uuid,
    manager_id                  uuid,
    work_location_id            uuid,
    status                      text        NOT NULL DEFAULT 'SCHEDULED'
                                            CHECK (status IN ('SCHEDULED', 'APPLIED', 'CANCELLED', 'FAILED')),
    requested_by_membership_id  uuid        NOT NULL,
    applied_at                  timestamptz,
    -- [{field, before, after}] as it was done (ids only).
    applied_changes             jsonb       CHECK (jsonb_typeof(applied_changes) = 'array'),
    cancelled_at                timestamptz,
    cancelled_by_membership_id  uuid,
    failed_at                   timestamptz,
    failure_code                text        CHECK (failure_code ~ '^[A-Z][A-Z_]{0,62}$'),
    created_at                  timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT employment_changes_fields CHECK (
        cardinality(fields) >= 1 AND cardinality(fields) <= 4 AND array_position(fields, NULL) IS NULL
        AND fields <@ ARRAY['ORG_UNIT', 'POSITION', 'MANAGER', 'WORK_LOCATION']),
    CONSTRAINT employment_changes_only_listed_values CHECK (
        (org_unit_id IS NULL OR 'ORG_UNIT' = ANY (fields)) AND (position_id IS NULL OR 'POSITION' = ANY (fields))
        AND (manager_id IS NULL OR 'MANAGER' = ANY (fields))
        AND (work_location_id IS NULL OR 'WORK_LOCATION' = ANY (fields))),
    CONSTRAINT employment_changes_not_own_manager CHECK (manager_id IS DISTINCT FROM employee_id),
    CONSTRAINT employment_changes_applied CHECK (
        (status = 'APPLIED') = (applied_at IS NOT NULL) AND (applied_at IS NULL) = (applied_changes IS NULL)),
    CONSTRAINT employment_changes_cancelled CHECK (
        (status = 'CANCELLED') = (cancelled_at IS NOT NULL)
        AND (cancelled_at IS NULL) = (cancelled_by_membership_id IS NULL)),
    CONSTRAINT employment_changes_failed CHECK (
        (status = 'FAILED') = (failed_at IS NOT NULL) AND (failed_at IS NULL) = (failure_code IS NULL)),
    CONSTRAINT employment_changes_employee_fk
        FOREIGN KEY (tenant_id, employee_id) REFERENCES employees (tenant_id, id),
    CONSTRAINT employment_changes_org_unit_fk
        FOREIGN KEY (tenant_id, org_unit_id) REFERENCES org_units (tenant_id, id),
    CONSTRAINT employment_changes_position_fk
        FOREIGN KEY (tenant_id, position_id) REFERENCES positions (tenant_id, id),
    CONSTRAINT employment_changes_manager_fk
        FOREIGN KEY (tenant_id, manager_id) REFERENCES employees (tenant_id, id),
    CONSTRAINT employment_changes_work_location_fk
        FOREIGN KEY (tenant_id, work_location_id) REFERENCES work_locations (tenant_id, id),
    CONSTRAINT employment_changes_requested_by_fk
        FOREIGN KEY (tenant_id, requested_by_membership_id) REFERENCES user_memberships (tenant_id, id),
    CONSTRAINT employment_changes_cancelled_by_fk
        FOREIGN KEY (tenant_id, cancelled_by_membership_id) REFERENCES user_memberships (tenant_id, id)
);
CREATE INDEX employment_changes_employee ON employment_changes (tenant_id, employee_id, effective_date);
CREATE INDEX employment_changes_by_date ON employment_changes (tenant_id, effective_date, id);
CREATE INDEX employment_changes_due ON employment_changes (tenant_id, effective_date) WHERE status = 'SCHEDULED';
COMMENT ON TABLE employment_changes IS
    'Tenant-owned. Changes of unit, position, manager or work location with an effective date and a reason (T-0200).';

-- Decided once, and never rewritten. An update that changes nothing passes.
CREATE FUNCTION employment_changes_check_change() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF OLD.status <> 'SCHEDULED' AND NEW IS DISTINCT FROM OLD THEN
        RAISE EXCEPTION 'a decided employment change cannot be changed' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION employment_changes_check_change() FROM PUBLIC;
CREATE TRIGGER employment_changes_change BEFORE UPDATE ON employment_changes
    FOR EACH ROW EXECUTE FUNCTION employment_changes_check_change();

-- employment_events: why, and by which change ---------------------------------------------------

ALTER TABLE employment_events
    ADD COLUMN reason                text,
    ADD COLUMN employment_change_id  uuid,
    ADD CONSTRAINT employment_events_reason_length CHECK (char_length(reason) BETWEEN 1 AND 500),
    ADD CONSTRAINT employment_events_change_fk
        FOREIGN KEY (tenant_id, employment_change_id) REFERENCES employment_changes (tenant_id, id);

-- Row-level security (ADR-0002 template) ---------------------------------------------------------

ALTER TABLE work_locations ENABLE ROW LEVEL SECURITY;
ALTER TABLE work_locations FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON work_locations
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE employee_private_details ENABLE ROW LEVEL SECURITY;
ALTER TABLE employee_private_details FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON employee_private_details
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE employee_emergency_contacts ENABLE ROW LEVEL SECURITY;
ALTER TABLE employee_emergency_contacts FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON employee_emergency_contacts
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE employee_dependants ENABLE ROW LEVEL SECURITY;
ALTER TABLE employee_dependants FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON employee_dependants
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE employee_qualifications ENABLE ROW LEVEL SECURITY;
ALTER TABLE employee_qualifications FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON employee_qualifications
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE employment_changes ENABLE ROW LEVEL SECURITY;
ALTER TABLE employment_changes FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON employment_changes
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- Grants (never `id`, never the timestamps the database sets) --------------------------------------

GRANT SELECT ON work_locations, employee_private_details, employee_emergency_contacts, employee_dependants,
                employee_qualifications, employment_changes
    TO app_user, app_worker;

GRANT INSERT (tenant_id, code, name_ar, name_en, city) ON work_locations TO app_user, app_worker;
GRANT UPDATE (code, name_ar, name_en, city, status) ON work_locations TO app_user, app_worker;

GRANT UPDATE (work_email, work_phone, work_phone_extension, work_location_id) ON employees TO app_user, app_worker;

GRANT INSERT (tenant_id, employee_id) ON employee_private_details TO app_user, app_worker;
GRANT UPDATE (personal_email_enc, national_address_enc, home_country_address_enc)
    ON employee_private_details TO app_user, app_worker;

GRANT INSERT (tenant_id, employee_id, call_order, relationship) ON employee_emergency_contacts TO app_user, app_worker;
GRANT UPDATE (call_order, relationship, name_enc, phone_enc, second_phone_enc)
    ON employee_emergency_contacts TO app_user, app_worker;
GRANT DELETE ON employee_emergency_contacts TO app_user, app_worker;

GRANT INSERT (tenant_id, employee_id, relationship, birth_date, birth_date_hijri, purposes)
    ON employee_dependants TO app_user, app_worker;
GRANT UPDATE (relationship, name_enc, identity_number_enc, birth_date, birth_date_hijri, purposes)
    ON employee_dependants TO app_user, app_worker;
GRANT DELETE ON employee_dependants TO app_user, app_worker;

GRANT INSERT (tenant_id, employee_id, level, subject, institution, country, obtained_on, expires_on)
    ON employee_qualifications TO app_user, app_worker;
GRANT UPDATE (level, subject, institution, country, obtained_on, expires_on)
    ON employee_qualifications TO app_user, app_worker;
GRANT DELETE ON employee_qualifications TO app_user, app_worker;

GRANT INSERT (tenant_id, employee_id, effective_date, reason, fields, org_unit_id, position_id, manager_id,
              work_location_id, requested_by_membership_id)
    ON employment_changes TO app_user, app_worker;
GRANT UPDATE (status, applied_at, applied_changes, cancelled_at, cancelled_by_membership_id, failed_at, failure_code)
    ON employment_changes TO app_user, app_worker;

GRANT INSERT (reason, employment_change_id) ON employment_events TO app_user, app_worker;

-- Permission catalog (global, no runtime grant) -------------------------------------------------

INSERT INTO permissions (code, module, description)
VALUES ('people.personal.read', 'people', 'View home address, personal e-mail, emergency contacts and dependants of employees'),
       ('people.personal.write', 'people', 'Change home address, personal e-mail, emergency contacts and dependants of employees')
ON CONFLICT (code) DO NOTHING;
