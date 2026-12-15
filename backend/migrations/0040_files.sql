-- 0040 — T-0111 part F1: uploaded files (layer 1 module `files`).
--
-- (1) files: one row per uploaded file. The bytes are NEVER here: they are in S3-compatible storage under the key
--     `<tenant_id>/<id>`, encrypted by the application with the tenant's own key (T-0109) before they leave the API.
--     A file belongs to a record of another module: `owner_type` is a code, `owner_id` that record's id. There is no
--     foreign key because the owner can be any module; the owning module decides who may attach, open or remove
--     (port `files::FileOwner`), and without an owner registered for the type every access is refused.
--     Life: AWAITING_UPLOAD → QUARANTINED → CLEAN / INFECTED / SCAN_FAILED; any of them → REMOVED. Only a CLEAN file
--     can be opened. `SCAN_FAILED` (the scanner could not decide) may go back to QUARANTINED for another check.
--     What the uploader declared (name, type, size, SHA-256) never changes; the server checks the bytes against it.
-- (2) Retention: `retain_until` (last day the bytes must be kept) and `legal_hold`. The decision to delete the bytes
--     (`purge_started_at`) is refused by the trigger while either of them forbids it; `purged_at` = the bytes are gone.
--     The row itself stays as the record that the file existed. The retention PERIOD is not decided (counsel).
-- (3) file_links: a download link is 256 random bits handed to ONE membership for ONE file for at most 10 minutes.
--     Only its SHA-256 is stored. Expired links are deleted by the files job.
-- File names are personal data: under RLS, never logged, never in the audit trail. No permission code: access is the
-- owning module's. No data is written. Additive.
--
-- Written by claude-backend (card T-0111 F1; 0040 given by claude-orch, 0037–0039 belong to T-0168, T-0171 and
-- T-0149), claude-db sign-off.

-- files -----------------------------------------------------------------------------------------

CREATE TABLE files (
    id                          uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                   uuid        NOT NULL REFERENCES tenants (id),
    owner_type                  text        NOT NULL CHECK (owner_type ~ '^[a-z][a-z0-9_]{0,62}$'),
    owner_id                    uuid        NOT NULL,
    file_name                   text        NOT NULL CHECK (char_length(file_name) BETWEEN 1 AND 200),
    content_type                text        NOT NULL CHECK (content_type IN ('application/pdf', 'image/jpeg', 'image/png')),
    size_bytes                  bigint      NOT NULL CHECK (size_bytes BETWEEN 1 AND 10485760),
    sha256                      bytea       NOT NULL CHECK (octet_length(sha256) = 32),
    status                      text        NOT NULL DEFAULT 'AWAITING_UPLOAD'
                                            CHECK (status IN ('AWAITING_UPLOAD', 'QUARANTINED', 'CLEAN', 'INFECTED',
                                                              'SCAN_FAILED', 'REMOVED')),
    uploaded_by_membership_id   uuid        NOT NULL,
    uploaded_at                 timestamptz,
    scanned_at                  timestamptz,
    -- Which scanner gave the last verdict (a code, for example `test`).
    scanner                     text        CHECK (scanner ~ '^[a-z][a-z0-9_.-]{0,62}$'),
    removed_at                  timestamptz,
    removed_by_membership_id    uuid,
    retain_until                date,
    legal_hold                  boolean     NOT NULL DEFAULT false,
    purge_started_at            timestamptz,
    purged_at                   timestamptz,
    created_at                  timestamptz NOT NULL DEFAULT now(),
    updated_at                  timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT files_uploaded_by_fk FOREIGN KEY (tenant_id, uploaded_by_membership_id)
        REFERENCES user_memberships (tenant_id, id),
    CONSTRAINT files_removed_by_fk FOREIGN KEY (tenant_id, removed_by_membership_id)
        REFERENCES user_memberships (tenant_id, id),
    CONSTRAINT files_uploaded_when_stored CHECK (
        status = 'REMOVED' OR (status = 'AWAITING_UPLOAD') = (uploaded_at IS NULL)),
    CONSTRAINT files_verdict_has_a_scanner CHECK (
        status NOT IN ('CLEAN', 'INFECTED') OR (scanned_at IS NOT NULL AND scanner IS NOT NULL)),
    CONSTRAINT files_removed_complete CHECK (
        (status = 'REMOVED') = (removed_at IS NOT NULL)
        AND (removed_by_membership_id IS NULL OR removed_at IS NOT NULL)),
    CONSTRAINT files_purge_only_when_unreachable CHECK (
        purge_started_at IS NULL OR (status IN ('REMOVED', 'INFECTED') AND NOT legal_hold)),
    CONSTRAINT files_purged_after_start CHECK (purged_at IS NULL OR purge_started_at IS NOT NULL)
);
CREATE INDEX files_owner ON files (tenant_id, owner_type, owner_id, created_at);
CREATE TRIGGER files_updated_at BEFORE UPDATE ON files
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE files IS
    'Tenant-owned. Uploaded files: metadata, scan state, retention; the encrypted bytes are in object storage (T-0111).';

