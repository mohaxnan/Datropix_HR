-- T-0009 · Demo tenant-owned table: the reference pattern every new tenant table copies.
-- It carries no business meaning and no personal data. A later migration may drop it once real
-- Phase 2 tables exist (never edit this file after merge).
--
-- Checklist for every tenant-owned table (ADR-0002 + A1.5/A1.6):
--   1. tenant_id uuid NOT NULL REFERENCES tenants (id)
--   2. UNIQUE (tenant_id, id)
--   3. FKs to other tenant tables are composite: (tenant_id, x_id) REFERENCES x (tenant_id, id)
--   4. ENABLE + FORCE ROW LEVEL SECURITY
--   5. POLICY tenant_isolation with the exact NULLIF expression below, USING and WITH CHECK
--   6. explicit GRANTs to app_user / app_worker (nothing by default)
--   7. an entry (name + insert fixture) in backend/crates/db/tests/common/mod.rs TENANT_TABLES:
--      tests/isolation.rs then runs the read AND write isolation tests on it; the catalog test
--      fails while the entry is missing. Items 1-5 are checked by the catalog test in every schema.

CREATE TABLE demo_notes (
    id                    uuid        PRIMARY KEY,
    tenant_id             uuid        NOT NULL REFERENCES tenants (id),
    author_membership_id  uuid        NOT NULL,
    body                  text        NOT NULL CHECK (char_length(body) BETWEEN 1 AND 2000),
    created_at            timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    FOREIGN KEY (tenant_id, author_membership_id) REFERENCES user_memberships (tenant_id, id)
);
CREATE INDEX demo_notes_author ON demo_notes (tenant_id, author_membership_id);

ALTER TABLE demo_notes ENABLE ROW LEVEL SECURITY;
ALTER TABLE demo_notes FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON demo_notes
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

GRANT SELECT, INSERT, UPDATE, DELETE ON demo_notes TO app_user, app_worker;
