-- T-0113 · Request & approval engine (spec approvals-engine.md v1.0 + design delta
-- ai-workspace/specs/approvals-engine-design-delta.md). A PostgreSQL state machine; timers and
-- effects go through the jobs crate (0005 + 0013). All tables are tenant-owned (RLS, FORCE RLS).
--
--   approval_request_types  what can be requested (built-in per module, or company-defined)
--   approval_chains         per type: priority + safe condition (jsonb AST, parsed by the crate) + steps
--                           (jsonb array, validated by the crate). Editing bumps `version`.
--   approval_requests       one request; `steps` = the chain's steps COPIED at submit (snapshot), the
--                           current step's assignee + activation counter; status moves only along
--                           the state machine (trigger)
--   approval_history        append-only timeline (INSERT + SELECT only: no UPDATE / DELETE grant)
--   approval_delegations    member X lets member Y decide for him between two civil dates
--
-- Runtime grants are the same for app_user and app_worker (the worker runs timeouts and, later,
-- mirrored requests). Rules the schema cannot see (no self-delegation, who may decide) live in
-- the crate.
--
-- No personal data in `facts`, `steps` or `condition` (codes, ids, integers only — the crate checks).
-- `comment` is free text typed by a user: it stays under RLS and is never logged or published.
-- `subject_ref` is the person the request is about; it has no FK until the people module exists
-- (that module adds it). Memberships are the actors (user_memberships.id).

-- Request types -----------------------------------------------------------------------------------

CREATE TABLE approval_request_types (
    id           uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id    uuid        NOT NULL REFERENCES tenants (id),
    code         text        NOT NULL CHECK (code ~ '^[a-z][a-z0-9_.]{0,62}$'),
    name_ar      text        NOT NULL CHECK (char_length(name_ar) BETWEEN 1 AND 200),
    name_en      text        NOT NULL CHECK (char_length(name_en) BETWEEN 1 AND 200),
    -- The owning module of a built-in type (`leave`, `loans` …); NULL = company-defined.
    module       text        CHECK (module ~ '^[a-z][a-z0-9_]{0,62}$'),
    enabled      boolean     NOT NULL DEFAULT true,
    submit_mode  text        NOT NULL DEFAULT 'BOTH' CHECK (submit_mode IN ('SELF', 'ON_BEHALF', 'BOTH')),
    created_at   timestamptz NOT NULL DEFAULT now(),
    updated_at   timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, code)
);
ALTER TABLE approval_request_types ENABLE ROW LEVEL SECURITY;
ALTER TABLE approval_request_types FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON approval_request_types
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
CREATE TRIGGER approval_request_types_set_updated_at BEFORE UPDATE ON approval_request_types
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE approval_request_types IS
    'Tenant-owned. Request types of the approval engine (T-0113). No delete: disable.';

GRANT SELECT ON approval_request_types TO app_user, app_worker;
GRANT INSERT (tenant_id, code, name_ar, name_en, module, enabled, submit_mode)
    ON approval_request_types TO app_user, app_worker;
GRANT UPDATE (name_ar, name_en, enabled, submit_mode) ON approval_request_types TO app_user, app_worker;

-- Chains --------------------------------------------------------------------------------------------

CREATE TABLE approval_chains (
    id               uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id        uuid        NOT NULL REFERENCES tenants (id),
    request_type_id  uuid        NOT NULL,
    name             text        NOT NULL CHECK (char_length(name) BETWEEN 1 AND 200),
    -- Higher wins; unique among the ACTIVE chains of a type (index below), so no tie exists.
    priority         integer     NOT NULL CHECK (priority BETWEEN 0 AND 10000),
    -- NULL = matches everything (the fallback chain).
    condition        jsonb       CHECK (condition IS NULL OR jsonb_typeof(condition) = 'object'),
    steps            jsonb       NOT NULL CHECK (jsonb_typeof(steps) = 'array'
                                                 AND jsonb_array_length(steps) BETWEEN 1 AND 20),
    active           boolean     NOT NULL DEFAULT true,
    version          integer     NOT NULL DEFAULT 1 CHECK (version >= 1),
    created_at       timestamptz NOT NULL DEFAULT now(),
    updated_at       timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT approval_chains_request_type_fk FOREIGN KEY (tenant_id, request_type_id)
        REFERENCES approval_request_types (tenant_id, id)
);
CREATE UNIQUE INDEX approval_chains_active_priority ON approval_chains (tenant_id, request_type_id, priority)
    WHERE active;
