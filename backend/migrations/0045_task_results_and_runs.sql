-- 0045 — T-0199 slice 1: a task gives a result back, and the result opens the next task.
--
-- (1) task_templates: `result_fields` (the questions a task of this type must answer: the request-form field shape of
--     the approvals crate) and the assignee kind REQUESTER (the person who sent the request).
-- (2) tasks: `result_fields` (frozen when the task is created), `result` (the answers, written by the close),
--     `result_facts` (the codes, whole numbers and yes / no the next conditions read) and `result_receiver_ids` (the
--     memberships who were told the result and may read it). Answers are free text under RLS: never logged, notified,
--     audited, exported or put in a job payload.
-- (3) task_rule_runs (new, insert-only): one row per rule and event: did the rule match and, when it did, the plan as
--     it was that day. Editing the rule later never changes a plan that is running.
-- (4) task_rule_steps (new, insert-only): what was decided for each line of a run: opened (which task) or skipped, why.
--
-- No data is written. Existing templates and tasks ask for nothing (default `[]`), so they close as before.
--
-- Written by claude-backend (card T-0199, 0045 given by claude-orch; 0041 = T-0180, 0042 = T-0149, 0043 = T-0198d, 0044 = T-0170), claude-db sign-off
-- pending. Additive.

-- (1) task_templates ----------------------------------------------------------------------------

ALTER TABLE task_templates
    ADD COLUMN result_fields jsonb NOT NULL DEFAULT '[]'::jsonb
        CONSTRAINT task_templates_result_fields_check
        CHECK (jsonb_typeof(result_fields) = 'array' AND jsonb_array_length(result_fields) <= 10
               AND octet_length(result_fields::text) <= 65536);
ALTER TABLE task_templates DROP CONSTRAINT task_templates_assignee_kind_check;
ALTER TABLE task_templates ADD CONSTRAINT task_templates_assignee_kind_check
    CHECK (assignee_kind IN ('PERSON', 'ROLE', 'SUBJECT_MANAGER', 'SUBJECT', 'LAST_APPROVER', 'REQUESTER'));

GRANT INSERT (result_fields), UPDATE (result_fields) ON task_templates TO app_user, app_worker;

-- (2) tasks -------------------------------------------------------------------------------------

ALTER TABLE tasks
    ADD COLUMN result_fields jsonb NOT NULL DEFAULT '[]'::jsonb
        CONSTRAINT tasks_result_fields_check
        CHECK (jsonb_typeof(result_fields) = 'array' AND jsonb_array_length(result_fields) <= 10
               AND octet_length(result_fields::text) <= 65536),
    ADD COLUMN result jsonb
        CONSTRAINT tasks_result_check
        CHECK (result IS NULL OR (jsonb_typeof(result) = 'object' AND octet_length(result::text) <= 32768)),
    ADD COLUMN result_facts jsonb
        CONSTRAINT tasks_result_facts_check
        CHECK (result_facts IS NULL OR (jsonb_typeof(result_facts) = 'object' AND octet_length(result_facts::text) <= 8192)),
    ADD COLUMN result_receiver_ids uuid[] NOT NULL DEFAULT '{}'::uuid[]
        CONSTRAINT tasks_result_receivers_check CHECK (cardinality(result_receiver_ids) <= 200);

GRANT INSERT (result_fields) ON tasks TO app_user, app_worker;
GRANT UPDATE (result, result_facts, result_receiver_ids) ON tasks TO app_user, app_worker;

-- As in 0035, plus `result_fields`: what a task asks for never changes after it is created.
CREATE OR REPLACE FUNCTION tasks_check() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF (NEW.number, NEW.source, NEW.source_ref, NEW.creator_membership_id, NEW.rule_id, NEW.rule_line, NEW.series_id,
        NEW.requester_membership_id, NEW.subject_employee_id, NEW.proof_mode, NEW.proof_state, NEW.record_type,
        NEW.record_id, NEW.created_at, NEW.result_fields)
       IS DISTINCT FROM
       (OLD.number, OLD.source, OLD.source_ref, OLD.creator_membership_id, OLD.rule_id, OLD.rule_line, OLD.series_id,
        OLD.requester_membership_id, OLD.subject_employee_id, OLD.proof_mode, OLD.proof_state, OLD.record_type,
        OLD.record_id, OLD.created_at, OLD.result_fields) THEN
        RAISE EXCEPTION 'the origin of a task cannot change' USING ERRCODE = '23514';
    END IF;
    IF OLD.state IN ('DONE', 'CANCELLED') AND NEW.state NOT IN ('DONE', 'CANCELLED', 'OPEN') THEN
        RAISE EXCEPTION 'a closed task reopens only to OPEN' USING ERRCODE = '23514';
    END IF;
    IF OLD.closed_as = 'PROVEN' AND NEW.state IS DISTINCT FROM OLD.state THEN
        RAISE EXCEPTION 'a task proven by its record cannot be reopened' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;

