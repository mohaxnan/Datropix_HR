-- 0035 — T-0148 parts A1 + A2: the tasks module (UX spec 11).
--
-- (1) task_templates   reusable task shapes (title pattern, checklist, default assignee, due offset); archived,
--                      never deleted. Seeded per company on first use (`seed_code`), editable.
-- (2) task_rules       automatic tasks: an event code (catalog in the tasks crate) + a condition + one or more task
--                      lines (a plan) + escalation. Seeded per company on first use; `seed_code` marks a seeded rule.
-- (3) task_series      a repeating manual task: the repeat rule, the next due date, how many were created, stop.
-- (4) task_counters    the per-company, per-year counter behind the task number `TSK-YYYY-NNNNNN`.
-- (5) tasks            one task. Four people kept apart (spec 11 Rule S): the subject employee, the requester, the
--                      creator (NULL = the system, then `rule_id` names the rule) and the assignee (a person, or a
--                      role pool `pool_role_id` while `assignee_membership_id` IS NULL). `proof_mode` RECORD = the
--                      task closes only when the linked record reaches `proof_state` (Rule P).
-- (6) task_checklist_items, task_comments, task_events (timeline, append-only).
--
-- Free text (task details, comments, waiting / cancel / reopen / unproven reasons) stays under RLS, is never logged,
-- never enters a notification, an audit value or an export. Every table is tenant-owned: tenant_id NOT NULL + FK,
-- UNIQUE (tenant_id, id), composite FKs, ENABLE + FORCE RLS, policy tenant_isolation, column grants. Nothing here
-- is deleted by the runtime roles except a checklist item (a manual edit of the list).
--
-- No data is written by this migration (a plain UPDATE / INSERT here would touch zero rows of a FORCE RLS table
-- anyway): seeded templates and rules are inserted per company by the tasks crate on first use.
--
-- Written by claude-backend (card T-0148, 0035 reserved by claude-orch), claude-db sign-off. Additive.

-- task_templates --------------------------------------------------------------------------------