ALTER TABLE approval_chains ENABLE ROW LEVEL SECURITY;
ALTER TABLE approval_chains FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON approval_chains
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
CREATE TRIGGER approval_chains_set_updated_at BEFORE UPDATE ON approval_chains
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE approval_chains IS
    'Tenant-owned. Approval chains: priority, condition AST, steps (T-0113). Running requests use their own snapshot.';

GRANT SELECT ON approval_chains TO app_user, app_worker;
GRANT INSERT (tenant_id, request_type_id, name, priority, condition, steps, active)
    ON approval_chains TO app_user, app_worker;
GRANT UPDATE (name, priority, condition, steps, active, version) ON approval_chains TO app_user, app_worker;

-- Requests ------------------------------------------------------------------------------------------

CREATE TABLE approval_requests (
    id                       uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                uuid        NOT NULL REFERENCES tenants (id),
    request_type_id          uuid        NOT NULL,
    requester_membership_id  uuid        NOT NULL,
    -- The person the request is about (FK added by the people module).
    subject_ref              uuid        NOT NULL,
    -- The subject's own membership when he has one (self-approval check); derived, no FK.
    subject_membership_id    uuid,
    -- The owning module's record (e.g. the leave request); NULL for company-defined types.
    entity_ref               uuid,
    facts                    jsonb       NOT NULL DEFAULT '{}'::jsonb CHECK (jsonb_typeof(facts) = 'object'),
    status                   text        NOT NULL DEFAULT 'IN_APPROVAL'
                                         CHECK (status IN ('IN_APPROVAL', 'APPROVED', 'REJECTED', 'RETURNED', 'CANCELLED')),
    round                    integer     NOT NULL DEFAULT 1 CHECK (round BETWEEN 1 AND 1000),
    chain_id                 uuid        NOT NULL,
    chain_version            integer     NOT NULL CHECK (chain_version >= 1),
    -- Snapshot of the chain's steps at submit (this round).
    steps                    jsonb       NOT NULL CHECK (jsonb_typeof(steps) = 'array'),
    -- The ACTIVE step (1-based) while IN_APPROVAL; NULL otherwise.
    current_step             integer     CHECK (current_step BETWEEN 1 AND 20),
    assignee_membership_id   uuid,
    assignee_role_code       text        CHECK (assignee_role_code ~ '^[a-z][a-z0-9_.]{0,62}$'),
    -- +1 on every (re)assignment: a timeout job fires only for the activation it was made for.
    activation               integer     NOT NULL DEFAULT 1 CHECK (activation >= 1),
    step_due_at              timestamptz CHECK (isfinite(step_due_at)),
    submitted_at             timestamptz NOT NULL DEFAULT now(),
    decided_at               timestamptz,
    created_at               timestamptz NOT NULL DEFAULT now(),
    updated_at               timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT approval_requests_request_type_fk FOREIGN KEY (tenant_id, request_type_id)
        REFERENCES approval_request_types (tenant_id, id),
    CONSTRAINT approval_requests_requester_fk FOREIGN KEY (tenant_id, requester_membership_id)
        REFERENCES user_memberships (tenant_id, id),
    CONSTRAINT approval_requests_current_step CHECK ((status = 'IN_APPROVAL') = (current_step IS NOT NULL)),
    CONSTRAINT approval_requests_one_assignee CHECK (
        current_step IS NULL OR ((assignee_membership_id IS NULL) <> (assignee_role_code IS NULL)))
);
CREATE INDEX approval_requests_requester ON approval_requests (tenant_id, requester_membership_id, created_at DESC);
CREATE INDEX approval_requests_inbox_member ON approval_requests (tenant_id, assignee_membership_id)
    WHERE status = 'IN_APPROVAL';
