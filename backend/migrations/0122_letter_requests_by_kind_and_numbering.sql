-- T-0176 S2 · A letter is requested by KIND (a built-in code or the company's own `co_<slug>`), is issued with the
-- version of the wording in force, and may carry a company letter number.
--   hr_letters                 letter_type now also accepts a company kind code; new: the answers given with the
--                              request, and (set at issue) the wording version, the classes of data the letter
--                              prints, the letter number; a new status ISSUE_FAILED with its failure code
--   letter_number_series       how letter numbers are built: one series for the company (legal_entity_id NULL)
--                              and / or one per legal entity; `active = false` = not in use (nothing is deleted)
--   letter_number_counters     the next sequence of a series in a year (0 = the series has no year part)
-- Both new tables are tenant-owned and follow the 0015 pattern: tenant_id NOT NULL + FK, UNIQUE (tenant_id, id),
-- composite FKs, ENABLE + FORCE RLS, policy tenant_isolation, column grants; nothing is deleted.
--
-- Works with the code of the release before it: that code writes only the five built-in codes, none of the new
-- columns, and never the new status. `letter_type` is checked by SHAPE here (not by a foreign key to letter_kinds):
-- the release before this one, and a company that never opened the letters module, have no kind rows for the five
-- built-in codes. The link to the kind is the wording version an issued letter records (FK below).
-- No tenant row is written or changed.

-- hr_letters --------------------------------------------------------------------------------------

ALTER TABLE hr_letters DROP CONSTRAINT hr_letters_letter_type_check;
ALTER TABLE hr_letters ADD CONSTRAINT hr_letters_letter_type_check CHECK (
    letter_type IN ('SALARY_CERTIFICATE', 'EXPERIENCE', 'NOC', 'EMBASSY', 'SALARY_TRANSFER')
    OR letter_type ~ '^co_[a-z0-9_]{1,27}$');

ALTER TABLE hr_letters DROP CONSTRAINT hr_letters_status_check;
ALTER TABLE hr_letters ADD CONSTRAINT hr_letters_status_check CHECK (
    status IN ('PENDING', 'ISSUED', 'REJECTED', 'CANCELLED', 'REVOKED', 'ISSUE_FAILED'));

ALTER TABLE hr_letters
    -- The answers to the kind's questions (key → text as typed; a date as YYYY-MM-DD): printed on the letter,
    -- never logged. Up to 5 answers of 200 characters.
    ADD COLUMN answers             jsonb CHECK (answers IS NULL
                                                OR (jsonb_typeof(answers) = 'object' AND octet_length(answers::text) <= 8192)),
    -- Set once when issued: the wording version printed, the classes of protected data it prints
    -- (PAY, ID, PERSONAL: who besides the employee may open it), the company letter number (NULL = numbering off).
    ADD COLUMN template_version_id uuid,
    ADD COLUMN field_classes       text[] CHECK (field_classes <@ ARRAY['PAY', 'ID', 'PERSONAL']),
    ADD COLUMN letter_number       text CHECK (char_length(letter_number) BETWEEN 1 AND 40),
    -- Why the issue failed (a code, with the field key for a missing value; never a value).
    ADD COLUMN failure_code        text CHECK (char_length(failure_code) BETWEEN 1 AND 120),
    ADD CONSTRAINT hr_letters_template_version_fk FOREIGN KEY (tenant_id, template_version_id)
        REFERENCES letter_template_versions (tenant_id, id),
    ADD CONSTRAINT hr_letters_failure_has_code CHECK ((status = 'ISSUE_FAILED') = (failure_code IS NOT NULL)),
    ADD CONSTRAINT hr_letters_number_only_when_issued CHECK (letter_number IS NULL OR pdf IS NOT NULL);
-- No two letters of a company carry the same number.
CREATE UNIQUE INDEX hr_letters_number ON hr_letters (tenant_id, letter_number) WHERE letter_number IS NOT NULL;

-- PENDING → ISSUED / REJECTED / CANCELLED / ISSUE_FAILED; ISSUE_FAILED → ISSUED (HR fixed the data and issued
-- again) or ISSUE_FAILED (it failed again); ISSUED → REVOKED. The request never changes; an issued letter never
-- changes its PDF, hashes, template, wording version, classes, number or issue date.
CREATE OR REPLACE FUNCTION hr_letters_check_status() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF NEW.status IS DISTINCT FROM OLD.status AND NOT (
           (OLD.status = 'PENDING' AND NEW.status IN ('ISSUED', 'REJECTED', 'CANCELLED', 'ISSUE_FAILED'))
        OR (OLD.status = 'ISSUE_FAILED' AND NEW.status = 'ISSUED')
        OR (OLD.status = 'ISSUED' AND NEW.status = 'REVOKED')) THEN
        RAISE EXCEPTION 'letter status cannot move from % to %', OLD.status, NEW.status USING ERRCODE = '23514';
    END IF;
    IF (NEW.employee_id, NEW.letter_type, NEW.language, NEW.addressee, NEW.purpose, NEW.requested_by_membership_id)
       IS DISTINCT FROM
       (OLD.employee_id, OLD.letter_type, OLD.language, OLD.addressee, OLD.purpose, OLD.requested_by_membership_id)
       OR NEW.answers IS DISTINCT FROM OLD.answers THEN
        RAISE EXCEPTION 'a letter request cannot change' USING ERRCODE = '23514';
    END IF;
    IF OLD.pdf IS NOT NULL
       AND ((NEW.pdf, NEW.pdf_sha256, NEW.verification_hash, NEW.template_id, NEW.issued_on, NEW.issued_at)
            IS DISTINCT FROM
            (OLD.pdf, OLD.pdf_sha256, OLD.verification_hash, OLD.template_id, OLD.issued_on, OLD.issued_at)
            OR NEW.template_version_id IS DISTINCT FROM OLD.template_version_id
            OR NEW.field_classes IS DISTINCT FROM OLD.field_classes
            OR NEW.letter_number IS DISTINCT FROM OLD.letter_number) THEN
        RAISE EXCEPTION 'an issued letter cannot change' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;

GRANT INSERT (answers) ON hr_letters TO app_user, app_worker;
GRANT UPDATE (template_version_id, field_classes, letter_number, failure_code) ON hr_letters TO app_user, app_worker;

-- letter_number_series ----------------------------------------------------------------------------

CREATE TABLE letter_number_series (
    id              uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       uuid        NOT NULL REFERENCES tenants (id),
    -- NULL = the company's series (also used for a legal entity without a series of its own).
    legal_entity_id uuid,
    -- Printed first: <prefix>-<year>-<sequence>, or <prefix>-<sequence> without a year.
    prefix          text        NOT NULL CHECK (prefix ~ '^[A-Z0-9]{1,12}$'),
    year_basis      text        NOT NULL CHECK (year_basis IN ('GREGORIAN', 'HIJRI', 'NONE')),
    -- The sequence is padded with zeros to this many digits.
    padding         smallint    NOT NULL CHECK (padding BETWEEN 3 AND 8),
    -- Off = letters of this company / legal entity are not numbered from this series.
    active          boolean     NOT NULL DEFAULT true,
    created_at      timestamptz NOT NULL DEFAULT now(),
    updated_at      timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    UNIQUE NULLS NOT DISTINCT (tenant_id, legal_entity_id),
    -- Two series with one prefix could print the same number.
    UNIQUE (tenant_id, prefix),
    CONSTRAINT letter_number_series_legal_entity_fk FOREIGN KEY (tenant_id, legal_entity_id)
        REFERENCES legal_entities (tenant_id, id)
);
CREATE TRIGGER letter_number_series_updated_at BEFORE UPDATE ON letter_number_series
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE letter_number_series IS
    'Tenant-owned. How HR letter numbers are built, for the company or one legal entity (T-0176).';

-- letter_number_counters --------------------------------------------------------------------------

CREATE TABLE letter_number_counters (
    id          uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id   uuid        NOT NULL REFERENCES tenants (id),
    series_id   uuid        NOT NULL,
    -- The year printed in the number (Gregorian or Hijri, as the series says); 0 = no year part.
    year        integer     NOT NULL CHECK (year = 0 OR year BETWEEN 1300 AND 9999),
    -- The sequence the next issued letter takes. Moved in the transaction that issues the letter, under this
    -- row's lock: no gap and no duplicate among issued letters.
    next_value  bigint      NOT NULL CHECK (next_value >= 1),
    updated_at  timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, series_id, year),
    CONSTRAINT letter_number_counters_series_fk FOREIGN KEY (tenant_id, series_id)
        REFERENCES letter_number_series (tenant_id, id)
);
CREATE TRIGGER letter_number_counters_updated_at BEFORE UPDATE ON letter_number_counters
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE letter_number_counters IS
    'Tenant-owned. The next sequence of a letter number series in a year (T-0176).';

-- RLS -------------------------------------------------------------------------------------------

ALTER TABLE letter_number_series ENABLE ROW LEVEL SECURITY;
ALTER TABLE letter_number_series FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON letter_number_series
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE letter_number_counters ENABLE ROW LEVEL SECURITY;
ALTER TABLE letter_number_counters FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON letter_number_counters
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- Grants ----------------------------------------------------------------------------------------

GRANT SELECT ON letter_number_series, letter_number_counters TO app_user, app_worker;

GRANT INSERT (tenant_id, legal_entity_id, prefix, year_basis, padding, active)
    ON letter_number_series TO app_user, app_worker;
GRANT UPDATE (prefix, year_basis, padding, active) ON letter_number_series TO app_user, app_worker;

GRANT INSERT (tenant_id, series_id, year, next_value) ON letter_number_counters TO app_user, app_worker;
GRANT UPDATE (next_value) ON letter_number_counters TO app_user, app_worker;

-- Permission catalog (global, no runtime grant).
INSERT INTO permissions (code, module, description)
VALUES ('letters.letter.reissue', 'letters', 'Issue an approved HR letter again after a failed issue')
ON CONFLICT (code) DO NOTHING;
