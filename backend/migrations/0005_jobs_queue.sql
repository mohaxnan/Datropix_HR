-- T-0009 · PostgreSQL job queue (ADR-0010) with the cross-tenant claim path of ADR-0002 A1.3/A1.7.
--
--   jobs        tenant-owned (RLS). Payload + result. A job is enqueued by INSERTing here in the SAME
--               transaction as the data change.
--   job_claims  global (A1.1). Scheduling state only: no payload, no PII. NO grants to runtime roles.
--               Written only by definer functions:
--                 jobs_enqueue_claim  AFTER INSERT trigger on jobs -> claim row with NEW.tenant_id
--                 jobs_claim          worker takes due jobs (FOR UPDATE SKIP LOCKED); each claimed
--                                     row gets a fresh random lease_token, returned only to that caller
--                 jobs_finish         reports DONE / RETRY / DEAD; needs the claim's lease_token
--                                     (the worker id is a log label only, never proof of ownership)
--
-- Retries: `max_attempts` per job, DEFAULT 1 = no automatic retry (ADR-0010: "external writes are
-- never auto-retried"). Only a job known to be safe to repeat (read-only / internal / idempotent)
-- may be enqueued with max_attempts > 1, explicitly. RETRY past the limit -> DEAD.
-- run_at: must be finite (CHECK); a past run_at is clamped to now() in the claim row, so a tenant
-- cannot jump ahead of other tenants' due jobs (claims are ordered by run_at).
-- Not here (Phase 2 `jobs` crate): scheduled/recurring jobs, stale-claim recovery, outbox.

CREATE TABLE jobs (
    id            uuid        PRIMARY KEY,
    tenant_id     uuid        NOT NULL REFERENCES tenants (id),
    kind          text        NOT NULL CHECK (kind ~ '^[a-z][a-z0-9_.]{0,62}$'),
    payload       jsonb       NOT NULL DEFAULT '{}'::jsonb,
    run_at        timestamptz NOT NULL DEFAULT now() CHECK (isfinite(run_at)),
    max_attempts  integer     NOT NULL DEFAULT 1 CHECK (max_attempts BETWEEN 1 AND 25),
    -- Result columns: written only by jobs_finish.
    attempts      integer     NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    outcome       text        CHECK (outcome IN ('done', 'dead')),
    last_error    text        CHECK (char_length(last_error) <= 2000),
    finished_at   timestamptz,
    created_at    timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, id)
);

ALTER TABLE jobs ENABLE ROW LEVEL SECURITY;
ALTER TABLE jobs FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON jobs
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

CREATE TABLE job_claims (
    job_id        uuid        PRIMARY KEY,
    tenant_id     uuid        NOT NULL,
    kind          text        NOT NULL,
    status        text        NOT NULL DEFAULT 'queued'
                              CHECK (status IN ('queued', 'running', 'done', 'dead')),
    run_at        timestamptz NOT NULL,
    attempts      integer     NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    max_attempts  integer     NOT NULL CHECK (max_attempts >= 1),
    locked_by     text,
    locked_at     timestamptz,
    lease_token   uuid,
    updated_at    timestamptz NOT NULL DEFAULT now(),
    FOREIGN KEY (tenant_id, job_id) REFERENCES jobs (tenant_id, id) ON DELETE CASCADE,
    CHECK ((status = 'running')
           = (locked_by IS NOT NULL AND locked_at IS NOT NULL AND lease_token IS NOT NULL))
);
COMMENT ON TABLE job_claims IS 'Global (ADR-0002 A1.1). No payload, no PII, no runtime grants; definer functions only.';
CREATE INDEX job_claims_due ON job_claims (run_at, job_id) WHERE status = 'queued';

