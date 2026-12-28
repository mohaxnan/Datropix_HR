-- T-0176 S1 · the company's own letter kinds and the versions of every letter text (module `letters`).
--   letter_kinds              a kind of letter a company offers: the five built-in ones (origin BUILTIN, the codes of
--                             0023) and its own (origin COMPANY, code `co_<slug>`: never collides with a later
--                             built-in). Names, on / off, self-service, who may ask (the approvals audience), the
--                             questions asked with the request, the date style. Never deleted: off = no new requests.
--   letter_template_versions  every saved wording of a kind in a language: header, title, body and footer as PLAIN
--                             TEXT with {{placeholders}} (never Typst markup: the layout is code). Insert-only: a
--                             saved version never changes, so a letter printed with it can always be explained. The
--                             current wording of a kind and language is the row with the highest version_no.
-- Both tables are tenant-owned and follow the 0015 pattern: tenant_id NOT NULL + FK, UNIQUE (tenant_id, id),
-- composite FKs, ENABLE + FORCE RLS, policy tenant_isolation, column grants; nothing is deleted.
--
-- Additive: `letter_templates` and `hr_letters` (0023) are not touched. The built-in letters keep their head row in
-- `letter_templates` and are requested and issued exactly as before; the api writes their kind row and version 1 of
-- their present wording the first time the module runs (`letters::ensure_setup`), so no tenant row is written here
-- and the release before this one keeps working. Requests of company kinds, the version on an issued letter and
-- numbering come with T-0176 S2 and its own migration.
-- No new permission: the kinds and versions use `letters.template.read` / `letters.template.manage` (0023).

-- letter_kinds ----------------------------------------------------------------------------------

CREATE TABLE letter_kinds (
    id              uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       uuid        NOT NULL REFERENCES tenants (id),
    code            text        NOT NULL,
    origin          text        NOT NULL CHECK (origin IN ('BUILTIN', 'COMPANY')),
    name_ar         text        NOT NULL CHECK (char_length(name_ar) BETWEEN 1 AND 120),
    name_en         text        NOT NULL CHECK (char_length(name_en) BETWEEN 1 AND 120),
    -- Off = no new requests; a waiting request is still decided and issued.
    enabled         boolean     NOT NULL DEFAULT true,
    -- An employee may ask for it himself (otherwise HR asks on his behalf).
    self_service    boolean     NOT NULL DEFAULT true,
    -- Who may ask (the approvals audience object, checked by the api); NULL = everyone.
    audience        jsonb       CHECK (audience IS NULL OR jsonb_typeof(audience) = 'object'),
    needs_addressee boolean     NOT NULL DEFAULT false,
    needs_purpose   boolean     NOT NULL DEFAULT false,
    -- Up to 5 questions asked with the request (key, labels, type, options, required), checked by the api.
    answer_fields   jsonb       NOT NULL DEFAULT '[]'
                                CHECK (jsonb_typeof(answer_fields) = 'array' AND jsonb_array_length(answer_fields) <= 5),
    -- How a date placeholder without a form prints; COMPANY = the company's display.calendar setting.
    date_style      text        NOT NULL DEFAULT 'COMPANY'
                                CHECK (date_style IN ('COMPANY', 'GREGORIAN', 'HIJRI', 'BOTH')),
    created_at      timestamptz NOT NULL DEFAULT now(),
    updated_at      timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, code),
    CONSTRAINT letter_kinds_code_matches_origin CHECK (
        (origin = 'BUILTIN' AND code IN ('SALARY_CERTIFICATE', 'EXPERIENCE', 'NOC', 'EMBASSY', 'SALARY_TRANSFER'))
        OR (origin = 'COMPANY' AND code ~ '^co_[a-z0-9_]{1,27}$'))
);
CREATE TRIGGER letter_kinds_updated_at BEFORE UPDATE ON letter_kinds
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE letter_kinds IS
    'Tenant-owned. A kind of HR letter: built-in or the company''s own; who may ask, questions, date style (T-0176).';

-- letter_template_versions ----------------------------------------------------------------------

CREATE TABLE letter_template_versions (
    id                      uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id               uuid        NOT NULL REFERENCES tenants (id),
    kind_code               text        NOT NULL,
    language                text        NOT NULL CHECK (language IN ('AR', 'EN')),
    version_no              integer     NOT NULL CHECK (version_no >= 1),
    -- Same limits as letter_templates (0023). Header and footer may be empty.
    title                   text        NOT NULL CHECK (char_length(title) BETWEEN 1 AND 200),
    body                    text        NOT NULL CHECK (char_length(body) BETWEEN 1 AND 8000),
    header                  text        NOT NULL DEFAULT '' CHECK (char_length(header) <= 500),
    footer                  text        NOT NULL DEFAULT '' CHECK (char_length(footer) <= 500),
    -- NULL = written by the module itself (version 1 of a built-in letter).
    saved_by_membership_id  uuid,
    saved_at                timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, kind_code, language, version_no),
    CONSTRAINT letter_template_versions_kind_fk FOREIGN KEY (tenant_id, kind_code)
        REFERENCES letter_kinds (tenant_id, code),
    CONSTRAINT letter_template_versions_saved_by_fk FOREIGN KEY (tenant_id, saved_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
COMMENT ON TABLE letter_template_versions IS
    'Tenant-owned. Insert-only versions of a letter kind''s wording per language; the highest version_no is current (T-0176).';

-- RLS -------------------------------------------------------------------------------------------

ALTER TABLE letter_kinds ENABLE ROW LEVEL SECURITY;
ALTER TABLE letter_kinds FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON letter_kinds
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE letter_template_versions ENABLE ROW LEVEL SECURITY;
ALTER TABLE letter_template_versions FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON letter_template_versions
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- Grants ----------------------------------------------------------------------------------------
-- The worker seeds the built-in kinds too (the letter decision job runs `ensure_setup`), so both runtime roles
-- hold the same rights. The code and the origin of a kind never change; a version is never updated or deleted.

GRANT SELECT ON letter_kinds, letter_template_versions TO app_user, app_worker;

GRANT INSERT (tenant_id, code, origin, name_ar, name_en, enabled, self_service, audience, needs_addressee,
              needs_purpose, answer_fields, date_style)
    ON letter_kinds TO app_user, app_worker;
GRANT UPDATE (name_ar, name_en, enabled, self_service, audience, needs_addressee, needs_purpose, answer_fields,
              date_style)
    ON letter_kinds TO app_user, app_worker;

GRANT INSERT (tenant_id, kind_code, language, version_no, title, body, header, footer, saved_by_membership_id)
    ON letter_template_versions TO app_user, app_worker;
