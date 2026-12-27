# AREA — backend/crates/jobs (ADR-0014 change map)

Owner: **claude-backend** · second reviewer: **claude-security** (+ claude-qa) · bible: ADR-0010 (incl. "External writes
are never auto-retried"), ADR-0002 A1.3 (cross-tenant claim), architecture/module-boundaries.md (layer 1, outbox rule 4),
migrations 0005 + 0013. Human intro: [README.md](README.md).

## 1. Purpose
Queue, schedule and run background work per tenant; carry domain events between modules (outbox); run writes to
external systems at most once with a reconcilable outcome.

## 2. Entry points / public interface
| Item | Where | Notes |
|------|-------|-------|
| `enqueue`, `NewJob`, `Retry`, `MAX_PAYLOAD_BYTES` | `src/enqueue.rs` | in the caller's `TenantTx`; payload = JSON object ≤ 64 KiB; `Retry::UpTo(2..=25)` |
| `JobKind`, `EventType`, `ScheduleName`, `is_valid_name` | `src/names.rs` | same rule as the DB CHECK `^[a-z][a-z0-9_.]{0,62}$`; errors never echo the value |
| `upsert_schedule`, `disable_schedule`, `ScheduleSpec`, `CronSchedule`, `SAUDI_UTC_OFFSET_MINUTES` | `src/schedule.rs` | one queued occurrence per schedule (`next_job_id`); croner 5 (MIT), 5 fields only |
| `publish`, `DomainEvent`, `OUTBOX_DISPATCH`, `subscriber_payload` | `src/outbox.rs` | event + dispatch job in one transaction; subscribers get `{event_id, event_type, event}` |
| `enqueue_external_write`, `rerun_external_write`, `external_write_attempts`, `IdempotencyKey`, `ExternalStatus` | `src/external.rs` | ledger `job_external_actions`; duplicate key → `DuplicateIdempotencyKey`; re-run only after `Failed` / `OutcomeUnknown` |
| `operations::{start, start_new, find, begin_attempt, succeed, fail, requeue}`, `NewOperation`, `Operation`, `Started`, `OperationStatus`, `JOB_FAILED` | `src/operations.rs` | T-0244 S4 (`start_new` says whether the call created the operation: what belongs to the request is written once), table `async_operations` (0102): one queued long action per `(kind, idempotency key)`, its job in the same transaction (advisory lock against two starts at once); the same key for another subject / request / requester → `IdempotencyKeyReused` (api: 422 `idempotency_key` IDEMPOTENCY_KEY_REUSED); a job that ended without finishing its operation reads as FAILED `JOB_FAILED`; codes only, ≤ 8 KiB |
| `JobHandler`, `ExternalWriteHandler`, `SystemTask`, `JobContext`, `JobFailure`, `WriteOutcome`, `ReadBack` | `src/handler.rs` | object-safe (boxed futures); failure reasons are `&'static str` (no PII can reach `last_error`) |
| `Registry`, `JobOptions`, `Backoff` | `src/registry.rs` | `jobs.` prefix reserved; subscriptions only to registered internal kinds |
| `Worker`, `WorkerConfig`, `RecoveredClaim`, `RECONCILE` | `src/worker.rs`, `src/reconcile.rs` | claim → run under the job's tenant → finish (one tenant tx with follow-ups) → heartbeat → recovery → graceful stop |
| `JobsError` (+ `From<JobsError> for AppError`) | `src/error.rs` | conflicts → 409, not found → 404, rest → 500 |

## 3. Invariants
| # | Invariant | Guarded by |
|---|-----------|------------|
| 1 | A job / event / schedule / external attempt commits or rolls back with the caller's change | `tests/queue.rs::a_job_commits_and_rolls_back_with_the_callers_transaction` |
| 2 | Every job runs in its own tenant's context (`app.tenant_id` = job tenant) — ADR-0002 A1.3 | `tests/queue.rs::each_job_runs_in_its_own_tenants_context` |
| 3 | Internal retries back off and stop at `max_attempts` (dead-letter); permanent failures and dead jobs are never claimed again | `tests/queue.rs::a_retryable_failure_backs_off_then_dead_letters_after_max_attempts`, `…::a_permanent_failure_or_a_timeout_is_handled_without_waiting_for_attempts` |
| 4 | An external write is called at most once automatically, with key `(action_request_id, attempt)`; the same key twice is refused | `tests/external.rs::an_applied_write_runs_once_with_its_idempotency_key`, `…::a_refused_write_is_never_retried_automatically_but_a_human_can_rerun_it`, DB trigger test `…::the_database_refuses_a_retryable_external_job_and_backward_status_moves` |
| 5 | Timeout / crash during an external write → `OUTCOME_UNKNOWN` + one read-back job; the write is never repeated by the system; an inconclusive read-back leaves the decision to a human | `tests/external.rs::an_unknown_outcome_is_read_back_and_never_written_again`, `…::a_worker_crash_during_the_write_becomes_outcome_unknown_with_a_read_back`, `…::an_inconclusive_read_back_retries_and_then_leaves_the_decision_to_a_human` |
| 6 | A schedule has exactly one queued occurrence; a disabled schedule's occurrence is skipped and the chain stops | `tests/queue.rs::a_schedule_runs_on_its_cron_time_and_queues_exactly_one_next_occurrence` |
| 7 | An outbox event fans out once, even if its dispatch runs twice; only the worker marks it published | `tests/queue.rs::an_outbox_event_fans_out_once_to_its_subscribers` |
| 8 | A dead worker's claim is recovered after the lease (internal → re-queued while attempts are left); a heartbeat keeps a live one | `tests/queue.rs::a_stale_internal_claim_is_requeued_and_a_live_lease_is_kept_by_the_heartbeat`, `tests/kill_recovery.rs` (real runtime kill) |
| 8a | A scheduled occurrence dead-lettered by recovery still advances its schedule (`jobs.schedule.advance`); a panicking handler stops its heartbeat so the claim is recovered | `tests/kill_recovery.rs::qa3_…`, `qa4_…` |
| 9 | Shutdown: no new claims; running jobs finish within the grace period | `tests/queue.rs::shutdown_stops_claiming_and_lets_the_running_job_finish` |
| 10 | The new tenant tables follow ADR-0002 and are in both isolation suites | `backend/crates/db/tests/catalog.rs`, `tests/isolation.rs` (`TENANT_TABLES`) |
| 10a | One idempotency key = one operation and one job; a finished operation never changes (trigger `async_operations_forward`); a lost worker's attempt does not give a second result | `backend/crates/payroll/tests/run_operations_db.rs`, unit tests in `src/operations.rs` |
| 11 | Names, cron, retry and payload are validated before SQL; errors do not echo values | unit tests in `src/names.rs`, `src/schedule.rs`, `src/enqueue.rs` |

## 4. How to change X safely
**Add a job kind.** Pick a name `<module>.<thing>.<verb>` (not `jobs.*`). Implement `JobHandler` in the owning module,
register it in `bins/worker/src/main.rs::registry()`. `Retry::UpTo(n)` only if the work is safe to repeat. Return
`JobFailure::permanent` for anything retrying cannot fix.

**Add an external write.** Implement `ExternalWriteHandler` (write once + read-only `read_back`), register with
`register_external_write` and a timeout. Enqueue only after preview + human confirmation (CONSTRAINTS #26), with
`enqueue_external_write`. Never wrap it in a retry loop.

**Add a tenant-less periodic task (e.g. the T-0093 identity event feed).** Implement `SystemTask`; it gets the worker
pool and calls its definer doors in `begin_without_tenant()`. It runs on every worker instance: it must be safe to run
concurrently (the event-feed door skips events at or below its high-water mark).

**Change the schema.** New migration (claude-db owns `backend/migrations`), update `backend/crates/db/SYSTEM_FUNCTIONS.md`
and `TENANT_TABLES` for new tenant tables.

## 5. Guarding tests
`cargo test -p jobs` (unit + `tests/queue.rs`, `tests/external.rs`; real PostgreSQL via `db::testing::TestDb`,
`TEST_DATABASE_ADMIN_URL`), plus the db crate suites for the schema (`catalog.rs`, `isolation.rs`, `jobs.rs`).

## 6. Dependents / known limits
- `bins/worker` (composition root). Every module that enqueues, schedules or publishes.
- Limits (follow-ups on card T-0110): an already queued schedule occurrence keeps its old time/payload after an
  update; missed occurrences are not caught up; system tasks are not cluster singletons; no cancel door for queued
  jobs; the parameter-hash preview warning of ADR-0010 belongs to the integrations crate (Phase 3).