-- Runtime rights on jobs: enqueue (only the request columns) and read the payload. No UPDATE/DELETE.
GRANT SELECT ON jobs TO app_user, app_worker;
GRANT INSERT (id, tenant_id, kind, payload, run_at, max_attempts) ON jobs TO app_user, app_worker;
-- app_definer: maintain claims; write job results (under the job's own tenant context).
GRANT SELECT, INSERT, UPDATE ON job_claims TO app_definer;
GRANT SELECT ON jobs TO app_definer;
GRANT UPDATE (attempts, outcome, last_error, finished_at) ON jobs TO app_definer;

-- Enqueue: the claim row takes NEW.tenant_id, which RLS WITH CHECK has already bound to the caller's
-- tenant, so a tenant can only create claims for its own jobs. Re-checked here as defense in depth.
-- run_at is clamped to now(): a run_at in the past must not put this tenant ahead of others.
CREATE FUNCTION jobs_enqueue_claim() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF NEW.tenant_id IS DISTINCT FROM NULLIF(current_setting('app.tenant_id', true), '')::uuid THEN
        RAISE EXCEPTION 'job tenant does not match the transaction tenant' USING ERRCODE = '42501';
    END IF;
    INSERT INTO public.job_claims (job_id, tenant_id, kind, run_at, max_attempts)
    VALUES (NEW.id, NEW.tenant_id, NEW.kind, greatest(NEW.run_at, now()), NEW.max_attempts);
    RETURN NULL;
END
$fn$;
-- CREATE TRIGGER needs EXECUTE on the function, so the trigger is created while app_migrator still
-- owns it. Firing it later needs no EXECUTE right from the inserting role.
CREATE TRIGGER jobs_enqueue_claim AFTER INSERT ON jobs
    FOR EACH ROW EXECUTE FUNCTION jobs_enqueue_claim();
SELECT migration_assign_definer('jobs_enqueue_claim()', ARRAY[]::text[]);

-- Worker: claim up to p_limit due jobs of the given kinds. Returns ids + a per-claim lease token only;
-- the worker then opens a tenant transaction (app.tenant_id = tenant_id) and reads the payload from
-- `jobs` under RLS. p_worker_id is stored as a label for operators/logs.
CREATE FUNCTION jobs_claim(p_worker_id text, p_kinds text[], p_limit integer)
RETURNS TABLE (job_id uuid, tenant_id uuid, kind text, lease_token uuid)
LANGUAGE plpgsql SECURITY DEFINER
SET search_path = pg_catalog, public, pg_temp
AS $fn$
#variable_conflict use_column
BEGIN
    IF p_worker_id IS NULL OR p_worker_id !~ '^[A-Za-z0-9._:-]{1,128}$' THEN
        RAISE EXCEPTION 'jobs_claim: invalid worker id' USING ERRCODE = '22023';
    END IF;
    IF p_kinds IS NULL OR cardinality(p_kinds) = 0 THEN
        RAISE EXCEPTION 'jobs_claim: kinds must not be empty' USING ERRCODE = '22023';
    END IF;
    IF p_limit IS NULL OR p_limit NOT BETWEEN 1 AND 100 THEN
        RAISE EXCEPTION 'jobs_claim: limit must be 1..100' USING ERRCODE = '22023';
    END IF;

    RETURN QUERY
    WITH due AS (
        SELECT c.job_id
        FROM public.job_claims AS c
        WHERE c.status = 'queued'
          AND c.run_at <= now()
          AND c.kind = ANY (p_kinds)
        ORDER BY c.run_at, c.job_id
        LIMIT p_limit
        FOR UPDATE SKIP LOCKED
    )
    UPDATE public.job_claims AS c
    SET status = 'running',
        attempts = c.attempts + 1,
        locked_by = p_worker_id,
        locked_at = now(),
        lease_token = gen_random_uuid(),
        updated_at = now()
    FROM due
    WHERE c.job_id = due.job_id
    RETURNING c.job_id, c.tenant_id, c.kind, c.lease_token;
END
$fn$;
SELECT migration_assign_definer('jobs_claim(text,text[],integer)', ARRAY['app_worker']);

-- Worker: finish a claim it holds, proven by the lease token jobs_claim returned for THIS attempt
-- (a token of an earlier attempt or of another claim is refused). p_outcome: 'done' | 'retry' | 'dead'.
-- Returns the new claim status ('done' | 'queued' | 'dead'). RETRY when attempts >= max_attempts
-- becomes 'dead'. p_retry_at must be finite; a past value means "now".
-- p_error must already be free of personal data (the caller logs/stores only an error kind + safe text).
CREATE FUNCTION jobs_finish(
    p_job_id uuid,
    p_lease_token uuid,
    p_outcome text,
    p_error text DEFAULT NULL,
    p_retry_at timestamptz DEFAULT NULL
) RETURNS text
LANGUAGE plpgsql SECURITY DEFINER
SET search_path = pg_catalog, public, pg_temp
AS $fn$
DECLARE
    claim public.job_claims%ROWTYPE;
    new_status text;
    previous_tenant text;
BEGIN
    SELECT * INTO claim FROM public.job_claims WHERE job_id = p_job_id FOR UPDATE;
    IF NOT FOUND OR claim.status <> 'running' OR p_lease_token IS NULL
       OR claim.lease_token IS DISTINCT FROM p_lease_token THEN
        RAISE EXCEPTION 'jobs_finish: no running claim with this lease token' USING ERRCODE = '42501';
    END IF;

    IF p_outcome = 'done' THEN
        new_status := 'done';
    ELSIF p_outcome = 'dead' THEN
        new_status := 'dead';
    ELSIF p_outcome = 'retry' THEN
        new_status := CASE WHEN claim.attempts >= claim.max_attempts THEN 'dead' ELSE 'queued' END;
    ELSE
        RAISE EXCEPTION 'jobs_finish: outcome must be done, retry or dead' USING ERRCODE = '22023';
    END IF;
    IF p_retry_at IS NOT NULL AND p_outcome <> 'retry' THEN
        RAISE EXCEPTION 'jobs_finish: retry_at is only valid with outcome retry' USING ERRCODE = '22023';
    END IF;
    IF p_retry_at IS NOT NULL AND NOT isfinite(p_retry_at) THEN
        RAISE EXCEPTION 'jobs_finish: retry_at must be finite' USING ERRCODE = '22023';
    END IF;

    UPDATE public.job_claims
    SET status = new_status,
        run_at = CASE WHEN new_status = 'queued' THEN greatest(coalesce(p_retry_at, now()), now())
                      ELSE run_at END,
        locked_by = NULL,
        locked_at = NULL,
        lease_token = NULL,
        updated_at = now()
    WHERE job_id = p_job_id;

    -- Write the result into the tenant-owned row under THAT tenant's RLS context, then restore.
    previous_tenant := current_setting('app.tenant_id', true);
    PERFORM set_config('app.tenant_id', claim.tenant_id::text, true);
    UPDATE public.jobs
    SET attempts = claim.attempts,
        last_error = left(p_error, 2000),
        outcome = CASE WHEN new_status IN ('done', 'dead') THEN new_status END,
        finished_at = CASE WHEN new_status IN ('done', 'dead') THEN now() END
    WHERE id = p_job_id AND tenant_id = claim.tenant_id;
    PERFORM set_config('app.tenant_id', coalesce(previous_tenant, ''), true);

    RETURN new_status;
END
$fn$;
SELECT migration_assign_definer('jobs_finish(uuid,uuid,text,text,timestamptz)', ARRAY['app_worker']);