-- (3) task_rule_runs ----------------------------------------------------------------------------

CREATE TABLE task_rule_runs (
    id          uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id   uuid        NOT NULL REFERENCES tenants (id),
    rule_id     uuid        NOT NULL,
    event_code  text        NOT NULL CHECK (event_code ~ '^[A-Z][A-Z0-9_]{0,62}$'),
    -- What the event is about (the request id): the same value as tasks.source_ref.
    source_ref  uuid        NOT NULL,
    outcome     text        NOT NULL CHECK (outcome IN ('MATCHED', 'NOT_MATCHED')),
    -- The part of the rule's condition that did not match.
    mismatch    text        CHECK (mismatch IN ('ENTITY', 'ORG_UNIT', 'AMOUNT')),
    -- The lines as they were at the event, with their templates filled in (20 lines at most).
    plan        jsonb       CHECK (plan IS NULL OR (jsonb_typeof(plan) = 'object' AND octet_length(plan::text) <= 4194304)),
    created_at  timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    -- A re-delivered event starts nothing twice.
    CONSTRAINT task_rule_runs_once UNIQUE (tenant_id, rule_id, source_ref),
    CHECK ((outcome = 'MATCHED') = (plan IS NOT NULL)),
    CHECK ((outcome = 'NOT_MATCHED') = (mismatch IS NOT NULL)),
    CONSTRAINT task_rule_runs_rule_fk FOREIGN KEY (tenant_id, rule_id) REFERENCES task_rules (tenant_id, id)
);
CREATE INDEX task_rule_runs_list ON task_rule_runs (tenant_id, created_at DESC, id DESC);
CREATE INDEX task_rule_runs_source ON task_rule_runs (tenant_id, source_ref);
COMMENT ON TABLE task_rule_runs IS
    'Tenant-owned. Insert-only: what each automatic task rule did for one event, with the plan as it was that day (T-0199).';

-- (4) task_rule_steps ---------------------------------------------------------------------------

CREATE TABLE task_rule_steps (
    id          uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id   uuid        NOT NULL REFERENCES tenants (id),
    run_id      uuid        NOT NULL,
    line        integer     NOT NULL CHECK (line BETWEEN 0 AND 19),
    outcome     text        NOT NULL CHECK (outcome IN ('OPENED', 'CONDITION_FALSE', 'NO_ASSIGNEE', 'NO_RECORD', 'NOT_SUPPORTED',
                                                        'SOURCE_CANCELLED')),
    note        text        CHECK (note IN ('ASSIGNEE_FALLBACK')),
    task_id     uuid,
    at          timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    -- A line is decided once per run, so a plan cannot loop.
    CONSTRAINT task_rule_steps_once UNIQUE (tenant_id, run_id, line),
    CHECK ((outcome = 'OPENED') = (task_id IS NOT NULL)),
    CONSTRAINT task_rule_steps_run_fk FOREIGN KEY (tenant_id, run_id) REFERENCES task_rule_runs (tenant_id, id),
    CONSTRAINT task_rule_steps_task_fk FOREIGN KEY (tenant_id, task_id) REFERENCES tasks (tenant_id, id)
);
COMMENT ON TABLE task_rule_steps IS
    'Tenant-owned. Insert-only: what was decided for each line of a rule run, and why (T-0199).';

-- RLS + grants ----------------------------------------------------------------------------------

ALTER TABLE task_rule_runs ENABLE ROW LEVEL SECURITY;
ALTER TABLE task_rule_runs FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON task_rule_runs
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

ALTER TABLE task_rule_steps ENABLE ROW LEVEL SECURITY;
ALTER TABLE task_rule_steps FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON task_rule_steps
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

GRANT SELECT ON task_rule_runs, task_rule_steps TO app_user, app_worker;
GRANT INSERT (tenant_id, rule_id, event_code, source_ref, outcome, mismatch, plan) ON task_rule_runs TO app_user, app_worker;
GRANT INSERT (tenant_id, run_id, line, outcome, note, task_id) ON task_rule_steps TO app_user, app_worker;
