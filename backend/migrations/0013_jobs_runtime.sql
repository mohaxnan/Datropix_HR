-- T-0110 · Job runtime of the `jobs` crate (ADR-0010): schedules, outbox, the external-write ledger,
-- lease heartbeat and stale-claim recovery. Builds on 0005 (jobs, job_claims, jobs_claim, jobs_finish).
--
--   job_schedules         tenant-owned. A recurring job: cron text (parsed by the jobs crate), the job
--                         kind + payload, and `next_job_id` = the one queued occurrence. The worker
--                         enqueues the following occurrence only while `next_job_id` still names the
--                         job it just ran (compare-and-set), so a re-run never doubles a schedule.
--   outbox_events         tenant-owned. Domain events, written in the SAME transaction as the change
--                         (with a `jobs.outbox.dispatch` job). The worker fans them out to the
--                         subscribed job kinds and sets `published_at` once.
--   job_external_actions  tenant-owned ledger of external writes (ADR-0010 "External writes are never
--                         auto-retried"): idempotency key = (action_request_id, attempt), UNIQUE per
--                         tenant, so a second job with the same key is refused. The job behind it must
--                         have max_attempts = 1 (trigger). Status moves only forward (trigger):
--                           pending → running → succeeded | failed | outcome_unknown
--                           pending → failed (the write never started)
--                           outcome_unknown → succeeded | failed (read-back reconcile)
--                         A human re-run is a NEW row with the next attempt number.
--   jobs_heartbeat        worker: extends the lease of a running claim it holds (lease token).
--   jobs_recover_stale    worker: a claim whose lease expired (worker crashed / was killed) goes back
--                         to 'queued' when attempts are left, else 'dead'. A dead external write is
--                         never re-run: `running` → `outcome_unknown` + one `jobs.external.reconcile`
--                         job (read-back); `pending` → `failed`. A dead queued occurrence of an
--                         enabled schedule → one `jobs.schedule.advance` job. Same transaction, so a
--                         crash cannot lose the hand-over.
--
-- No personal data in any of these columns: payloads carry ids and codes only (jobs crate rule);
-- last_error is a safe error kind/text written by the worker.

-- Schedules ---------------------------------------------------------------------------------------

CREATE TABLE job_schedules (
    id                  uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id           uuid        NOT NULL REFERENCES tenants (id),
    name                text        NOT NULL CHECK (name ~ '^[a-z][a-z0-9_.]{0,62}$'),
    kind                text        NOT NULL CHECK (kind ~ '^[a-z][a-z0-9_.]{0,62}$'),
    payload             jsonb       NOT NULL DEFAULT '{}'::jsonb,
    -- 5- or 6-field cron expression; validated by the jobs crate before it is written.
    cron                text        NOT NULL CHECK (char_length(cron) BETWEEN 9 AND 200),
    -- The cron fields are read in this fixed offset from UTC (default +03:00, Saudi Arabia, no DST).
    utc_offset_minutes  integer     NOT NULL DEFAULT 180 CHECK (utc_offset_minutes BETWEEN -720 AND 840),
    max_attempts        integer     NOT NULL DEFAULT 1 CHECK (max_attempts BETWEEN 1 AND 25),
    enabled             boolean     NOT NULL DEFAULT true,
    next_job_id         uuid,
    next_run_at         timestamptz CHECK (isfinite(next_run_at)),
    created_at          timestamptz NOT NULL DEFAULT now(),
    updated_at          timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, name),
    UNIQUE (tenant_id, next_job_id),
    FOREIGN KEY (tenant_id, next_job_id) REFERENCES jobs (tenant_id, id)
);
ALTER TABLE job_schedules ENABLE ROW LEVEL SECURITY;
ALTER TABLE job_schedules FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON job_schedules
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
CREATE TRIGGER job_schedules_set_updated_at BEFORE UPDATE ON job_schedules
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
COMMENT ON TABLE job_schedules IS
    'Tenant-owned. Recurring jobs (cron); next_job_id = the one queued occurrence (T-0110).';

-- The api (tenant settings) and the worker (rescheduling) both maintain schedules. A schedule is
-- switched off with enabled = false; there is no DELETE.
GRANT SELECT ON job_schedules TO app_user, app_worker;
GRANT INSERT (tenant_id, name, kind, payload, cron, utc_offset_minutes, max_attempts, enabled,
              next_job_id, next_run_at)
    ON job_schedules TO app_user, app_worker;
GRANT UPDATE (kind, payload, cron, utc_offset_minutes, max_attempts, enabled, next_job_id, next_run_at)
    ON job_schedules TO app_user, app_worker;

-- Outbox ------------------------------------------------------------------------------------------