CREATE TABLE task_templates (
    id                        uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                 uuid        NOT NULL REFERENCES tenants (id),
    -- Set on the seeded templates only (one per code and company); NULL for templates HR adds.
    seed_code                 text        CHECK (seed_code ~ '^[a-z][a-z0-9_]{0,62}$'),
    name_ar                   text        NOT NULL CHECK (char_length(name_ar) BETWEEN 1 AND 200),
    name_en                   text        NOT NULL CHECK (char_length(name_en) BETWEEN 1 AND 200),
    -- Placeholders from a fixed list: {employee}, {record_number}, {date}.
    title_pattern             text        NOT NULL CHECK (char_length(title_pattern) BETWEEN 3 AND 200),
    details                   text        CHECK (char_length(details) BETWEEN 1 AND 4000),
    priority                  text        NOT NULL DEFAULT 'NORMAL' CHECK (priority IN ('LOW', 'NORMAL', 'HIGH', 'URGENT')),
    due_offset_days           integer     CHECK (due_offset_days BETWEEN 0 AND 365),
    assignee_kind             text        CHECK (assignee_kind IN ('PERSON', 'ROLE', 'SUBJECT_MANAGER', 'SUBJECT', 'LAST_APPROVER')),
    assignee_membership_id    uuid,
    assignee_role_id          uuid,
    -- An ordered list of 1–200 character strings, at most 50.
    checklist                 jsonb       NOT NULL DEFAULT '[]'::jsonb
                                          CHECK (jsonb_typeof(checklist) = 'array' AND jsonb_array_length(checklist) <= 50),
    archived_at               timestamptz,
    created_by_membership_id  uuid,
    version                   integer     NOT NULL DEFAULT 1 CHECK (version >= 1),
    created_at                timestamptz NOT NULL DEFAULT now(),
    updated_at                timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, seed_code),
    CHECK ((assignee_kind = 'PERSON') = (assignee_membership_id IS NOT NULL)),
    CHECK ((assignee_kind = 'ROLE') = (assignee_role_id IS NOT NULL)),
    CONSTRAINT task_templates_assignee_membership_fk FOREIGN KEY (tenant_id, assignee_membership_id)
        REFERENCES user_memberships (tenant_id, id),
    CONSTRAINT task_templates_assignee_role_fk FOREIGN KEY (tenant_id, assignee_role_id)
        REFERENCES roles (tenant_id, id),
    CONSTRAINT task_templates_created_by_fk FOREIGN KEY (tenant_id, created_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
CREATE TRIGGER task_templates_updated_at BEFORE UPDATE ON task_templates
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE task_templates IS
    'Tenant-owned. Reusable task templates (title pattern, checklist, default assignee, due offset); archived, never deleted (T-0148).';

-- task_rules ------------------------------------------------------------------------------------

CREATE TABLE task_rules (
    id                  uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id           uuid        NOT NULL REFERENCES tenants (id),
    seed_code           text        CHECK (seed_code ~ '^[a-z][a-z0-9_]{0,62}$'),
    -- The catalog event code (tasks crate): LOAN_APPROVED, LETTER_APPROVED, REQUEST_APPROVED …
    event_code          text        NOT NULL CHECK (event_code ~ '^[A-Z][A-Z0-9_]{0,62}$'),
    name_ar             text        NOT NULL CHECK (char_length(name_ar) BETWEEN 1 AND 200),
    name_en             text        NOT NULL CHECK (char_length(name_en) BETWEEN 1 AND 200),
    -- Legal entities / org units / request type codes / minimum amount (shape checked by the tasks crate).
    condition           jsonb       CHECK (condition IS NULL
                                           OR (jsonb_typeof(condition) = 'object' AND octet_length(condition::text) <= 8192)),
    -- The task lines (1–20): template or inline title, assignee, due, checklist (shape checked by the tasks crate).
    lines               jsonb       NOT NULL CHECK (jsonb_typeof(lines) = 'array'
                                                    AND jsonb_array_length(lines) BETWEEN 1 AND 20
                                                    AND octet_length(lines::text) <= 65536),
    escalation_role_id  uuid,
    escalation_days     integer     CHECK (escalation_days BETWEEN 1 AND 60),
    -- D5: may the assignee pass the task on / hand it back to the pool.
    reassign_allowed    boolean     NOT NULL DEFAULT true,
    enabled             boolean     NOT NULL DEFAULT true,
    created_by_membership_id uuid,
    version             integer     NOT NULL DEFAULT 1 CHECK (version >= 1),
    created_at          timestamptz NOT NULL DEFAULT now(),
    updated_at          timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, seed_code),
    CONSTRAINT task_rules_escalation_role_fk FOREIGN KEY (tenant_id, escalation_role_id)
        REFERENCES roles (tenant_id, id),
    CONSTRAINT task_rules_created_by_fk FOREIGN KEY (tenant_id, created_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
CREATE INDEX task_rules_event ON task_rules (tenant_id, event_code) WHERE enabled;
CREATE TRIGGER task_rules_updated_at BEFORE UPDATE ON task_rules
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE task_rules IS
    'Tenant-owned. Automatic task rules and plans: event code, condition, task lines, escalation (T-0148).';

-- task_series -----------------------------------------------------------------------------------

CREATE TABLE task_series (
    id                     uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id              uuid        NOT NULL REFERENCES tenants (id),
    creator_membership_id  uuid        NOT NULL,
    frequency              text        NOT NULL CHECK (frequency IN ('DAILY', 'WEEKLY', 'MONTHLY', 'YEARLY', 'EVERY_N_DAYS')),
    interval_days          integer     CHECK (interval_days BETWEEN 1 AND 365),
    -- ISO weekdays 1 (Monday) .. 7 (Sunday), WEEKLY only.
    weekdays               integer[]   NOT NULL DEFAULT '{}'::integer[]
                                       CHECK (weekdays <@ ARRAY[1, 2, 3, 4, 5, 6, 7] AND cardinality(weekdays) <= 7),
    month_day              integer     CHECK (month_day BETWEEN 1 AND 31),
    ends                   text        NOT NULL DEFAULT 'NEVER' CHECK (ends IN ('NEVER', 'AFTER_COUNT', 'ON_DATE')),
    ends_after             integer     CHECK (ends_after BETWEEN 1 AND 500),
    ends_on                date,
    -- Occurrences created so far (the first task included).
    occurrences            integer     NOT NULL DEFAULT 1 CHECK (occurrences >= 0),
    -- The due date of the next occurrence; NULL once the series ended.
    next_due_on            date,
    -- The occurrence is created this many days before its due date (setting tasks.repeat_lead_days, frozen).
    lead_days              integer     NOT NULL CHECK (lead_days BETWEEN 0 AND 30),
    stopped_at             timestamptz,
    created_at             timestamptz NOT NULL DEFAULT now(),
    updated_at             timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CHECK ((frequency = 'EVERY_N_DAYS') = (interval_days IS NOT NULL)),
    CHECK (frequency = 'WEEKLY' OR cardinality(weekdays) = 0),
    CHECK ((frequency = 'MONTHLY') = (month_day IS NOT NULL)),
    CHECK ((ends = 'AFTER_COUNT') = (ends_after IS NOT NULL)),
    CHECK ((ends = 'ON_DATE') = (ends_on IS NOT NULL)),
    CONSTRAINT task_series_creator_fk FOREIGN KEY (tenant_id, creator_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
CREATE INDEX task_series_due ON task_series (tenant_id, next_due_on) WHERE stopped_at IS NULL AND next_due_on IS NOT NULL;
CREATE TRIGGER task_series_updated_at BEFORE UPDATE ON task_series
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE task_series IS 'Tenant-owned. The repeat rule of a repeating manual task (T-0148).';

-- task_counters ---------------------------------------------------------------------------------

CREATE TABLE task_counters (
    id          uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id   uuid        NOT NULL REFERENCES tenants (id),
    year        integer     NOT NULL CHECK (year BETWEEN 2000 AND 9999),
    last_value  bigint      NOT NULL CHECK (last_value BETWEEN 1 AND 999999),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, year)
);
COMMENT ON TABLE task_counters IS 'Tenant-owned. The last task number handed out per company and year (TSK-YYYY-NNNNNN, T-0148).';

-- tasks -----------------------------------------------------------------------------------------

CREATE TABLE tasks (
    id                        uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                 uuid        NOT NULL REFERENCES tenants (id),
    number                    text        NOT NULL CHECK (number ~ '^TSK-[0-9]{4}-[0-9]{6}$'),
    title                     text        NOT NULL CHECK (char_length(title) BETWEEN 3 AND 200),
    -- The copy key of a seeded automatic title (`tasks.auto.loan_disburse`): the UI renders it in the viewer's language.
    title_key                 text        CHECK (title_key ~ '^[a-z][a-z0-9_.]{0,99}$'),
    -- Free text, under RLS, never logged / notified / exported.
    details                   text        CHECK (char_length(details) BETWEEN 1 AND 4000),
    source                    text        NOT NULL CHECK (source IN ('MANUAL', 'REQUEST', 'LEAVE', 'LOAN', 'CUSTODY', 'LETTER',
                                                                     'VIOLATION', 'PAYROLL', 'ONBOARDING', 'OFFBOARDING', 'DOCUMENT')),
    -- The linked record (any module's record; no FK: the tasks crate checks it through the owning module).
    record_type               text        CHECK (record_type IN ('REQUEST', 'LEAVE_REQUEST', 'LOAN', 'CUSTODY_ASSIGNMENT', 'LETTER',
                                                                 'VIOLATION', 'PAYROLL_RUN', 'EOS_SETTLEMENT', 'IDENTITY_DOCUMENT',
                                                                 'EMPLOYEE')),
    record_id                 uuid,
    -- What made an automatic task (the request / record id of the event): with rule_id + rule_line the idempotency key.
    source_ref                uuid,
    subject_employee_id       uuid,
    requester_membership_id   uuid,
    -- NULL = created by the system (rule_id is then set).
    creator_membership_id     uuid,
    rule_id                   uuid,
    rule_line                 integer     CHECK (rule_line BETWEEN 0 AND 19),
    template_id               uuid,
    series_id                 uuid,
    -- The person doing it; NULL while the task waits in the pool of `pool_role_id`.
    assignee_membership_id    uuid,
    pool_role_id              uuid,
    state                     text        NOT NULL DEFAULT 'OPEN'
                                          CHECK (state IN ('OPEN', 'IN_PROGRESS', 'WAITING', 'DONE', 'CANCELLED')),
    waiting_reason            text        CHECK (char_length(waiting_reason) BETWEEN 1 AND 300),
    priority                  text        NOT NULL DEFAULT 'NORMAL' CHECK (priority IN ('LOW', 'NORMAL', 'HIGH', 'URGENT')),
    due_on                    date,
    due_at                    timestamptz,
    proof_mode                text        NOT NULL CHECK (proof_mode IN ('RECORD', 'CHECKLIST', 'SELF')),
    -- RECORD mode: the state code of the linked record that proves the task done (LOAN DISBURSED, LETTER ISSUED …).
    proof_state               text        CHECK (proof_state ~ '^[A-Z][A-Z0-9_]{0,40}$'),
    -- How a closed task closed: DONE by PROVEN / CHECKLIST / SELF / UNPROVEN; CANCELLED by MANUAL / SOURCE_CANCELLED /
    -- WINDOW_ENDED.
    closed_as                 text        CHECK (closed_as IN ('PROVEN', 'CHECKLIST', 'SELF', 'UNPROVEN', 'MANUAL',
                                                               'SOURCE_CANCELLED', 'WINDOW_ENDED')),
    closed_at                 timestamptz,
    closed_by_membership_id   uuid,
    close_reason              text        CHECK (char_length(close_reason) BETWEEN 1 AND 500),
    reassign_allowed          boolean     NOT NULL DEFAULT true,
    escalation_role_id        uuid,
    escalation_days           integer     CHECK (escalation_days BETWEEN 1 AND 60),
    last_reminded_at          timestamptz,
    version                   integer     NOT NULL DEFAULT 1 CHECK (version >= 1),
    created_at                timestamptz NOT NULL DEFAULT now(),
    updated_at                timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, number),
    CHECK (assignee_membership_id IS NOT NULL OR pool_role_id IS NOT NULL),
    CHECK ((record_type IS NULL) = (record_id IS NULL)),
    CHECK ((proof_mode = 'RECORD') = (proof_state IS NOT NULL)),
    CHECK (proof_mode <> 'RECORD' OR record_id IS NOT NULL),
    CHECK ((state = 'WAITING') = (waiting_reason IS NOT NULL)),
    CHECK ((state IN ('DONE', 'CANCELLED')) = (closed_as IS NOT NULL)),
    CHECK ((state IN ('DONE', 'CANCELLED')) = (closed_at IS NOT NULL)),
    CHECK (state <> 'DONE' OR closed_as IN ('PROVEN', 'CHECKLIST', 'SELF', 'UNPROVEN')),
    CHECK (state <> 'CANCELLED' OR closed_as IN ('MANUAL', 'SOURCE_CANCELLED', 'WINDOW_ENDED')),
    -- Rule P: a RECORD task is DONE only by proof or by the audited override.
    CHECK (state <> 'DONE' OR proof_mode <> 'RECORD' OR closed_as IN ('PROVEN', 'UNPROVEN')),
    CHECK (closed_as IS DISTINCT FROM 'UNPROVEN' OR (proof_mode = 'RECORD' AND close_reason IS NOT NULL)),
    CHECK ((creator_membership_id IS NULL) = (rule_id IS NOT NULL)),
    CHECK ((rule_id IS NULL) = (rule_line IS NULL)),
    CHECK (rule_id IS NULL OR source_ref IS NOT NULL),
    CONSTRAINT tasks_subject_fk FOREIGN KEY (tenant_id, subject_employee_id) REFERENCES employees (tenant_id, id),
    CONSTRAINT tasks_requester_fk FOREIGN KEY (tenant_id, requester_membership_id) REFERENCES user_memberships (tenant_id, id),
    CONSTRAINT tasks_creator_fk FOREIGN KEY (tenant_id, creator_membership_id) REFERENCES user_memberships (tenant_id, id),
    CONSTRAINT tasks_rule_fk FOREIGN KEY (tenant_id, rule_id) REFERENCES task_rules (tenant_id, id),
    CONSTRAINT tasks_template_fk FOREIGN KEY (tenant_id, template_id) REFERENCES task_templates (tenant_id, id),
    CONSTRAINT tasks_series_fk FOREIGN KEY (tenant_id, series_id) REFERENCES task_series (tenant_id, id),
    CONSTRAINT tasks_assignee_fk FOREIGN KEY (tenant_id, assignee_membership_id) REFERENCES user_memberships (tenant_id, id),
    CONSTRAINT tasks_pool_role_fk FOREIGN KEY (tenant_id, pool_role_id) REFERENCES roles (tenant_id, id),
    CONSTRAINT tasks_closed_by_fk FOREIGN KEY (tenant_id, closed_by_membership_id) REFERENCES user_memberships (tenant_id, id),
    CONSTRAINT tasks_escalation_role_fk FOREIGN KEY (tenant_id, escalation_role_id) REFERENCES roles (tenant_id, id)
);
-- Idempotency of the rule engine: a re-delivered event creates nothing (spec 11 §11.3 engine (1)).
CREATE UNIQUE INDEX tasks_rule_source ON tasks (tenant_id, rule_id, source_ref, rule_line) WHERE rule_id IS NOT NULL;
-- One occurrence of a series per due date.
CREATE UNIQUE INDEX tasks_series_due ON tasks (tenant_id, series_id, due_on) WHERE series_id IS NOT NULL;
CREATE INDEX tasks_assignee_open ON tasks (tenant_id, assignee_membership_id) WHERE state IN ('OPEN', 'IN_PROGRESS', 'WAITING');
CREATE INDEX tasks_pool_open ON tasks (tenant_id, pool_role_id)
    WHERE assignee_membership_id IS NULL AND state IN ('OPEN', 'IN_PROGRESS', 'WAITING');
CREATE INDEX tasks_creator ON tasks (tenant_id, creator_membership_id, created_at DESC);
CREATE INDEX tasks_subject ON tasks (tenant_id, subject_employee_id);
CREATE INDEX tasks_record ON tasks (tenant_id, record_type, record_id) WHERE record_id IS NOT NULL;
CREATE INDEX tasks_source_ref ON tasks (tenant_id, source_ref) WHERE source_ref IS NOT NULL;
CREATE INDEX tasks_due_open ON tasks (tenant_id, due_on) WHERE state IN ('OPEN', 'IN_PROGRESS', 'WAITING');
CREATE INDEX tasks_list ON tasks (tenant_id, created_at DESC, id DESC);
CREATE TRIGGER tasks_updated_at BEFORE UPDATE ON tasks
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE tasks IS
    'Tenant-owned. Tasks: subject / requester / creator / assignee kept apart, record-proven close (Rule P), T-0148.';

-- What made a task, and who it is about, never changes; a closed task reopens only to OPEN.
CREATE FUNCTION tasks_check() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF (NEW.number, NEW.source, NEW.source_ref, NEW.creator_membership_id, NEW.rule_id, NEW.rule_line, NEW.series_id,
        NEW.requester_membership_id, NEW.subject_employee_id, NEW.proof_mode, NEW.proof_state, NEW.record_type,
        NEW.record_id, NEW.created_at)
       IS DISTINCT FROM
       (OLD.number, OLD.source, OLD.source_ref, OLD.creator_membership_id, OLD.rule_id, OLD.rule_line, OLD.series_id,
        OLD.requester_membership_id, OLD.subject_employee_id, OLD.proof_mode, OLD.proof_state, OLD.record_type,
        OLD.record_id, OLD.created_at) THEN
        RAISE EXCEPTION 'the origin of a task cannot change' USING ERRCODE = '23514';
    END IF;
    IF OLD.state IN ('DONE', 'CANCELLED') AND NEW.state NOT IN ('DONE', 'CANCELLED', 'OPEN') THEN
        RAISE EXCEPTION 'a closed task reopens only to OPEN' USING ERRCODE = '23514';
    END IF;
    IF OLD.closed_as = 'PROVEN' AND NEW.state IS DISTINCT FROM OLD.state THEN
        RAISE EXCEPTION 'a task proven by its record cannot be reopened' USING ERRCODE = '23514';
    END IF;
    IF NEW.version <> OLD.version + 1 THEN
        RAISE EXCEPTION 'every task change bumps its version by one' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION tasks_check() FROM PUBLIC;
CREATE TRIGGER tasks_check BEFORE UPDATE ON tasks FOR EACH ROW EXECUTE FUNCTION tasks_check();

-- task_checklist_items --------------------------------------------------------------------------

CREATE TABLE task_checklist_items (
    id                     uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id              uuid        NOT NULL REFERENCES tenants (id),
    task_id                uuid        NOT NULL,
    position               integer     NOT NULL CHECK (position BETWEEN 0 AND 199),
    text                   text        NOT NULL CHECK (char_length(text) BETWEEN 1 AND 200),
    done_at                timestamptz,
    done_by_membership_id  uuid,
    created_at             timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CHECK ((done_at IS NULL) = (done_by_membership_id IS NULL)),
    CONSTRAINT task_checklist_items_task_fk FOREIGN KEY (tenant_id, task_id) REFERENCES tasks (tenant_id, id),
    CONSTRAINT task_checklist_items_done_by_fk FOREIGN KEY (tenant_id, done_by_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
CREATE INDEX task_checklist_items_task ON task_checklist_items (tenant_id, task_id, position);
COMMENT ON TABLE task_checklist_items IS 'Tenant-owned. The checklist of a task; each tick records who and when (T-0148).';

-- task_comments ---------------------------------------------------------------------------------

CREATE TABLE task_comments (
    id                    uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id             uuid        NOT NULL REFERENCES tenants (id),
    task_id               uuid        NOT NULL,
    author_membership_id  uuid        NOT NULL,
    -- Free text, under RLS, never logged / notified / exported. Cleared (NULL) when the author deletes it.
    body                  text        CHECK (char_length(body) BETWEEN 1 AND 2000),
    mentions              uuid[]      NOT NULL DEFAULT '{}'::uuid[] CHECK (cardinality(mentions) <= 20),
    created_at            timestamptz NOT NULL DEFAULT now(),
    edited_at             timestamptz,
    deleted_at            timestamptz,
    UNIQUE (tenant_id, id),
    CHECK ((deleted_at IS NULL) = (body IS NOT NULL)),
    CONSTRAINT task_comments_task_fk FOREIGN KEY (tenant_id, task_id) REFERENCES tasks (tenant_id, id),
    CONSTRAINT task_comments_author_fk FOREIGN KEY (tenant_id, author_membership_id)
        REFERENCES user_memberships (tenant_id, id)
);
CREATE INDEX task_comments_task ON task_comments (tenant_id, task_id, created_at, id);
COMMENT ON TABLE task_comments IS 'Tenant-owned. Comments on a task; the text is never logged or notified (T-0148).';

CREATE FUNCTION task_comments_check() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF (NEW.task_id, NEW.author_membership_id, NEW.created_at) IS DISTINCT FROM (OLD.task_id, OLD.author_membership_id, OLD.created_at)
       OR OLD.deleted_at IS NOT NULL THEN
        RAISE EXCEPTION 'a comment keeps its task and author; a deleted comment cannot change' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION task_comments_check() FROM PUBLIC;
CREATE TRIGGER task_comments_check BEFORE UPDATE ON task_comments FOR EACH ROW EXECUTE FUNCTION task_comments_check();

-- task_events -----------------------------------------------------------------------------------

CREATE TABLE task_events (
    id                   uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id            uuid        NOT NULL REFERENCES tenants (id),
    task_id              uuid        NOT NULL,
    kind                 text        NOT NULL CHECK (kind ~ '^[A-Z][A-Z0-9_]{0,40}$'),
    -- NULL = the system (then rule_id may name the rule).
    actor_membership_id  uuid,
    rule_id              uuid,
    -- Codes, dates and ids only (state codes, membership / role ids, due dates) — never free text.
    from_value           text        CHECK (char_length(from_value) <= 100),
    to_value             text        CHECK (char_length(to_value) <= 100),
    -- The reason a person typed (reassign, wait, cancel, reopen, close without proof): under RLS, never logged.
    reason               text        CHECK (char_length(reason) BETWEEN 1 AND 500),
    at                   timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    CONSTRAINT task_events_task_fk FOREIGN KEY (tenant_id, task_id) REFERENCES tasks (tenant_id, id),
    CONSTRAINT task_events_actor_fk FOREIGN KEY (tenant_id, actor_membership_id) REFERENCES user_memberships (tenant_id, id),
    CONSTRAINT task_events_rule_fk FOREIGN KEY (tenant_id, rule_id) REFERENCES task_rules (tenant_id, id)
);
CREATE INDEX task_events_task ON task_events (tenant_id, task_id, at, id);
COMMENT ON TABLE task_events IS 'Tenant-owned. The append-only timeline of a task (T-0148).';

-- RLS -------------------------------------------------------------------------------------------

ALTER TABLE task_templates ENABLE ROW LEVEL SECURITY;
ALTER TABLE task_templates FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON task_templates
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE task_rules ENABLE ROW LEVEL SECURITY;
ALTER TABLE task_rules FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON task_rules
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE task_series ENABLE ROW LEVEL SECURITY;
ALTER TABLE task_series FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON task_series
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE task_counters ENABLE ROW LEVEL SECURITY;
ALTER TABLE task_counters FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON task_counters
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE tasks ENABLE ROW LEVEL SECURITY;
ALTER TABLE tasks FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON tasks
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE task_checklist_items ENABLE ROW LEVEL SECURITY;
ALTER TABLE task_checklist_items FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON task_checklist_items
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE task_comments ENABLE ROW LEVEL SECURITY;
ALTER TABLE task_comments FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON task_comments
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE task_events ENABLE ROW LEVEL SECURITY;
ALTER TABLE task_events FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON task_events
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- Grants ----------------------------------------------------------------------------------------
-- app_user (API requests) and app_worker (rule engine, proof matcher, daily job) get the same rights.

GRANT SELECT ON task_templates, task_rules, task_series, task_counters, tasks, task_checklist_items, task_comments,
    task_events TO app_user, app_worker;

GRANT INSERT (tenant_id, seed_code, name_ar, name_en, title_pattern, details, priority, due_offset_days, assignee_kind,
              assignee_membership_id, assignee_role_id, checklist, created_by_membership_id)
    ON task_templates TO app_user, app_worker;
GRANT UPDATE (name_ar, name_en, title_pattern, details, priority, due_offset_days, assignee_kind, assignee_membership_id,
              assignee_role_id, checklist, archived_at, version)
    ON task_templates TO app_user, app_worker;

GRANT INSERT (tenant_id, seed_code, event_code, name_ar, name_en, condition, lines, escalation_role_id, escalation_days,
              reassign_allowed, enabled, created_by_membership_id)
    ON task_rules TO app_user, app_worker;
GRANT UPDATE (name_ar, name_en, condition, lines, escalation_role_id, escalation_days, reassign_allowed, enabled, version)
    ON task_rules TO app_user, app_worker;

GRANT INSERT (tenant_id, creator_membership_id, frequency, interval_days, weekdays, month_day, ends, ends_after, ends_on,
              occurrences, next_due_on, lead_days)
    ON task_series TO app_user, app_worker;
GRANT UPDATE (occurrences, next_due_on, stopped_at) ON task_series TO app_user, app_worker;

GRANT INSERT (tenant_id, year, last_value) ON task_counters TO app_user, app_worker;
GRANT UPDATE (last_value) ON task_counters TO app_user, app_worker;

GRANT INSERT (tenant_id, number, title, title_key, details, source, record_type, record_id, source_ref, subject_employee_id,
              requester_membership_id, creator_membership_id, rule_id, rule_line, template_id, series_id,
              assignee_membership_id, pool_role_id, priority, due_on, due_at, proof_mode, proof_state, reassign_allowed,
              escalation_role_id, escalation_days)
    ON tasks TO app_user, app_worker;
GRANT UPDATE (title, details, assignee_membership_id, pool_role_id, state, waiting_reason, priority, due_on, due_at,
              closed_as, closed_at, closed_by_membership_id, close_reason, last_reminded_at, version)
    ON tasks TO app_user, app_worker;

GRANT INSERT (tenant_id, task_id, position, text, done_at, done_by_membership_id) ON task_checklist_items TO app_user, app_worker;
GRANT UPDATE (position, text, done_at, done_by_membership_id) ON task_checklist_items TO app_user, app_worker;
-- A checklist edit by the creator or assignee removes items (ticks of removed items are kept in task_events).
GRANT DELETE ON task_checklist_items TO app_user, app_worker;

GRANT INSERT (tenant_id, task_id, author_membership_id, body, mentions) ON task_comments TO app_user, app_worker;
GRANT UPDATE (body, mentions, edited_at, deleted_at) ON task_comments TO app_user, app_worker;

GRANT INSERT (tenant_id, task_id, kind, actor_membership_id, rule_id, from_value, to_value, reason)
    ON task_events TO app_user, app_worker;

-- Permission catalog (global, no runtime grant): the codes the tasks crate checks (spec 11 §11.3).
INSERT INTO permissions (code, module, description)
VALUES ('tasks.task.read', 'tasks', 'View the tasks of people in scope (the All tab, the tasks report)'),
       ('tasks.task.create', 'tasks', 'Create tasks (employees: for themselves and their direct manager)'),
       ('tasks.task.create_any', 'tasks', 'Assign tasks to anyone in scope and to role pools'),
       ('tasks.task.manage', 'tasks', 'Manage the tasks of people in scope (reassign, change due date, cancel, reopen)'),
       ('tasks.task.close_unproven', 'tasks', 'Close a record-linked task without proof from its record (reason required)'),
       ('tasks.template.manage', 'tasks', 'Create, edit and archive task templates'),
       ('tasks.rule.manage', 'tasks', 'Create and edit automatic task rules and plans')
ON CONFLICT (code) DO NOTHING;
