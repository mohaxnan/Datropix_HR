-- 0090 — T-0264 S1: a new hire fills his own file before day one (the pre-hire space), and an inviter who loses
-- access loses his open invitations.
--
-- user_memberships  + kind: 'member' (every row so far) or 'prehire': a person invited to fill his own file. A pre-hire
--                     membership holds no role (trigger below) and the api lets its sessions reach only the pre-hire
--                     routes (session layer). It changes once, prehire -> member, when the person is hired (the people
--                     module, through the access crate); never back.
-- prehire_form_fields  the company's choice of what a new hire fills (field code + required). No row = the built-in
--                     default of the people module. Codes are checked there (a fixed catalogue).
-- prehire_paper_types  the company's list of papers a new hire uploads (names ar / en, required, order).
-- prehire_spaces    one space per invited draft: the sections HR chose, a copy of the company's form at the time of the
--                     invitation (so a later change of the form does not change an open space), the person's membership
--                     once he accepted, the privacy notice he accepted (version + time) and his submission: ONE
--                     ciphertext bound to the row (ADR-0013), like the draft. Statuses OPEN -> SUBMITTED -> HIRED, or
--                     CLOSED (cancelled / draft discarded). Never deleted at runtime.
-- prehire_space_papers  the papers of one space (a copy of the company list); a file of the files module belongs to one
--                     (owner_type `prehire_paper`), so it passes the files content and scan check.
-- user_invites      kind widened to 'prehire' + prehire_space_id (exactly for that kind); a pre-hire invitation hands
--                     out no role (role_codes empty), a member invitation at least one (as before).
-- auth_invite_accept  same signature, new body (d707-2, the CHECK and the door in ONE migration): 'member' as before;
--                     'prehire' makes a membership of kind prehire without roles and links it to its OPEN space, which
--                     must not have a person yet; any other kind is refused.
-- s707-1            an inviter whose membership stops being active, or who loses or narrows a role assignment, loses
--                     his open invitations in the same statement (triggers; every path, including later ones).
--
-- Works with the code of the release before it: new tables; new nullable or defaulted columns (no rewrite, every
-- existing row reads 'member' / NULL); the widened CHECKs accept every existing row; the door keeps its signature and
-- its answers for 'member'. The old code never writes 'prehire'. The s707-1 triggers change behaviour for the old code
-- too (deactivating an inviter revokes his open invitations), which is the intended fix. No new permission: the
-- company side uses `people.employee.write` (the right that owns drafts). The submission is personal data, sealed;
-- names, codes and flags are configuration. The api and the worker get the same rights on the people tables.
--
-- Written by claude-backend (card T-0264 S1; 0090 = next free: main ends at 0089, no open PR holds a migration);
-- claude-db sign-off pending.

-- user_memberships.kind -----------------------------------------------------------------------------

ALTER TABLE user_memberships
    ADD COLUMN kind text NOT NULL DEFAULT 'member'
        CONSTRAINT user_memberships_kind CHECK (kind IN ('member', 'prehire'));
COMMENT ON COLUMN user_memberships.kind IS
    'member = a user of the company; prehire = a person filling his own file before he starts (no role, pre-hire routes only). Changes only prehire -> member.';

CREATE FUNCTION user_memberships_kind_once() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF NEW.kind IS DISTINCT FROM OLD.kind AND NOT (OLD.kind = 'prehire' AND NEW.kind = 'member') THEN
        RAISE EXCEPTION 'user_memberships: kind changes only from prehire to member' USING ERRCODE = '42501';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION user_memberships_kind_once() FROM PUBLIC;
CREATE TRIGGER user_memberships_kind_once BEFORE UPDATE OF kind ON user_memberships
    FOR EACH ROW EXECUTE FUNCTION user_memberships_kind_once();

-- A pre-hire membership holds no role: whatever assigns one is refused.
CREATE FUNCTION membership_roles_not_prehire() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF EXISTS (SELECT 1 FROM public.user_memberships AS m
               WHERE m.tenant_id = NEW.tenant_id AND m.id = NEW.membership_id AND m.kind = 'prehire') THEN
        RAISE EXCEPTION 'membership_roles: a pre-hire membership holds no role' USING ERRCODE = '42501';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION membership_roles_not_prehire() FROM PUBLIC;
CREATE TRIGGER membership_roles_not_prehire BEFORE INSERT OR UPDATE OF membership_id ON membership_roles
    FOR EACH ROW EXECUTE FUNCTION membership_roles_not_prehire();

-- The hire (people module, through access): prehire -> member. The accept door writes the kind of a new membership.
GRANT UPDATE (kind) ON user_memberships TO app_user, app_worker;
GRANT INSERT (kind) ON user_memberships TO app_definer;

