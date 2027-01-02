-- 0179 — T-0209 / T-0236: the company keeps its own list of tasks, and an approval path carries the tasks it opens after approval.
--
-- (1) company_tasks (new)         one named task of the company: its module, its name, who does it (one person or one role), in how
--                                 many days, and whether it is on. Configuration of each company, no fixed list: the ready tasks are
--                                 rows too (`seed_code`, inserted by the tasks crate on first use) that the company changes, switches
--                                 off or removes. A removed task keeps its row (`removed_at`): a ready one does not come back.
-- (2) task_rules + chain_id       the rule that opens the tasks of one approval path: at most one per path, event
--                                 REQUEST_CHAIN_APPROVED, `lines` = `[]` (its tasks are in (3)). It is run by the same engine as every
--                                 rule, with the same run log and the same copy of the plan per run. It goes with its path, which is
--                                 deleted only with a draft type that was never published (trigger of 0034), so no run names it.
-- (3) approval_chain_tasks (new)  which company tasks the rule of a path opens, in order.
--
-- Works with the release before it: that release never asks for the event REQUEST_CHAIN_APPROVED, so its worker opens nothing from
-- such a rule; its list of rules shows it without lines. Every existing rule keeps `chain_id` NULL and the length of `lines` it had to
-- have. Tasks of a path open only once the worker runs this release.
--
-- No row is written. Names and details are company configuration, never logged. No new permission: `tasks.rule.manage`. The worker
-- reads the three tables (it runs the engine) and gets the column rights of the api, as in 0035 and 0113.
--
-- DEPLOY: (2) reads task_rules whole twice (two CHECKs) under a short exclusive lock; the table holds a handful of rows per company.
--
-- Written by claude-backend (card T-0209; 0179 given by claude-orch: 0163 to 0178 belong to open branches, so the gapless test stays
-- red until they merge), claude-db sign-off pending.

-- (1) ---------------------------------------------------------------------------------------------------------------

