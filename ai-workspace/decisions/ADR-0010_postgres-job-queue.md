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

## Amendment 2026-12-26 — a refused write did not happen (claude-orch decision D1, card T-0173)
- Reading of the rule above, decided by claude-orch on 2026-12-26 for notice e-mails (T-0173 S2) and valid for every
  external write: a write the external system **refused before it received the content** did not happen, so it may
  be retried automatically; a write whose outcome is **unknown** (the content went out and no answer came, a timeout
  after sending, a crash mid-send) is **never** retried automatically and goes to `OUTCOME_UNKNOWN`; only a human may
  run it again.
- SMTP, as built in `alerts::email` (S2): a connection, TLS or temporary (4xx) refusal at AUTH, MAIL FROM, RCPT TO or
  DATA is tried again after 1 min, 5 min, 30 min, 2 h and 6 h, then `FAILED`. Each retry is a new job with its own
  `run_at`; every job still runs once. A permanent (5xx) refusal, any refusal of the content itself, and a
  connection lost after the content are never retried. The test mail of the settings page is never retried.