CREATE INDEX approval_requests_inbox_role ON approval_requests (tenant_id, assignee_role_code)
    WHERE status = 'IN_APPROVAL';
ALTER TABLE approval_requests ENABLE ROW LEVEL SECURITY;
ALTER TABLE approval_requests FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON approval_requests
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
CREATE TRIGGER approval_requests_set_updated_at BEFORE UPDATE ON approval_requests
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE approval_requests IS
    'Tenant-owned. Approval requests: state machine + steps snapshot + current assignee (T-0113).';

-- The state machine (design delta D8): a terminal request never changes status again.
CREATE FUNCTION approval_requests_check_status() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF NEW.status IS DISTINCT FROM OLD.status AND NOT (
           (OLD.status = 'IN_APPROVAL' AND NEW.status IN ('APPROVED', 'REJECTED', 'RETURNED', 'CANCELLED'))
        OR (OLD.status = 'RETURNED' AND NEW.status IN ('IN_APPROVAL', 'CANCELLED'))) THEN
        RAISE EXCEPTION 'approval request status cannot move from % to %', OLD.status, NEW.status
            USING ERRCODE = '23514';
    END IF;
    IF NEW.request_type_id IS DISTINCT FROM OLD.request_type_id
       OR NEW.requester_membership_id IS DISTINCT FROM OLD.requester_membership_id
       OR NEW.subject_ref IS DISTINCT FROM OLD.subject_ref
       OR NEW.round < OLD.round THEN
        RAISE EXCEPTION 'approval request identity cannot change' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION approval_requests_check_status() FROM PUBLIC;
CREATE TRIGGER approval_requests_check_status BEFORE UPDATE ON approval_requests
    FOR EACH ROW EXECUTE FUNCTION approval_requests_check_status();

GRANT SELECT ON approval_requests TO app_user, app_worker;
GRANT INSERT (tenant_id, request_type_id, requester_membership_id, subject_ref, subject_membership_id,
              entity_ref, facts, chain_id, chain_version, steps, current_step, assignee_membership_id,
              assignee_role_code, step_due_at)
    ON approval_requests TO app_user, app_worker;
GRANT UPDATE (facts, status, round, chain_id, chain_version, steps, current_step, assignee_membership_id,
              assignee_role_code, activation, step_due_at, submitted_at, decided_at)
    ON approval_requests TO app_user, app_worker;

-- History (append-only) -----------------------------------------------------------------------------