-- prehire_form_fields ----------------------------------------------------------------------------------

CREATE TABLE prehire_form_fields (
    id         uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id  uuid        NOT NULL REFERENCES tenants (id),
    code       text        NOT NULL CHECK (code ~ '^[a-z][a-z0-9_]{0,62}$'),
    required   boolean     NOT NULL DEFAULT false,
    created_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT prehire_form_fields_code_key UNIQUE (tenant_id, code)
);
COMMENT ON TABLE prehire_form_fields IS
    'Tenant-owned. What a new hire fills himself (T-0264): field code of the people catalogue + required. No row = the built-in default.';

-- prehire_paper_types ----------------------------------------------------------------------------------

CREATE TABLE prehire_paper_types (
    id         uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id  uuid        NOT NULL REFERENCES tenants (id),
    name_ar    text        NOT NULL CHECK (char_length(name_ar) >= 1 AND char_length(name_ar) <= 200),
    name_en    text        NOT NULL CHECK (char_length(name_en) >= 1 AND char_length(name_en) <= 200),
    required   boolean     NOT NULL DEFAULT false,
    sort_order integer     NOT NULL CHECK (sort_order >= 1 AND sort_order <= 999),
    created_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id)
);
COMMENT ON TABLE prehire_paper_types IS
    'Tenant-owned. The papers a new hire uploads (T-0264): names, required, order. Company configuration.';

-- prehire_spaces -----------------------------------------------------------------------------------------