CREATE TABLE outbox_events (
    id            uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id     uuid        NOT NULL REFERENCES tenants (id),
    event_type    text        NOT NULL CHECK (event_type ~ '^[a-z][a-z0-9_.]{0,62}$'),
    payload       jsonb       NOT NULL DEFAULT '{}'::jsonb,
    occurred_at   timestamptz NOT NULL DEFAULT now(),
    published_at  timestamptz,
    UNIQUE (tenant_id, id)
);
ALTER TABLE outbox_events ENABLE ROW LEVEL SECURITY;
ALTER TABLE outbox_events FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON outbox_events
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
CREATE INDEX outbox_events_unpublished ON outbox_events (tenant_id, occurred_at) WHERE published_at IS NULL;
COMMENT ON TABLE outbox_events IS
    'Tenant-owned. Domain events written with the change; fanned out once by the worker (T-0110).';

-- Any module publishes (api or worker); only the worker marks an event published.
GRANT SELECT ON outbox_events TO app_user, app_worker;
GRANT INSERT (tenant_id, event_type, payload) ON outbox_events TO app_user, app_worker;
GRANT UPDATE (published_at) ON outbox_events TO app_worker;

-- External-write ledger ---------------------------------------------------------------------------

CREATE TABLE job_external_actions (
    id                 uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id          uuid        NOT NULL REFERENCES tenants (id),
    action_request_id  uuid        NOT NULL,
    attempt            integer     NOT NULL CHECK (attempt BETWEEN 1 AND 1000),
    job_id             uuid        NOT NULL,
    status             text        NOT NULL DEFAULT 'pending'
                                   CHECK (status IN ('pending', 'running', 'succeeded', 'failed', 'outcome_unknown')),
    last_error         text        CHECK (char_length(last_error) <= 2000),
    created_at         timestamptz NOT NULL DEFAULT now(),
    updated_at         timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, action_request_id, attempt),
    UNIQUE (tenant_id, job_id),
    FOREIGN KEY (tenant_id, job_id) REFERENCES jobs (tenant_id, id)
);
ALTER TABLE job_external_actions ENABLE ROW LEVEL SECURITY;
ALTER TABLE job_external_actions FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON job_external_actions
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
COMMENT ON TABLE job_external_actions IS
    'Tenant-owned. External-write ledger: idempotency key (action_request_id, attempt), forward-only status (T-0110, ADR-0010).';

-- Insert: always 'pending' (status is not in the INSERT grant), and only for a job that the queue
-- runs at most once. Runs as the inserting role, so it sees the job only under that tenant's RLS.
-- A constraint trigger runs at the end of the statement, so a job inserted by the same statement
-- (WITH … INSERT) is visible to the check.
CREATE FUNCTION job_external_actions_check_insert() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM public.jobs AS j
                   WHERE j.id = NEW.job_id AND j.tenant_id = NEW.tenant_id AND j.max_attempts = 1) THEN
        RAISE EXCEPTION 'an external write needs a job with max_attempts = 1' USING ERRCODE = '23514';
    END IF;
    RETURN NULL;
END
$fn$;
REVOKE ALL ON FUNCTION job_external_actions_check_insert() FROM PUBLIC;
CREATE CONSTRAINT TRIGGER job_external_actions_check_insert AFTER INSERT ON job_external_actions
    FOR EACH ROW EXECUTE FUNCTION job_external_actions_check_insert();

-- Update: the status only moves forward; the identity of the attempt never changes.
CREATE FUNCTION job_external_actions_check_update() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF NEW.status IS DISTINCT FROM OLD.status AND NOT (
           (OLD.status = 'pending' AND NEW.status IN ('running', 'failed'))
        OR (OLD.status = 'running' AND NEW.status IN ('succeeded', 'failed', 'outcome_unknown'))
        OR (OLD.status = 'outcome_unknown' AND NEW.status IN ('succeeded', 'failed'))
    ) THEN
        RAISE EXCEPTION 'external action status cannot move from % to %', OLD.status, NEW.status
            USING ERRCODE = '23514';
    END IF;
    NEW.updated_at := now();
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION job_external_actions_check_update() FROM PUBLIC;
CREATE TRIGGER job_external_actions_check_update BEFORE UPDATE ON job_external_actions
    FOR EACH ROW EXECUTE FUNCTION job_external_actions_check_update();

-- The api enqueues external writes (preview → human confirmation → job); the worker runs them.
GRANT SELECT ON job_external_actions TO app_user, app_worker;
GRANT INSERT (tenant_id, action_request_id, attempt, job_id) ON job_external_actions TO app_user, app_worker;
GRANT UPDATE (status, last_error) ON job_external_actions TO app_worker;

-- Stale-claim recovery writes, under the job's own tenant context (like jobs_finish).
GRANT SELECT, UPDATE (status, last_error) ON job_external_actions TO app_definer;
GRANT SELECT ON job_schedules TO app_definer;
GRANT INSERT (tenant_id, kind, payload, max_attempts) ON jobs TO app_definer;

-- Doors -------------------------------------------------------------------------------------------

-- Worker: keep a long-running claim alive. TRUE when the lease was extended; FALSE when this token
-- no longer holds the claim (it expired and was recovered, or it was finished).
CREATE FUNCTION jobs_heartbeat(p_job_id uuid, p_lease_token uuid) RETURNS boolean
LANGUAGE plpgsql SECURITY DEFINER
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF p_job_id IS NULL OR p_lease_token IS NULL THEN
        RETURN false;
    END IF;
    UPDATE public.job_claims
    SET locked_at = clock_timestamp(), updated_at = clock_timestamp()
    WHERE job_id = p_job_id AND status = 'running' AND lease_token = p_lease_token;
    RETURN FOUND;