CREATE TABLE approval_history (
    id                          uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                   uuid        NOT NULL REFERENCES tenants (id),
    request_id                  uuid        NOT NULL,
    round                       integer     NOT NULL CHECK (round BETWEEN 1 AND 1000),
    step                        integer     CHECK (step BETWEEN 1 AND 20),
    event                       text        NOT NULL CHECK (event IN ('SUBMIT', 'RESUBMIT', 'APPROVE', 'REJECT',
                                            'RETURN', 'DELEGATE', 'SKIP', 'ESCALATE', 'CANCEL')),
    -- NULL = the system (a timeout job).
    actor_membership_id         uuid,
    -- Set when a delegate decided for the assignee.
    on_behalf_of_membership_id  uuid,
    -- New assignee after ESCALATE / DELEGATE (one of the two).
    to_membership_id            uuid,
    to_role_code                text        CHECK (to_role_code ~ '^[a-z][a-z0-9_.]{0,62}$'),
    reason                      text        CHECK (reason ~ '^[a-z][a-z0-9_]{0,62}$'),
    comment                     text        CHECK (char_length(comment) <= 2000),
    -- clock_timestamp(): rows written in one transaction keep their order.
    occurred_at                 timestamptz NOT NULL DEFAULT clock_timestamp(),
    UNIQUE (tenant_id, id),
    CONSTRAINT approval_history_request_fk FOREIGN KEY (tenant_id, request_id)
        REFERENCES approval_requests (tenant_id, id),
    CONSTRAINT approval_history_actor_fk FOREIGN KEY (tenant_id, actor_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
CREATE INDEX approval_history_request ON approval_history (tenant_id, request_id, occurred_at);
CREATE INDEX approval_history_actor ON approval_history (tenant_id, actor_membership_id, occurred_at DESC)
    WHERE actor_membership_id IS NOT NULL;
ALTER TABLE approval_history ENABLE ROW LEVEL SECURITY;
ALTER TABLE approval_history FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON approval_history
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
COMMENT ON TABLE approval_history IS
    'Tenant-owned. Append-only timeline of approval requests (T-0113): INSERT + SELECT only.';

GRANT SELECT ON approval_history TO app_user, app_worker;
GRANT INSERT (tenant_id, request_id, round, step, event, actor_membership_id, on_behalf_of_membership_id,
              to_membership_id, to_role_code, reason, comment)
    ON approval_history TO app_user, app_worker;

-- Delegations ---------------------------------------------------------------------------------------

CREATE TABLE approval_delegations (
    id                        uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                 uuid        NOT NULL REFERENCES tenants (id),
    from_membership_id        uuid        NOT NULL,
    to_membership_id          uuid        NOT NULL,
    -- NULL = every request type.
    request_type_id           uuid,
    -- Civil dates in Saudi time, both inclusive.
    starts_on                 date        NOT NULL,
    ends_on                   date        NOT NULL,
    revoked_at                timestamptz,
    created_by_membership_id  uuid        NOT NULL,
    created_at                timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CHECK (ends_on >= starts_on AND ends_on - starts_on <= 366),
    CONSTRAINT approval_delegations_from_fk FOREIGN KEY (tenant_id, from_membership_id)
        REFERENCES user_memberships (tenant_id, id),
    CONSTRAINT approval_delegations_to_fk FOREIGN KEY (tenant_id, to_membership_id)
        REFERENCES user_memberships (tenant_id, id),
    CONSTRAINT approval_delegations_request_type_fk FOREIGN KEY (tenant_id, request_type_id)
        REFERENCES approval_request_types (tenant_id, id)
);
CREATE INDEX approval_delegations_from ON approval_delegations (tenant_id, from_membership_id)
    WHERE revoked_at IS NULL;
CREATE INDEX approval_delegations_to ON approval_delegations (tenant_id, to_membership_id)
    WHERE revoked_at IS NULL;
ALTER TABLE approval_delegations ENABLE ROW LEVEL SECURITY;
ALTER TABLE approval_delegations FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON approval_delegations
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
COMMENT ON TABLE approval_delegations IS
    'Tenant-owned. Approval delegations with a civil-date window (T-0113). No delete: revoke.';

GRANT SELECT ON approval_delegations TO app_user, app_worker;
GRANT INSERT (tenant_id, from_membership_id, to_membership_id, request_type_id, starts_on, ends_on,
              created_by_membership_id)
    ON approval_delegations TO app_user, app_worker;
GRANT UPDATE (revoked_at) ON approval_delegations TO app_user, app_worker;

-- Permission catalog (codes declared by the approvals crate) --------------------------------------

INSERT INTO permissions (code, module, description) VALUES
    ('approvals.type.read', 'approvals', 'Use approvals: request types, own requests, inbox and delegations'),
    ('approvals.type.manage', 'approvals', 'Create and edit request types and approval chains'),
    ('approvals.request.submit', 'approvals', 'Submit a request for oneself'),
    ('approvals.request.submit_on_behalf', 'approvals', 'Submit a request for another person'),
    ('approvals.request.read', 'approvals', 'View requests and approval history of people in scope'),
    ('approvals.request.cancel_any', 'approvals', 'Cancel another person''s request'),
    ('approvals.delegation.manage_own', 'approvals', 'Delegate one''s own approvals'),
    ('approvals.delegation.manage', 'approvals', 'Create and revoke approval delegations for anyone')
ON CONFLICT (code) DO NOTHING;
