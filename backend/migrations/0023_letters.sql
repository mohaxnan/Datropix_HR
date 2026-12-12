-- T-0123 · HR letters and documents (module `letters`).
--   letter_templates   the company's wording of each letter type, one Arabic and one English variant: plain text with
--                      {{placeholders}} (never Typst markup — the layout is code), seeded from the built-in defaults
--   hr_letters         a letter an employee (or HR on his behalf) asked for: PENDING (approval) → ISSUED (the PDF is
--                      generated and stored here) → REVOKED, or REJECTED / CANCELLED. An issued letter carries the
--                      SHA-256 of its verification code (printed on the letter with a QR code).
-- Every table is tenant-owned and follows the 0015 pattern: tenant_id NOT NULL + FK, UNIQUE (tenant_id, id),
-- composite FKs, ENABLE + FORCE RLS, policy tenant_isolation, column grants; nothing is deleted.
--
-- The ONE cross-tenant read: the public verification of a printed letter (anyone holding the paper may check it).
-- Door `letters_verify(code_hash)` (SECURITY DEFINER, owner app_definer, EXECUTE app_user, row in
-- backend/crates/db/SYSTEM_FUNCTIONS.md) answers only validity + letter type + issue date. app_definer reads
-- hr_letters through the `definer_read` policy (allow-listed in crates/db/tests/catalog.rs) and a COLUMN grant on
-- exactly those columns + the hash: it cannot read the PDF, the employee, or anything else.

-- letter_templates ------------------------------------------------------------------------------

CREATE TABLE letter_templates (
    id              uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       uuid        NOT NULL REFERENCES tenants (id),
    letter_type     text        NOT NULL
                                CHECK (letter_type IN ('SALARY_CERTIFICATE', 'EXPERIENCE', 'NOC', 'EMBASSY', 'SALARY_TRANSFER')),
    language        text        NOT NULL CHECK (language IN ('AR', 'EN')),
    title           text        NOT NULL CHECK (char_length(title) BETWEEN 1 AND 200),
    -- Paragraphs separated by blank lines; {{placeholder}} tokens from the letters crate's list (validated there).
    body            text        NOT NULL CHECK (char_length(body) BETWEEN 1 AND 8000),
    -- An inactive template cannot be requested.
    active          boolean     NOT NULL DEFAULT true,
    created_at      timestamptz NOT NULL DEFAULT now(),
    updated_at      timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, letter_type, language)
);
CREATE TRIGGER letter_templates_updated_at BEFORE UPDATE ON letter_templates
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE letter_templates IS
    'Tenant-owned. Wording of each HR letter type per language, plain text with placeholders (T-0123).';

-- hr_letters ------------------------------------------------------------------------------------

