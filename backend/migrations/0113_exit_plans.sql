-- 0113 — T-0258 slice 1 (server): the company keeps several exit plans.
--
-- exit_plans   one exit plan of the company. Its name, its ordered task lines and its escalation are the row of
--              `task_rules` it points at (`rule_id`, event EOS_CASE_OPENED): a plan is run by the same engine as
--              every automatic rule, with the same run log and the same frozen copy of the lines per run, so a plan
--              edit never changes the tasks of a case that is already open. This table adds what only a plan has:
--              who it applies to (`audience`: the shared audience shape of the approvals module — legal entities,
--              org units, roles, employee groups, named people in and out; ids and codes only, `{}` = everyone),
--              its state (DRAFT / PUBLISHED / ARCHIVED; a plan is archived, never deleted, because runs and tasks
--              name its rule) and whether it is the company's default (used when no published plan fits the leaver;
--              at most one, always a PUBLISHED one). `version` +1 on every change; a change names the version the
--              person saw.
--
-- Which plan a leaver gets is decided by the tasks crate when his exit case is confirmed (most specific published
-- plan that fits, else the default, else none). Nothing is seeded: a company that keeps no plan gets no tasks, as
-- before.
--
-- Works with the code of the release before it: one new table, no row is written, nothing else changes. Plan names
-- and lines are company configuration, not personal data; the audience may name employees by id only. No new
-- permission: `tasks.rule.manage` («automatic task rules and plans») reads and changes plans. The worker reads plans
-- (it runs the engine) and gets the same column rights as the api (the isolation probes run as both).
--
-- Written by claude-backend (card T-0258 S1; number 0113 given by claude-orch: 0110-0112 are open PRs, the gapless
-- test stays red until they merge); sign-off of claude-db pending.

CREATE TABLE exit_plans (
    id                        uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                 uuid        NOT NULL REFERENCES tenants (id),
    -- The task rule that holds the plan's name, lines and escalation (one plan per rule).
    rule_id                   uuid        NOT NULL,
    -- Who the plan applies to (shape checked by the tasks crate); '{}' = everyone.
    audience                  jsonb       NOT NULL DEFAULT '{}'::jsonb
                                          CHECK (jsonb_typeof(audience) = 'object'
                                                 AND octet_length(audience::text) <= 32768),
    status                    text        NOT NULL DEFAULT 'DRAFT'
                                          CHECK (status IN ('DRAFT', 'PUBLISHED', 'ARCHIVED')),
    is_default                boolean     NOT NULL DEFAULT false,
    -- When it was last published; kept when it goes back to DRAFT or is archived.
    published_at              timestamptz,
    created_by_membership_id  uuid,
    version                   integer     NOT NULL DEFAULT 1 CHECK (version >= 1),
    created_at                timestamptz NOT NULL DEFAULT now(),
    updated_at                timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT exit_plans_rule_once UNIQUE (tenant_id, rule_id),
    CONSTRAINT exit_plans_default_is_published CHECK (NOT is_default OR status = 'PUBLISHED'),
    CONSTRAINT exit_plans_published_has_time CHECK (status <> 'PUBLISHED' OR published_at IS NOT NULL),
    CONSTRAINT exit_plans_rule_fk FOREIGN KEY (tenant_id, rule_id)
        REFERENCES task_rules (tenant_id, id),
    CONSTRAINT exit_plans_created_by_fk FOREIGN KEY (tenant_id, created_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
-- At most one default plan per company.
CREATE UNIQUE INDEX exit_plans_one_default ON exit_plans (tenant_id) WHERE is_default;
CREATE INDEX exit_plans_created_by ON exit_plans (tenant_id, created_by_membership_id)
    WHERE created_by_membership_id IS NOT NULL;
CREATE TRIGGER exit_plans_updated_at BEFORE UPDATE ON exit_plans
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE exit_plans IS
    'Tenant-owned. An exit plan: who it applies to, its state and the default flag; its lines are the task rule it names (T-0258).';
COMMENT ON COLUMN exit_plans.audience IS
    'Who the plan applies to: ids and codes only (legal entities, org units, roles, groups, named employees); {} = everyone (T-0258).';

ALTER TABLE exit_plans ENABLE ROW LEVEL SECURITY;
ALTER TABLE exit_plans FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON exit_plans
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

GRANT SELECT ON exit_plans TO app_user, app_worker;
GRANT INSERT (tenant_id, rule_id, audience, status, is_default, published_at, created_by_membership_id)
    ON exit_plans TO app_user, app_worker;
GRANT UPDATE (audience, status, is_default, published_at, version) ON exit_plans TO app_user, app_worker;
