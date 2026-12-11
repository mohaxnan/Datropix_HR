# jobs — layer 1: the PostgreSQL job queue (ADR-0010)

Change map (entry points, invariants, how to change safely, guarding tests): [AREA.md](AREA.md).

Purpose: background work without a broker. Jobs, schedules, outbox events and external-write attempts are rows in
tenant tables (RLS), written in the SAME transaction as the change that causes them. Card T-0110, migrations 0005 +
0013.

Producer side (any module, inside its own `db::TenantTx`):
- `enqueue(tx, NewJob)` — kind + payload (ids/codes only) + earliest start + `Retry::Never | UpTo(n)`.
- `upsert_schedule(tx, ScheduleSpec, now)` / `disable_schedule(tx, name)` — recurring jobs: 5-field cron
  (`CronSchedule`, POSIX meaning, Sunday = 0 or 7) in a fixed UTC offset (default +03:00, Saudi Arabia).
- `publish(tx, DomainEvent)` — outbox: the worker fans the event out to the subscribed job kinds, once.
- `enqueue_external_write(tx, kind, payload, action_request_id)` / `rerun_external_write(tx, action_request_id)` /
  `external_write_attempts` — ADR-0010 external writes: at most one automatic run, idempotency key
  `(action_request_id, attempt)`, `OUTCOME_UNKNOWN` + read-back, re-run by a human only.

Worker side (`bins/worker`, role `app_worker`): `Registry` (`register_job`, `register_external_write`, `subscribe`,
`register_system_task`) + `Worker::new(database, registry, WorkerConfig)` → `run(shutdown)`.
Built-in kinds: `jobs.outbox.dispatch`, `jobs.external.reconcile`, `jobs.schedule.advance` (the `jobs.`
prefix is reserved). `jobs.schedule.advance` is enqueued by stale-claim recovery when it dead-letters the
queued occurrence of an enabled schedule, so a worker crash never stops a schedule.

A handler that panics loses only its task: the heartbeat stops with it (abort on drop), the lease expires
and recovery takes the claim. A lost lease does NOT cancel a still-running handler (e.g. after a long
database outage), so an internal job can run twice at the same time: internal handlers must be idempotent.

Example (a module's service, then the worker's composition root):

```rust
let mut tx = database.begin_for_request(&context).await?;
// ... the module's own writes ...
jobs::enqueue(&mut tx, NewJob::new(KIND, json!({"employee_id": id})).retry(Retry::UpTo(5))).await?;
jobs::publish(&mut tx, DomainEvent::new(EMPLOYEE_CREATED, json!({"employee_id": id}))).await?;
tx.commit().await?;

registry.register_job(KIND, MyHandler::new(service), JobOptions::default())?;
registry.subscribe(EMPLOYEE_CREATED, KIND, Retry::UpTo(5))?;
```

Must NOT go here: business rules (handlers live in their module and are wired in `bins/worker`), personal data in
payloads or error texts (stored unencrypted, logged), any other queue technology (Redis/SQS/Kafka — ADR-0010).
