-- 0102 — T-0244 slice 4: long actions as queued operations with an idempotency key.
--
-- (1) async_operations  one long action a person asked for (a payroll run's calculate / send / lock first), run by a job
--                       of the queue (ADR-0010) in the worker. The client sends an `Idempotency-Key`; the same key for
--                       the same kind is the same operation (UNIQUE), so a repeated click or a retry never starts a
--                       second run. Stored are ids and codes only: the kind, the key, the record acted on, the request
--                       parameters (`request`, codes, compared when a key comes again), who asked (the job re-checks
--                       that member's rights when it runs), the job, the state QUEUED -> RUNNING -> SUCCEEDED / FAILED
--                       (back to QUEUED between two attempts of the job), and the result / error codes (<= 8 KiB).
--                       A finished operation never changes again (trigger `async_operations_forward`).
-- (2) The worker runs the payroll run actions that the api ran inside the request until now, so app_worker gets the
--     column right the api already has on the entries the calculation changes (the name join that runs before every
--     calculation moves an entry to the name it was joined into, 0043). Nothing changes for app_user.
--
-- Works with the code of the release before it: one new table and grants, nothing else changes.
--
-- Written by claude-backend (card T-0244 S4; number 0102 by claude-orch: 0097-0101 belong to open PRs), claude-db
-- sign-off.

-- (1) -------------------------------------------------------------------------------------------

CREATE TABLE async_operations (
    id                          uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id                   uuid        NOT NULL REFERENCES tenants (id),
    -- The job kind that runs it (same name rule as jobs.kind), e.g. payroll.run.calculate.
    kind                        text        NOT NULL CHECK (kind ~ '^[a-z][a-z0-9_.]{0,62}$'),
    idempotency_key             uuid        NOT NULL,
    -- The record acted on (a payroll run).
    subject_id                  uuid        NOT NULL,
    -- The parameters of the request besides the subject (codes only), compared when the same key comes again.
    request                     jsonb       NOT NULL DEFAULT '{}'::jsonb
                                            CHECK (jsonb_typeof(request) = 'object' AND octet_length(request::text) <= 1024),
    -- The api request that asked for it (audit rows of the job carry it).
    request_id                  uuid,
    requested_by_membership_id  uuid        NOT NULL,
    job_id                      uuid        NOT NULL,
    status                      text        NOT NULL DEFAULT 'QUEUED'
                                            CHECK (status IN ('QUEUED', 'RUNNING', 'SUCCEEDED', 'FAILED')),
    -- SUCCEEDED: what the record became; FAILED: the error details. Ids and codes only.
    result                      jsonb       CHECK (result IS NULL
                                                   OR (jsonb_typeof(result) = 'object' AND octet_length(result::text) <= 8192)),
    error_code                  text        CHECK (error_code ~ '^[A-Z][A-Z0-9_]{0,63}$'),
    created_at                  timestamptz NOT NULL DEFAULT now(),
    started_at                  timestamptz,
    finished_at                 timestamptz,
    UNIQUE (tenant_id, id),
    UNIQUE (tenant_id, kind, idempotency_key),
    UNIQUE (tenant_id, job_id),
    CONSTRAINT async_operations_finished CHECK ((status IN ('SUCCEEDED', 'FAILED')) = (finished_at IS NOT NULL)),
    CONSTRAINT async_operations_error CHECK ((status = 'FAILED') = (error_code IS NOT NULL)),
    CONSTRAINT async_operations_requested_by_fk FOREIGN KEY (tenant_id, requested_by_membership_id)
        REFERENCES user_memberships (tenant_id, id),
    CONSTRAINT async_operations_job_fk FOREIGN KEY (tenant_id, job_id)
        REFERENCES jobs (tenant_id, id)
);
COMMENT ON TABLE async_operations IS
    'Tenant-owned. One queued long action (kind, idempotency key, subject, requester, job, state); ids and codes only (T-0244).';

ALTER TABLE async_operations ENABLE ROW LEVEL SECURITY;
ALTER TABLE async_operations FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON async_operations
    USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- The api starts an operation (with its job) and reads it; the worker moves it and writes the result. Both roles get
-- the same INSERT columns: the composite-FK probes of the isolation suite run as both.
GRANT SELECT ON async_operations TO app_user, app_worker;
GRANT INSERT (tenant_id, kind, idempotency_key, subject_id, request, request_id, requested_by_membership_id, job_id)
    ON async_operations TO app_user, app_worker;
GRANT UPDATE (status, result, error_code, started_at, finished_at) ON async_operations TO app_worker;

-- Forward only: QUEUED -> RUNNING -> SUCCEEDED / FAILED, RUNNING -> QUEUED (the job tries again later),
-- QUEUED -> FAILED (refused before it ran). A finished operation never changes.
CREATE FUNCTION async_operations_forward() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    IF OLD.status IN ('SUCCEEDED', 'FAILED') THEN
        RAISE EXCEPTION 'async_operations: a finished operation does not change' USING ERRCODE = '42501';
    END IF;
    IF NOT (NEW.status = OLD.status
            OR (OLD.status = 'QUEUED' AND NEW.status IN ('RUNNING', 'FAILED'))
            OR (OLD.status = 'RUNNING' AND NEW.status IN ('QUEUED', 'SUCCEEDED', 'FAILED'))) THEN
        RAISE EXCEPTION 'async_operations: status % cannot become %', OLD.status, NEW.status USING ERRCODE = '42501';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION async_operations_forward() FROM PUBLIC;
CREATE TRIGGER async_operations_forward BEFORE UPDATE ON async_operations
    FOR EACH ROW EXECUTE FUNCTION async_operations_forward();

-- (2) -------------------------------------------------------------------------------------------
-- The name join before a calculation (payroll name_join::follow): an entry takes the name it was joined into.
GRANT UPDATE (code, name_ar, name_en, version) ON payroll_run_entries TO app_worker;