CREATE FUNCTION files_check_change() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF NEW.status IS DISTINCT FROM OLD.status AND NOT (
           (OLD.status = 'AWAITING_UPLOAD' AND NEW.status IN ('QUARANTINED', 'REMOVED'))
        OR (OLD.status = 'QUARANTINED' AND NEW.status IN ('CLEAN', 'INFECTED', 'SCAN_FAILED', 'REMOVED'))
        OR (OLD.status = 'SCAN_FAILED' AND NEW.status IN ('QUARANTINED', 'REMOVED'))
        OR (OLD.status IN ('CLEAN', 'INFECTED') AND NEW.status = 'REMOVED')) THEN
        RAISE EXCEPTION 'file status cannot move from % to %', OLD.status, NEW.status USING ERRCODE = '23514';
    END IF;
    IF (NEW.owner_type, NEW.owner_id, NEW.file_name, NEW.content_type, NEW.size_bytes, NEW.sha256,
        NEW.uploaded_by_membership_id, NEW.created_at)
       IS DISTINCT FROM (OLD.owner_type, OLD.owner_id, OLD.file_name, OLD.content_type, OLD.size_bytes, OLD.sha256,
        OLD.uploaded_by_membership_id, OLD.created_at) THEN
        RAISE EXCEPTION 'what was declared for a file cannot change' USING ERRCODE = '23514';
    END IF;
    IF OLD.purge_started_at IS NOT NULL AND NEW.purge_started_at IS DISTINCT FROM OLD.purge_started_at THEN
        RAISE EXCEPTION 'a started purge cannot be changed' USING ERRCODE = '23514';
    END IF;
    -- `retain_until` is the last day the bytes are kept (Saudi calendar day).
    IF OLD.purge_started_at IS NULL AND NEW.purge_started_at IS NOT NULL
       AND NEW.retain_until IS NOT NULL AND (now() AT TIME ZONE 'Asia/Riyadh')::date <= NEW.retain_until THEN
        RAISE EXCEPTION 'the file is still inside its retention period' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION files_check_change() FROM PUBLIC;
CREATE TRIGGER files_change BEFORE UPDATE ON files
    FOR EACH ROW EXECUTE FUNCTION files_check_change();

-- file_links ------------------------------------------------------------------------------------

CREATE TABLE file_links (
    id              uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       uuid        NOT NULL REFERENCES tenants (id),
    file_id         uuid        NOT NULL,
    membership_id   uuid        NOT NULL,
    token_hash      bytea       NOT NULL CHECK (octet_length(token_hash) = 32),
    expires_at      timestamptz NOT NULL,
    created_at      timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, token_hash),
    CONSTRAINT file_links_short_lived CHECK (
        expires_at > created_at AND expires_at <= created_at + interval '10 minutes'),
    CONSTRAINT file_links_file_fk FOREIGN KEY (tenant_id, file_id) REFERENCES files (tenant_id, id),
    CONSTRAINT file_links_membership_fk FOREIGN KEY (tenant_id, membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
CREATE INDEX file_links_file ON file_links (tenant_id, file_id);
CREATE INDEX file_links_expiry ON file_links (tenant_id, expires_at);
COMMENT ON TABLE file_links IS
    'Tenant-owned. Short-lived download links, bound to one membership and one file; only the hash is stored (T-0111).';

-- Row-level security (ADR-0002 template) ---------------------------------------------------------

ALTER TABLE files ENABLE ROW LEVEL SECURITY;
ALTER TABLE files FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON files
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE file_links ENABLE ROW LEVEL SECURITY;
ALTER TABLE file_links FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON file_links
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- Grants (never `id`, never the timestamps the database sets) --------------------------------------

GRANT SELECT ON files TO app_user, app_worker;
GRANT INSERT (tenant_id, owner_type, owner_id, file_name, content_type, size_bytes, sha256, uploaded_by_membership_id,
              retain_until)
    ON files TO app_user, app_worker;
GRANT UPDATE (status, uploaded_at, scanned_at, scanner, removed_at, removed_by_membership_id, retain_until, legal_hold,
              purge_started_at, purged_at)
    ON files TO app_user, app_worker;

GRANT SELECT ON file_links TO app_user, app_worker;
GRANT INSERT (tenant_id, file_id, membership_id, token_hash, expires_at) ON file_links TO app_user, app_worker;
GRANT DELETE ON file_links TO app_user, app_worker;