CREATE TABLE company_tasks (
    id                        uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                 uuid        NOT NULL REFERENCES tenants (id),
    -- Set on the ready tasks only.
    seed_code                 text        CONSTRAINT company_tasks_seed_code CHECK (seed_code ~ '^[a-z][a-z0-9_]{0,62}$'),
    -- The group it is listed under (codes of the tasks crate).
    module                    text        NOT NULL CONSTRAINT company_tasks_module CHECK (module ~ '^[A-Z][A-Z0-9_]{0,40}$'),
    -- Also the title of the tasks it opens, so as long as a title may be.
    name_ar                   text        NOT NULL CONSTRAINT company_tasks_name_ar
                                          CHECK (char_length(name_ar) >= 3 AND char_length(name_ar) <= 200),
    name_en                   text        NOT NULL CONSTRAINT company_tasks_name_en
                                          CHECK (char_length(name_en) >= 3 AND char_length(name_en) <= 200),
    details                   text        CONSTRAINT company_tasks_details
                                          CHECK (char_length(details) >= 1 AND char_length(details) <= 4000),
    due_days                  integer     NOT NULL CONSTRAINT company_tasks_due_days CHECK (due_days >= 0 AND due_days <= 365),
    assignee_kind             text        NOT NULL CONSTRAINT company_tasks_assignee_kind CHECK (assignee_kind IN ('PERSON', 'ROLE')),
    assignee_membership_id    uuid,
    assignee_role_id          uuid,
    -- Off: it stays on its paths and opens nothing.
    active                    boolean     NOT NULL DEFAULT true,
    removed_at                timestamptz,
    created_by_membership_id  uuid,
    version                   integer     NOT NULL DEFAULT 1 CONSTRAINT company_tasks_version CHECK (version >= 1),
    created_at                timestamptz NOT NULL DEFAULT now(),
    updated_at                timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT company_tasks_seed_once UNIQUE (tenant_id, seed_code),
    -- PERSON without a person = nobody does it yet: it opens for the stand-in role (the HR admins).
    CONSTRAINT company_tasks_person CHECK (assignee_kind = 'PERSON' OR assignee_membership_id IS NULL),
    CONSTRAINT company_tasks_role CHECK ((assignee_kind = 'ROLE') = (assignee_role_id IS NOT NULL)),
    CONSTRAINT company_tasks_removed_is_off CHECK (removed_at IS NULL OR NOT active),
    CONSTRAINT company_tasks_assignee_membership_fk FOREIGN KEY (tenant_id, assignee_membership_id)
        REFERENCES user_memberships (tenant_id, id),
    CONSTRAINT company_tasks_assignee_role_fk FOREIGN KEY (tenant_id, assignee_role_id)
        REFERENCES roles (tenant_id, id),
    CONSTRAINT company_tasks_created_by_fk FOREIGN KEY (tenant_id, created_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
CREATE TRIGGER company_tasks_updated_at BEFORE UPDATE ON company_tasks
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE company_tasks IS
    'Tenant-owned. The named tasks of the company: module, name, at most one assignee (a person or a role), due days, on or off (T-0209).';

ALTER TABLE company_tasks ENABLE ROW LEVEL SECURITY;
ALTER TABLE company_tasks FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON company_tasks
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

GRANT SELECT ON company_tasks TO app_user, app_worker;
GRANT INSERT (tenant_id, seed_code, module, name_ar, name_en, details, due_days, assignee_kind, assignee_membership_id,
              assignee_role_id, created_by_membership_id)
    ON company_tasks TO app_user, app_worker;
GRANT UPDATE (module, name_ar, name_en, details, due_days, assignee_kind, assignee_membership_id, assignee_role_id, active,
              removed_at, version)
    ON company_tasks TO app_user, app_worker;

-- (2) ---------------------------------------------------------------------------------------------------------------

ALTER TABLE task_rules
    ADD COLUMN chain_id uuid,
    ADD CONSTRAINT task_rules_chain_event CHECK ((chain_id IS NOT NULL) = (event_code = 'REQUEST_CHAIN_APPROVED')),
    ADD CONSTRAINT task_rules_one_per_chain UNIQUE (tenant_id, chain_id),
    ADD CONSTRAINT task_rules_chain_fk FOREIGN KEY (tenant_id, chain_id)
        REFERENCES approval_chains (tenant_id, id) ON DELETE CASCADE;
-- As in 0035, and the rule of a path has no lines of its own.
ALTER TABLE task_rules DROP CONSTRAINT task_rules_lines_check;
ALTER TABLE task_rules ADD CONSTRAINT task_rules_lines_check
    CHECK (jsonb_typeof(lines) = 'array' AND jsonb_array_length(lines) <= 20 AND octet_length(lines::text) <= 65536
           AND ((jsonb_array_length(lines) >= 1) = (chain_id IS NULL)));
COMMENT ON COLUMN task_rules.chain_id IS
    'The approval path whose tasks this rule opens (T-0236), in approval_chain_tasks; NULL = a rule with its own lines. Never changes.';
GRANT INSERT (chain_id) ON task_rules TO app_user, app_worker;

-- (3) ---------------------------------------------------------------------------------------------------------------

CREATE TABLE approval_chain_tasks (
    id               uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id        uuid        NOT NULL REFERENCES tenants (id),
    -- The rule of the path (task_rules.chain_id).
    rule_id          uuid        NOT NULL,
    company_task_id  uuid        NOT NULL,
    position         integer     NOT NULL CONSTRAINT approval_chain_tasks_position CHECK (position >= 0 AND position <= 19),
    created_at       timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT approval_chain_tasks_place UNIQUE (tenant_id, rule_id, position),
    CONSTRAINT approval_chain_tasks_once UNIQUE (tenant_id, rule_id, company_task_id),
    CONSTRAINT approval_chain_tasks_rule_fk FOREIGN KEY (tenant_id, rule_id)
        REFERENCES task_rules (tenant_id, id) ON DELETE CASCADE,
    CONSTRAINT approval_chain_tasks_task_fk FOREIGN KEY (tenant_id, company_task_id)
        REFERENCES company_tasks (tenant_id, id)
);
-- Where a task is used.
CREATE INDEX approval_chain_tasks_task ON approval_chain_tasks (tenant_id, company_task_id);
COMMENT ON TABLE approval_chain_tasks IS
    'Tenant-owned. The company tasks an approval path opens after the approval, in order (T-0236).';

ALTER TABLE approval_chain_tasks ENABLE ROW LEVEL SECURITY;
ALTER TABLE approval_chain_tasks FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON approval_chain_tasks
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

GRANT SELECT, DELETE ON approval_chain_tasks TO app_user, app_worker;
GRANT INSERT (tenant_id, rule_id, company_task_id, position) ON approval_chain_tasks TO app_user, app_worker;