CREATE TABLE hr_letters (
    id                          uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                   uuid        NOT NULL REFERENCES tenants (id),
    employee_id                 uuid        NOT NULL,
    letter_type                 text        NOT NULL
                                            CHECK (letter_type IN ('SALARY_CERTIFICATE', 'EXPERIENCE', 'NOC', 'EMBASSY', 'SALARY_TRANSFER')),
    language                    text        NOT NULL CHECK (language IN ('AR', 'EN')),
    -- To whom it is addressed (a bank, an embassy …) and why: printed on the letter; never logged.
    addressee                   text        CHECK (char_length(addressee) <= 200),
    purpose                     text        CHECK (char_length(purpose) <= 500),
    status                      text        NOT NULL DEFAULT 'PENDING'
                                            CHECK (status IN ('PENDING', 'ISSUED', 'REJECTED', 'CANCELLED', 'REVOKED')),
    approval_request_id         uuid,
    requested_by_membership_id  uuid,
    -- Set once when issued: the template used, the PDF (≤ 2 MiB), its SHA-256, the verification code's SHA-256.
    template_id                 uuid,
    pdf                         bytea       CHECK (octet_length(pdf) BETWEEN 1 AND 2097152),
    pdf_sha256                  bytea       CHECK (octet_length(pdf_sha256) = 32),
    verification_hash           bytea       CHECK (octet_length(verification_hash) = 32),
    issued_on                   date,
    issued_at                   timestamptz,
    decided_at                  timestamptz,
    revoked_at                  timestamptz,
    revoked_by_membership_id    uuid,
    created_at                  timestamptz NOT NULL DEFAULT now(),
    updated_at                  timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CHECK ((status IN ('ISSUED', 'REVOKED')) = (pdf IS NOT NULL)),
    CHECK ((pdf IS NULL) = (pdf_sha256 IS NULL)),
    CHECK ((pdf IS NULL) = (verification_hash IS NULL)),
    CHECK ((pdf IS NULL) = (issued_on IS NULL)),
    CHECK ((pdf IS NULL) = (issued_at IS NULL)),
    CHECK ((status = 'REVOKED') = (revoked_at IS NOT NULL)),
    CONSTRAINT hr_letters_employee_fk FOREIGN KEY (tenant_id, employee_id) REFERENCES employees (tenant_id, id),
    CONSTRAINT hr_letters_approval_fk FOREIGN KEY (tenant_id, approval_request_id)
        REFERENCES approval_requests (tenant_id, id),
    CONSTRAINT hr_letters_requested_by_fk FOREIGN KEY (tenant_id, requested_by_membership_id)
        REFERENCES user_memberships (tenant_id, id),
    CONSTRAINT hr_letters_template_fk FOREIGN KEY (tenant_id, template_id) REFERENCES letter_templates (tenant_id, id),
    CONSTRAINT hr_letters_revoked_by_fk FOREIGN KEY (tenant_id, revoked_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
CREATE INDEX hr_letters_employee ON hr_letters (tenant_id, employee_id, created_at);
CREATE UNIQUE INDEX hr_letters_approval ON hr_letters (tenant_id, approval_request_id) WHERE approval_request_id IS NOT NULL;
-- Unique per tenant (catalog guard: every tenant-table unique key leads with tenant_id). The public lookup has
-- no tenant, so a plain index serves the door; the door answers only when exactly one letter matches.
CREATE UNIQUE INDEX hr_letters_verification ON hr_letters (tenant_id, verification_hash)
    WHERE verification_hash IS NOT NULL;
CREATE INDEX hr_letters_verification_lookup ON hr_letters (verification_hash) WHERE verification_hash IS NOT NULL;
CREATE TRIGGER hr_letters_updated_at BEFORE UPDATE ON hr_letters FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE hr_letters IS
    'Tenant-owned. HR letter requested by / for an employee; approval through approval_requests; issued PDF + verification hash (T-0123).';

-- PENDING → ISSUED / REJECTED / CANCELLED; ISSUED → REVOKED. The request never changes; an issued letter never
-- changes its PDF, hashes, template or issue date.
CREATE FUNCTION hr_letters_check_status() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF NEW.status IS DISTINCT FROM OLD.status AND NOT (
           (OLD.status = 'PENDING' AND NEW.status IN ('ISSUED', 'REJECTED', 'CANCELLED'))
        OR (OLD.status = 'ISSUED' AND NEW.status = 'REVOKED')) THEN
        RAISE EXCEPTION 'letter status cannot move from % to %', OLD.status, NEW.status USING ERRCODE = '23514';
    END IF;
    IF (NEW.employee_id, NEW.letter_type, NEW.language, NEW.addressee, NEW.purpose, NEW.requested_by_membership_id)
       IS DISTINCT FROM
       (OLD.employee_id, OLD.letter_type, OLD.language, OLD.addressee, OLD.purpose, OLD.requested_by_membership_id) THEN
        RAISE EXCEPTION 'a letter request cannot change' USING ERRCODE = '23514';
    END IF;
    IF OLD.pdf IS NOT NULL
       AND (NEW.pdf, NEW.pdf_sha256, NEW.verification_hash, NEW.template_id, NEW.issued_on, NEW.issued_at)
           IS DISTINCT FROM
           (OLD.pdf, OLD.pdf_sha256, OLD.verification_hash, OLD.template_id, OLD.issued_on, OLD.issued_at) THEN
        RAISE EXCEPTION 'an issued letter cannot change' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION hr_letters_check_status() FROM PUBLIC;
CREATE TRIGGER hr_letters_check_status BEFORE UPDATE ON hr_letters FOR EACH ROW EXECUTE FUNCTION hr_letters_check_status();

-- RLS -------------------------------------------------------------------------------------------

ALTER TABLE letter_templates ENABLE ROW LEVEL SECURITY;
ALTER TABLE letter_templates FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON letter_templates
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE hr_letters ENABLE ROW LEVEL SECURITY;
ALTER TABLE hr_letters FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON hr_letters
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
-- The verification door only (see the header): app_definer sees every row, but only the columns granted below.
CREATE POLICY definer_read ON hr_letters FOR SELECT TO app_definer USING (true);

-- Grants ----------------------------------------------------------------------------------------

GRANT SELECT ON letter_templates, hr_letters TO app_user, app_worker;

GRANT INSERT (tenant_id, letter_type, language, title, body, active) ON letter_templates TO app_user, app_worker;
GRANT UPDATE (title, body, active) ON letter_templates TO app_user, app_worker;

GRANT INSERT (tenant_id, employee_id, letter_type, language, addressee, purpose, requested_by_membership_id)
    ON hr_letters TO app_user, app_worker;
GRANT UPDATE (status, approval_request_id, template_id, pdf, pdf_sha256, verification_hash, issued_on, issued_at,
              decided_at, revoked_at, revoked_by_membership_id)
    ON hr_letters TO app_user, app_worker;

GRANT SELECT (verification_hash, letter_type, issued_on, status) ON hr_letters TO app_definer;

-- The door ----------------------------------------------------------------------------------------

-- Public verification of a printed letter: the SHA-256 of the code (never the code itself). One row for an ISSUED
-- (valid) or REVOKED (not valid) letter; no row for anything else (unknown, pending, rejected) — the caller answers
-- "not valid" without telling which. Codes are unique per tenant only; if two tenants ever held the same code
-- (80 random bits, not expected) the door fails closed and answers no row.
CREATE FUNCTION letters_verify(p_code_hash bytea)
RETURNS TABLE (letter_type text, issued_on date, valid boolean)
LANGUAGE sql STABLE SECURITY DEFINER
SET search_path = pg_catalog, public, pg_temp
AS $fn$
    WITH m AS (
        SELECT l.letter_type, l.issued_on, l.status
        FROM public.hr_letters AS l
        WHERE l.verification_hash = p_code_hash
    )
    SELECT m.letter_type, m.issued_on, m.status = 'ISSUED'
    FROM m
    WHERE m.status IN ('ISSUED', 'REVOKED') AND (SELECT count(*) FROM m) = 1;
$fn$;
SELECT migration_assign_definer('letters_verify(bytea)', ARRAY['app_user']);

-- Permission catalog (global, no runtime grant): the codes the letters crate checks.
INSERT INTO permissions (code, module, description)
VALUES ('letters.letter.read', 'letters', 'View HR letters of people in scope and download issued ones'),
       ('letters.letter.request', 'letters', 'Request an HR letter for oneself'),
       ('letters.letter.request_on_behalf', 'letters', 'Request an HR letter for another employee in scope'),
       ('letters.letter.revoke', 'letters', 'Revoke an issued HR letter'),
       ('letters.template.read', 'letters', 'View the HR letter templates'),
       ('letters.template.manage', 'letters', 'Edit the HR letter templates')
ON CONFLICT (code) DO NOTHING;
