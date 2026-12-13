-- 0034 — T-0147 request designer (spec ai-workspace/specs/ux/10-request-designer.md §8.2, decisions D1–D8).
--   approval_request_types  designer settings: category, descriptions, lifecycle DRAFT → PUBLISHED (stop switch stays
--                           `enabled`), published form version, audience (ids only), submit limit, requester may
--                           cancel, reference prefix, after-approval notify targets. A never-published draft may be
--                           deleted (trigger-guarded); a published type never goes back to DRAFT.
--   approval_form_versions  NEW tenant table: the form of a request type, one row per published version plus at most
--                           one draft row (published_at IS NULL). Published rows are immutable (trigger).
--   approval_chains         DELETE only for the chains of a never-published draft type (trigger-guarded).
--   approval_requests       form_version + answers. Answers may hold free text: they are read under RLS by the
--                           approvals crate only, never logged, audited, published or put in a notification (D8).
--                           Condition fields are also copied into `facts` as scalars by the crate. UPDATE (answers)
--                           only for the requester's resubmit of a RETURNED request (crate rule; the status trigger
--                           still freezes terminal requests).
-- Expand only (backend/migrations/README.md rule 2): every new column is nullable or has a default; existing rows keep
-- their meaning (every existing type is PUBLISHED with no form, so built-in requests behave exactly as before).
-- Number 0034 given by claude-orch (0033 = T-0144).

-- Request types: designer settings -----------------------------------------------------------------------------------
ALTER TABLE approval_request_types
    ADD COLUMN category               text    NOT NULL DEFAULT 'PEOPLE'
        CHECK (category IN ('PEOPLE', 'TIME', 'FINANCE', 'SERVICES', 'OTHER')),
    ADD COLUMN description_ar         text    CHECK (char_length(description_ar) BETWEEN 1 AND 300),
    ADD COLUMN description_en         text    CHECK (char_length(description_en) BETWEEN 1 AND 300),
    ADD COLUMN lifecycle              text    NOT NULL DEFAULT 'PUBLISHED' CHECK (lifecycle IN ('DRAFT', 'PUBLISHED')),
    ADD COLUMN published_form_version integer CHECK (published_form_version BETWEEN 1 AND 100000),
    -- NULL = every active employee. Else {legal_entity_ids, org_unit_ids, min_service_months, role_codes, include,
    -- exclude}: ids and codes only, validated by the approvals crate.
    ADD COLUMN audience               jsonb   CHECK (audience IS NULL
        OR (jsonb_typeof(audience) = 'object' AND octet_length(audience::text) <= 16384)),
    ADD COLUMN submit_limit           jsonb   NOT NULL DEFAULT '{"kind": "NONE"}'
        CHECK (jsonb_typeof(submit_limit) = 'object' AND octet_length(submit_limit::text) <= 256),
    ADD COLUMN requester_can_cancel   boolean NOT NULL DEFAULT true,
    ADD COLUMN reference_prefix       text    CHECK (reference_prefix ~ '^[A-Z]{2,6}$'),
    -- Notify targets after the final decision (role codes, membership ids, flags); NULL = the requester only.
    ADD COLUMN after_approval         jsonb   CHECK (after_approval IS NULL
        OR (jsonb_typeof(after_approval) = 'object' AND octet_length(after_approval::text) <= 16384)),
    ADD CONSTRAINT approval_request_types_published_has_lifecycle
        CHECK (published_form_version IS NULL OR lifecycle = 'PUBLISHED');
COMMENT ON COLUMN approval_request_types.lifecycle IS
    'T-0147 D1: DRAFT (admins only, never submittable) → PUBLISHED. Stopping a type is enabled = false.';
COMMENT ON COLUMN approval_request_types.audience IS
    'T-0147 D5: who may submit (ids and codes only); NULL = every active employee.';

GRANT INSERT (category, description_ar, description_en, lifecycle, audience, submit_limit, requester_can_cancel,
              reference_prefix, after_approval)
    ON approval_request_types TO app_user, app_worker;
GRANT UPDATE (category, description_ar, description_en, lifecycle, published_form_version, audience, submit_limit,
              requester_can_cancel, reference_prefix, after_approval)
    ON approval_request_types TO app_user, app_worker;
GRANT DELETE ON approval_request_types TO app_user, app_worker;

-- A published type never goes back to DRAFT and its published version only moves forward; only a never-published
-- draft may be deleted (its requests, if any, are refused by their FK anyway).
CREATE FUNCTION approval_request_types_guard() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF TG_OP = 'DELETE' THEN
        IF OLD.lifecycle <> 'DRAFT' OR OLD.published_form_version IS NOT NULL THEN
            RAISE EXCEPTION 'only a never-published draft request type can be deleted'
                USING ERRCODE = 'check_violation';
        END IF;
        RETURN OLD;
    END IF;
    IF OLD.lifecycle = 'PUBLISHED' AND NEW.lifecycle <> 'PUBLISHED' THEN
        RAISE EXCEPTION 'a published request type cannot become a draft again' USING ERRCODE = 'check_violation';
    END IF;
    IF OLD.published_form_version IS NOT NULL
       AND (NEW.published_form_version IS NULL OR NEW.published_form_version < OLD.published_form_version) THEN
        RAISE EXCEPTION 'the published form version only moves forward' USING ERRCODE = 'check_violation';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION approval_request_types_guard() FROM PUBLIC;
CREATE TRIGGER approval_request_types_guard BEFORE UPDATE OR DELETE ON approval_request_types
    FOR EACH ROW EXECUTE FUNCTION approval_request_types_guard();

