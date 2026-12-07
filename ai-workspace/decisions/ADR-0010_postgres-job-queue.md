# ADR-0010 — Background jobs in PostgreSQL (no separate message broker)

**Date:** 2026-12-07 · **Status:** ACCEPTED — Owner approved 2026-12-07

## Context
Sync from Jisr/ClickUp/Drive/biometric, alerts, PDF generation and imports must run in the
background. Options: a broker (Redis/RabbitMQ/SQS) or tables in our PostgreSQL.

## Decision
Use a job queue inside PostgreSQL (jobs table + `FOR UPDATE SKIP LOCKED`, scheduled jobs, retries
with backoff, dead-letter state) plus an **outbox** table for domain events. Run by the `worker` binary.

## Why
- Jobs are created in the SAME transaction as the data change → no lost or phantom jobs.
- No extra infrastructure to host, secure and monitor in the Saudi region.
- Volume (hundreds of employees per tenant, tens of tenants) is far below what this handles.
- Job tables are tenant-scoped like everything else (RLS).

## Revisit when
Sustained > ~50 jobs/second or a need for cross-service streaming → new ADR (broker behind the same `jobs` interface).

## External writes are never auto-retried (from claude-qa review M8)
- Retries apply to reads and internal jobs only.
- A job that writes to an external system (an external-system write, a ClickUp create or update, a Drive upload) runs at most once automatically.
- Each external write carries an idempotency key = `action_request_id` + attempt number. A second job with the same key is refused. A human re-run creates a new attempt number.
- The parameter hash is used ONLY to warn at preview ("an identical action ran on <date>"). It never blocks a legitimate repeat.
- After a timeout or a crash the action goes to `OUTCOME_UNKNOWN`. The worker then runs a read-back reconcile. Only a human may re-run the action.
- Cross-tenant claiming follows ADR-0002 A1.3 (`jobs_claim`).