END
$fn$;
SELECT migration_assign_definer('jobs_heartbeat(uuid,uuid)', ARRAY['app_worker']);

-- Worker: release claims whose lease is older than p_stale_after_seconds (60 s .. 1 day). Returns the
-- recovered claims with their new status ('queued' | 'dead'). Ordered oldest lease first; SKIP LOCKED,
-- so two workers recovering at once never take the same claim.
CREATE FUNCTION jobs_recover_stale(p_stale_after_seconds integer, p_limit integer)
RETURNS TABLE (job_id uuid, tenant_id uuid, kind text, status text)
LANGUAGE plpgsql SECURITY DEFINER
SET search_path = pg_catalog, public, pg_temp
AS $fn$
#variable_conflict use_column
DECLARE
    claim record;
    new_status text;
    action_status text;
    previous_tenant text;
BEGIN
    IF p_stale_after_seconds IS NULL OR p_stale_after_seconds NOT BETWEEN 60 AND 86400 THEN
        RAISE EXCEPTION 'jobs_recover_stale: stale_after_seconds must be 60..86400' USING ERRCODE = '22023';
    END IF;
    IF p_limit IS NULL OR p_limit NOT BETWEEN 1 AND 100 THEN
        RAISE EXCEPTION 'jobs_recover_stale: limit must be 1..100' USING ERRCODE = '22023';
    END IF;

    previous_tenant := current_setting('app.tenant_id', true);
    FOR claim IN
        SELECT c.job_id, c.tenant_id, c.kind, c.attempts, c.max_attempts
        FROM public.job_claims AS c
        WHERE c.status = 'running'
          AND c.locked_at < clock_timestamp() - make_interval(secs => p_stale_after_seconds)
        ORDER BY c.locked_at, c.job_id
        LIMIT p_limit
        FOR UPDATE SKIP LOCKED
    LOOP
        new_status := CASE WHEN claim.attempts < claim.max_attempts THEN 'queued' ELSE 'dead' END;

        UPDATE public.job_claims AS c
        SET status = new_status,
            run_at = CASE WHEN new_status = 'queued' THEN clock_timestamp() ELSE c.run_at END,
            locked_by = NULL,
            locked_at = NULL,
            lease_token = NULL,
            updated_at = clock_timestamp()
        WHERE c.job_id = claim.job_id;

        PERFORM set_config('app.tenant_id', claim.tenant_id::text, true);
        UPDATE public.jobs AS j
        SET attempts = claim.attempts,
            last_error = 'lease expired: the worker stopped before finishing',
            outcome = CASE WHEN new_status = 'dead' THEN 'dead' END,
            finished_at = CASE WHEN new_status = 'dead' THEN now() END
        WHERE j.id = claim.job_id AND j.tenant_id = claim.tenant_id;

        IF new_status = 'dead' THEN
            SELECT a.status INTO action_status
            FROM public.job_external_actions AS a
            WHERE a.tenant_id = claim.tenant_id AND a.job_id = claim.job_id
            FOR UPDATE;
            IF action_status = 'running' THEN
                UPDATE public.job_external_actions AS a
                SET status = 'outcome_unknown',
                    last_error = 'worker stopped during the external write; read-back reconcile queued'
                WHERE a.tenant_id = claim.tenant_id AND a.job_id = claim.job_id;
                INSERT INTO public.jobs (tenant_id, kind, payload, max_attempts)
                VALUES (claim.tenant_id, 'jobs.external.reconcile',
                        jsonb_build_object('job_id', claim.job_id), 10);
            ELSIF action_status = 'pending' THEN
                UPDATE public.job_external_actions AS a
                SET status = 'failed',
                    last_error = 'worker stopped before the external write started'
                WHERE a.tenant_id = claim.tenant_id AND a.job_id = claim.job_id;
            END IF;
            -- The dead job was the queued occurrence of an enabled schedule: the next occurrence is
            -- computed from the cron text by the worker (jobs crate), so hand it one
            -- `jobs.schedule.advance` job in this same transaction. The chain never stops.
            IF EXISTS (SELECT 1 FROM public.job_schedules AS s
                       WHERE s.tenant_id = claim.tenant_id AND s.next_job_id = claim.job_id
                         AND s.enabled) THEN
                INSERT INTO public.jobs (tenant_id, kind, payload, max_attempts)
                VALUES (claim.tenant_id, 'jobs.schedule.advance',
                        jsonb_build_object('job_id', claim.job_id), 10);
            END IF;
        END IF;
        PERFORM set_config('app.tenant_id', coalesce(previous_tenant, ''), true);

        job_id := claim.job_id;
        tenant_id := claim.tenant_id;
        kind := claim.kind;
        status := new_status;
        RETURN NEXT;
    END LOOP;
END
$fn$;
SELECT migration_assign_definer('jobs_recover_stale(integer,integer)', ARRAY['app_worker']);