-- Chains: deletable only with their never-published draft type -------------------------------------------------------
CREATE FUNCTION approval_chains_guard_delete() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM approval_request_types t
                   WHERE t.tenant_id = OLD.tenant_id AND t.id = OLD.request_type_id
                     AND t.lifecycle = 'DRAFT' AND t.published_form_version IS NULL) THEN
        RAISE EXCEPTION 'a chain is deleted only with its never-published draft type' USING ERRCODE = 'check_violation';
    END IF;
    RETURN OLD;
END
$fn$;
REVOKE ALL ON FUNCTION approval_chains_guard_delete() FROM PUBLIC;
CREATE TRIGGER approval_chains_guard_delete BEFORE DELETE ON approval_chains
    FOR EACH ROW EXECUTE FUNCTION approval_chains_guard_delete();
GRANT DELETE ON approval_chains TO app_user, app_worker;

-- Form versions --------------------------------------------------------------------------------------------------------
CREATE TABLE approval_form_versions (
    id                         uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                  uuid        NOT NULL REFERENCES tenants (id),
    request_type_id            uuid        NOT NULL,
    version                    integer     NOT NULL CHECK (version BETWEEN 1 AND 100000),
    -- The field definitions (labels, settings, option codes): configuration, no personal data. Validated by the
    -- approvals crate (≤ 30 fields, keys f1, f2 … never reused).
    fields                     jsonb       NOT NULL DEFAULT '[]'
        CHECK (jsonb_typeof(fields) = 'array' AND jsonb_array_length(fields) <= 30
               AND octet_length(fields::text) <= 131072),
    created_by_membership_id   uuid        NOT NULL,
    published_at               timestamptz,
    published_by_membership_id uuid,
    created_at                 timestamptz NOT NULL DEFAULT now(),
    updated_at                 timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, request_type_id, version),
    CONSTRAINT approval_form_versions_request_type_fk FOREIGN KEY (tenant_id, request_type_id)
        REFERENCES approval_request_types (tenant_id, id),
    CONSTRAINT approval_form_versions_created_by_fk FOREIGN KEY (tenant_id, created_by_membership_id)
        REFERENCES user_memberships (tenant_id, id),
    CONSTRAINT approval_form_versions_published_by_fk FOREIGN KEY (tenant_id, published_by_membership_id)
        REFERENCES user_memberships (tenant_id, id),
    CONSTRAINT approval_form_versions_published_pair
        CHECK ((published_at IS NULL) = (published_by_membership_id IS NULL))
);
-- At most one draft per type.
CREATE UNIQUE INDEX approval_form_versions_one_draft ON approval_form_versions (tenant_id, request_type_id)
    WHERE published_at IS NULL;
CREATE INDEX approval_form_versions_created_by ON approval_form_versions (tenant_id, created_by_membership_id);
CREATE INDEX approval_form_versions_published_by ON approval_form_versions (tenant_id, published_by_membership_id)
    WHERE published_by_membership_id IS NOT NULL;
ALTER TABLE approval_form_versions ENABLE ROW LEVEL SECURITY;
ALTER TABLE approval_form_versions FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON approval_form_versions
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
CREATE TRIGGER approval_form_versions_set_updated_at BEFORE UPDATE ON approval_form_versions
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE approval_form_versions IS
    'Tenant-owned. Form versions of request types (T-0147): one row per publish + at most one draft. Published rows are immutable.';

-- A published version never changes or disappears: requests submitted with it are read with its fields.
CREATE FUNCTION approval_form_versions_guard() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF OLD.published_at IS NOT NULL THEN
        RAISE EXCEPTION 'a published form version is immutable' USING ERRCODE = 'check_violation';
    END IF;
    IF TG_OP = 'DELETE' THEN
        RETURN OLD;
    END IF;
    IF NEW.tenant_id <> OLD.tenant_id OR NEW.request_type_id <> OLD.request_type_id OR NEW.version <> OLD.version THEN
        RAISE EXCEPTION 'a form version keeps its type and number' USING ERRCODE = 'check_violation';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION approval_form_versions_guard() FROM PUBLIC;
CREATE TRIGGER approval_form_versions_guard BEFORE UPDATE OR DELETE ON approval_form_versions
    FOR EACH ROW EXECUTE FUNCTION approval_form_versions_guard();

GRANT SELECT, DELETE ON approval_form_versions TO app_user, app_worker;
GRANT INSERT (tenant_id, request_type_id, version, fields, created_by_membership_id)
    ON approval_form_versions TO app_user, app_worker;
GRANT UPDATE (fields, published_at, published_by_membership_id) ON approval_form_versions TO app_user, app_worker;

-- Requests: form version + answers -----------------------------------------------------------------------------------
ALTER TABLE approval_requests
    ADD COLUMN form_version integer CHECK (form_version BETWEEN 1 AND 100000),
    ADD COLUMN answers      jsonb   CHECK (answers IS NULL
        OR (jsonb_typeof(answers) = 'object' AND octet_length(answers::text) <= 16384)),
    ADD CONSTRAINT approval_requests_answers_have_version CHECK (answers IS NULL OR form_version IS NOT NULL);
COMMENT ON COLUMN approval_requests.answers IS
    'T-0147 D8: form answers (may hold free text). Read only by the approvals crate for the requester, the deciders and '
    'holders of approvals.request.read in reach; never logged, audited, published or notified.';
-- Submit limits ("one open request", "once every N days") per subject and type.
CREATE INDEX approval_requests_type_subject ON approval_requests (tenant_id, request_type_id, subject_ref, submitted_at DESC);

GRANT INSERT (form_version, answers) ON approval_requests TO app_user, app_worker;
GRANT UPDATE (answers) ON approval_requests TO app_user, app_worker;