CREATE TABLE prehire_spaces (
    id                        uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                 uuid        NOT NULL REFERENCES tenants (id),
    -- NULL once the draft is gone (finished into an employee, or deleted).
    draft_id                  uuid,
    -- Set when the draft is finished (status HIRED).
    employee_id               uuid,
    -- The person, once he accepted the invitation. Written only by the accept door (app_definer, with the
    -- invitation's tenant), never by a runtime role; no FK, because I-SQL-7 needs every tenant FK probed by a
    -- runtime write and none may write this column. Memberships are deleted only with the tenant.
    membership_id             uuid,
    status                    text        NOT NULL DEFAULT 'OPEN'
                                          CHECK (status IN ('OPEN', 'SUBMITTED', 'HIRED', 'CLOSED')),
    sections                  text[]      NOT NULL
                                          CHECK (cardinality(sections) >= 1 AND cardinality(sections) <= 7
                                                 AND array_position(sections, NULL) IS NULL
                                                 AND sections <@ ARRAY['PERSONAL', 'ADDRESS', 'BANK', 'EMERGENCY_CONTACTS',
                                                                       'DEPENDANTS', 'EDUCATION', 'PAPERS']::text[]),
    -- The company's form at the time of the invitation, limited to the chosen sections.
    field_codes               text[]      NOT NULL DEFAULT '{}'
                                          CHECK (cardinality(field_codes) <= 60 AND array_position(field_codes, NULL) IS NULL),
    required_codes            text[]      NOT NULL DEFAULT '{}'
                                          CHECK (required_codes <@ field_codes AND array_position(required_codes, NULL) IS NULL),
    -- +1 on every save of the submission; a save with an old version is refused.
    version                   integer     NOT NULL DEFAULT 1 CHECK (version >= 1),
    submission_enc            bytea       CHECK (octet_length(submission_enc) >= 29 AND octet_length(submission_enc) <= 65536),
    privacy_notice_version    text        CHECK (char_length(privacy_notice_version) >= 1 AND char_length(privacy_notice_version) <= 64),
    privacy_accepted_at       timestamptz,
    submitted_at              timestamptz,
    closed_at                 timestamptz,
    created_by_membership_id  uuid        NOT NULL,
    created_at                timestamptz NOT NULL DEFAULT now(),
    updated_at                timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT prehire_spaces_privacy_pair CHECK ((privacy_notice_version IS NULL) = (privacy_accepted_at IS NULL)),
    CONSTRAINT prehire_spaces_hired_employee CHECK (status <> 'HIRED' OR employee_id IS NOT NULL),
    CONSTRAINT prehire_spaces_closed_at CHECK ((status IN ('HIRED', 'CLOSED')) = (closed_at IS NOT NULL)),
    CONSTRAINT prehire_spaces_draft_fk
        FOREIGN KEY (tenant_id, draft_id) REFERENCES employee_drafts (tenant_id, id) ON DELETE SET NULL (draft_id),
    CONSTRAINT prehire_spaces_employee_fk
        FOREIGN KEY (tenant_id, employee_id) REFERENCES employees (tenant_id, id),
    CONSTRAINT prehire_spaces_created_by_fk
        FOREIGN KEY (tenant_id, created_by_membership_id) REFERENCES user_memberships (tenant_id, id)
);
-- One live space per draft; one space per person.
CREATE UNIQUE INDEX prehire_spaces_live_draft ON prehire_spaces (tenant_id, draft_id)
    WHERE status IN ('OPEN', 'SUBMITTED');
CREATE UNIQUE INDEX prehire_spaces_membership ON prehire_spaces (tenant_id, membership_id)
    WHERE membership_id IS NOT NULL;
CREATE INDEX prehire_spaces_employee ON prehire_spaces (tenant_id, employee_id) WHERE employee_id IS NOT NULL;
CREATE INDEX prehire_spaces_created_by ON prehire_spaces (tenant_id, created_by_membership_id);
CREATE TRIGGER prehire_spaces_updated_at BEFORE UPDATE ON prehire_spaces
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE prehire_spaces IS
    'Tenant-owned. A new hire''s own space before day one (T-0264): chosen sections, form copy, his membership, privacy acceptance, sealed submission (ADR-0013).';

-- prehire_space_papers -----------------------------------------------------------------------------------

CREATE TABLE prehire_space_papers (
    id          uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id   uuid        NOT NULL REFERENCES tenants (id),
    space_id    uuid        NOT NULL,
    name_ar     text        NOT NULL CHECK (char_length(name_ar) >= 1 AND char_length(name_ar) <= 200),
    name_en     text        NOT NULL CHECK (char_length(name_en) >= 1 AND char_length(name_en) <= 200),
    required    boolean     NOT NULL,
    sort_order  integer     NOT NULL CHECK (sort_order >= 1 AND sort_order <= 999),
    created_at  timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT prehire_space_papers_space_fk
        FOREIGN KEY (tenant_id, space_id) REFERENCES prehire_spaces (tenant_id, id)
);
CREATE INDEX prehire_space_papers_space ON prehire_space_papers (tenant_id, space_id, sort_order);
COMMENT ON TABLE prehire_space_papers IS
    'Tenant-owned. The papers of one pre-hire space (copy of the company list); files of owner_type prehire_paper belong to a row.';

-- RLS + grants (people tables: the api and the worker alike) ------------------------------------------------

ALTER TABLE prehire_form_fields ENABLE ROW LEVEL SECURITY;
ALTER TABLE prehire_form_fields FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON prehire_form_fields
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE prehire_paper_types ENABLE ROW LEVEL SECURITY;
ALTER TABLE prehire_paper_types FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON prehire_paper_types
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE prehire_spaces ENABLE ROW LEVEL SECURITY;
ALTER TABLE prehire_spaces FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON prehire_spaces
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE prehire_space_papers ENABLE ROW LEVEL SECURITY;
ALTER TABLE prehire_space_papers FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON prehire_space_papers
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- The company's form is replaced as a whole (delete + insert).
GRANT SELECT, DELETE ON prehire_form_fields, prehire_paper_types TO app_user, app_worker;
GRANT INSERT (tenant_id, code, required) ON prehire_form_fields TO app_user, app_worker;
GRANT INSERT (tenant_id, name_ar, name_en, required, sort_order) ON prehire_paper_types TO app_user, app_worker;

GRANT SELECT ON prehire_spaces, prehire_space_papers TO app_user, app_worker;
GRANT INSERT (tenant_id, draft_id, sections, field_codes, required_codes, created_by_membership_id)
    ON prehire_spaces TO app_user, app_worker;
GRANT UPDATE (status, sections, employee_id, version, submission_enc, privacy_notice_version, privacy_accepted_at,
              submitted_at, closed_at)
    ON prehire_spaces TO app_user, app_worker;
GRANT INSERT (tenant_id, space_id, name_ar, name_en, required, sort_order) ON prehire_space_papers TO app_user, app_worker;

-- The accept door reads the space and links the person (under the invite tenant's RLS context).
GRANT SELECT (tenant_id, id, status, membership_id) ON prehire_spaces TO app_definer;
GRANT UPDATE (membership_id) ON prehire_spaces TO app_definer;

-- user_invites: the pre-hire kind ------------------------------------------------------------------------

ALTER TABLE user_invites DROP CONSTRAINT user_invites_kind;
ALTER TABLE user_invites DROP CONSTRAINT user_invites_role_codes_check;
ALTER TABLE user_invites
    ADD COLUMN prehire_space_id uuid,
    ADD CONSTRAINT user_invites_kind CHECK (kind IN ('member', 'prehire')),
    ADD CONSTRAINT user_invites_prehire_space CHECK ((kind = 'prehire') = (prehire_space_id IS NOT NULL)),
    -- Same element format as before; a member invitation hands out at least one role, a pre-hire one none.
    ADD CONSTRAINT user_invites_role_codes CHECK (cardinality(role_codes) <= 20
                                                  AND array_position(role_codes, NULL) IS NULL
                                                  AND (cardinality(role_codes) = 0
                                                       OR array_to_string(role_codes, ',')
                                                          ~ '^[a-z][a-z0-9_.]{0,62}(,[a-z][a-z0-9_.]{0,62})*$')),
    ADD CONSTRAINT user_invites_role_codes_kind CHECK ((kind = 'member') = (cardinality(role_codes) >= 1)),
    ADD CONSTRAINT user_invites_prehire_space_fk
        FOREIGN KEY (tenant_id, prehire_space_id) REFERENCES prehire_spaces (tenant_id, id);
CREATE INDEX user_invites_prehire_space ON user_invites (tenant_id, prehire_space_id)
    WHERE prehire_space_id IS NOT NULL;
COMMENT ON COLUMN user_invites.kind IS
    'What accepting does: member = membership with role_codes; prehire = a pre-hire membership (no role) linked to prehire_space_id (door auth_invite_accept). A new kind needs the door changed in the same migration.';

GRANT INSERT (prehire_space_id) ON user_invites TO app_user, app_worker;
-- s707-1: the triggers below run as the role that changes the membership or the assignment.
GRANT UPDATE (revoked_at) ON user_invites TO app_worker;

-- s707-1: an inviter who loses access loses his open invitations --------------------------------------------

CREATE FUNCTION user_invites_revoke_of_inviter() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
DECLARE
    v_tenant uuid;
    v_membership uuid;
BEGIN
    IF TG_TABLE_NAME = 'user_memberships' THEN
        IF NOT (OLD.status = 'active' AND NEW.status <> 'active') THEN
            RETURN NULL;
        END IF;
        v_tenant := NEW.tenant_id;
        v_membership := NEW.id;
    ELSE
        v_tenant := OLD.tenant_id;
        v_membership := OLD.membership_id;
    END IF;
    UPDATE public.user_invites AS i SET revoked_at = clock_timestamp()
    WHERE i.tenant_id = v_tenant AND i.invited_by_membership_id = v_membership
      AND i.accepted_at IS NULL AND i.revoked_at IS NULL;
    RETURN NULL;
END
$fn$;
REVOKE ALL ON FUNCTION user_invites_revoke_of_inviter() FROM PUBLIC;
CREATE TRIGGER user_memberships_revoke_invites AFTER UPDATE OF status ON user_memberships
    FOR EACH ROW EXECUTE FUNCTION user_invites_revoke_of_inviter();
CREATE TRIGGER membership_roles_revoke_invites
    AFTER DELETE OR UPDATE OF role_code, role_id, scope, scope_legal_entity_id, scope_org_unit_id ON membership_roles
    FOR EACH ROW EXECUTE FUNCTION user_invites_revoke_of_inviter();

-- The accept door ----------------------------------------------------------------------------------------
-- Same signature and answers for 'member' as 0012. 'prehire': no role check (the invitation hands out none), the
-- space must be OPEN in the invitation's company and have no person yet; the membership is written with kind
-- 'prehire' and no role, and linked to the space. Any other kind: refused (no row).

GRANT CREATE ON SCHEMA public TO app_definer;
SET LOCAL ROLE app_definer;

CREATE OR REPLACE FUNCTION auth_invite_accept(p_token_hash bytea, p_issuer text, p_subject text, p_verified_email text)
RETURNS TABLE (user_id uuid, tenant_id uuid, membership_id uuid)
LANGUAGE plpgsql SECURITY DEFINER
SET search_path = pg_catalog, public, pg_temp
AS $fn$
#variable_conflict use_column
DECLARE
    v_now constant timestamptz := clock_timestamp();
    v_previous_tenant constant text := current_setting('app.tenant_id', true);
    v_invite public.user_invites%ROWTYPE;
    v_user_id uuid;
    v_status text;
    v_email text;
    v_membership uuid;
BEGIN
    IF p_issuer IS NULL OR p_subject IS NULL OR p_verified_email IS NULL THEN
        RETURN;
    END IF;
    SELECT i.* INTO v_invite FROM public.user_invites AS i
    WHERE i.token_hash = p_token_hash
      AND (SELECT count(*) FROM public.user_invites AS d WHERE d.token_hash = p_token_hash) = 1;
    IF NOT FOUND OR v_invite.email <> lower(btrim(p_verified_email))
       OR v_invite.kind NOT IN ('member', 'prehire') THEN
        RETURN;
    END IF;

    PERFORM set_config('app.tenant_id', v_invite.tenant_id::text, true);
    -- Lock and re-check under the tenant context.
    SELECT i.* INTO v_invite FROM public.user_invites AS i
    WHERE i.id = v_invite.id AND i.tenant_id = v_invite.tenant_id FOR UPDATE;
    IF NOT FOUND OR v_invite.accepted_at IS NOT NULL OR v_invite.revoked_at IS NOT NULL
       OR v_invite.expires_at <= v_now
       OR NOT EXISTS (SELECT 1 FROM public.tenants AS t WHERE t.id = v_invite.tenant_id AND t.status = 'active')
       OR EXISTS (SELECT 1 FROM unnest(v_invite.role_codes) AS c(code)
                  WHERE NOT EXISTS (SELECT 1 FROM public.roles AS r
                                    WHERE r.tenant_id = v_invite.tenant_id AND r.code = c.code)) THEN
        PERFORM set_config('app.tenant_id', coalesce(v_previous_tenant, ''), true);
        RETURN;
    END IF;
    IF v_invite.kind = 'prehire' THEN
        -- The space waits for its person: OPEN, nobody linked yet (locked until the end of the transaction).
        PERFORM 1 FROM public.prehire_spaces AS s
        WHERE s.tenant_id = v_invite.tenant_id AND s.id = v_invite.prehire_space_id
          AND s.status = 'OPEN' AND s.membership_id IS NULL
        FOR UPDATE;
        IF NOT FOUND THEN
            PERFORM set_config('app.tenant_id', coalesce(v_previous_tenant, ''), true);
            RETURN;
        END IF;
    END IF;

    -- Named columns only: app_definer has no SELECT on users.password_hash (0011).
    SELECT u.id, u.status, u.email INTO v_user_id, v_status, v_email FROM public.users AS u
    WHERE u.kc_issuer = p_issuer AND u.kc_subject = p_subject FOR UPDATE;
    IF FOUND THEN
        IF v_status <> 'active' OR v_email <> v_invite.email THEN
            PERFORM set_config('app.tenant_id', coalesce(v_previous_tenant, ''), true);
            RETURN;
        END IF;
    ELSE
        -- Never link by e-mail (D4.1): an existing row with this e-mail, linked or not, refuses.
        PERFORM 1 FROM public.users AS u WHERE u.email = v_invite.email;
        IF FOUND THEN
            PERFORM set_config('app.tenant_id', coalesce(v_previous_tenant, ''), true);
            RETURN;
        END IF;
        BEGIN
            INSERT INTO public.users AS u (email, kc_issuer, kc_subject)
            VALUES (v_invite.email, p_issuer, p_subject)
            RETURNING u.id INTO v_user_id;
        EXCEPTION WHEN unique_violation THEN
            -- A parallel accept for the same e-mail or the same (issuer, sub) won the race.
            PERFORM set_config('app.tenant_id', coalesce(v_previous_tenant, ''), true);
            RETURN;
        END;
    END IF;

    IF EXISTS (SELECT 1 FROM public.user_memberships AS m
               WHERE m.tenant_id = v_invite.tenant_id AND m.user_id = v_user_id) THEN
        PERFORM set_config('app.tenant_id', coalesce(v_previous_tenant, ''), true);
        RETURN;
    END IF;
    INSERT INTO public.user_memberships AS m (tenant_id, user_id, status, kind)
    VALUES (v_invite.tenant_id, v_user_id, 'active', v_invite.kind)
    RETURNING m.id INTO v_membership;
    IF v_invite.kind = 'member' THEN
        INSERT INTO public.membership_roles (tenant_id, membership_id, role_code, role_id)
        SELECT v_invite.tenant_id, v_membership, r.code, r.id
        FROM public.roles AS r
        WHERE r.tenant_id = v_invite.tenant_id AND r.code = ANY (v_invite.role_codes);
    ELSE
        UPDATE public.prehire_spaces AS s SET membership_id = v_membership
        WHERE s.tenant_id = v_invite.tenant_id AND s.id = v_invite.prehire_space_id;
    END IF;
    UPDATE public.user_invites AS i SET accepted_at = v_now
    WHERE i.id = v_invite.id AND i.tenant_id = v_invite.tenant_id;
    PERFORM set_config('app.tenant_id', coalesce(v_previous_tenant, ''), true);
    RETURN QUERY SELECT v_user_id, v_invite.tenant_id, v_membership;
END
$fn$;

RESET ROLE;
REVOKE CREATE ON SCHEMA public FROM app_definer;
