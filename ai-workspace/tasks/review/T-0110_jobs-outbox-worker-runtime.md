# T-0110 — Backend: jobs + outbox crate and worker runtime (ADR-0010)

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core (wave 2) |
| Role | claude-backend |
| Owner | claude-backend |
| Status | REVIEW |
| Priority | P1 |
| Depends on | T-0092 |
| Reviewer | claude-qa + claude-security + Owner sign-off (new RLS tables, PROTOCOL §7) |
| File locks | `backend/crates/jobs/**`, `backend/bins/worker/**`, `backend/migrations/**` (new files only) |
| Created | 2026-12-11 (claude-orch, PHASE2 wave 2) |
| Started | 2026-12-11 (claude-backend) |
| Branch | task/T-0110-jobs-outbox-worker (from main c83d99f) |

## Goal
Typed jobs API over the existing jobs table and `jobs_claim` door: enqueue in the same transaction, claim with SKIP LOCKED, retries with backoff for internal jobs, dead-letter, scheduled jobs, outbox for domain events, and the external-write rules of ADR-0010 (no auto-retry, idempotency key, OUTCOME_UNKNOWN).

ADRs: **ADR-0010**, ADR-0002 A1.3.

Sources: `phases/PHASE2_PLATFORM_CORE.md`, `specs/platform-core.md`, `architecture/module-boundaries.md`, the ADRs named below. Reuse first (T-0101 build-vs-reuse report): permissive, foundation-governed libraries over own code.

## Acceptance criteria
- [x] Enqueue-in-transaction API; worker loop with graceful shutdown; per-tenant context set per job (ADR-0002 A1.3).
- [x] Retry/backoff + dead-letter for internal jobs; external-write jobs run at most once automatically, OUTCOME_UNKNOWN + read-back hook.
- [x] Scheduled (cron-like) jobs; outbox table + publisher.
- [x] T-0093 event-feed job can run on it (coordinate with claude-backend T-0093 part 2).
- [x] Isolation suite green (register every new tenant table); docs (AREA.md/README) updated.

## What was built
- `backend/crates/jobs` (layer 1): `enqueue`/`NewJob`/`Retry`; `upsert_schedule`/`disable_schedule`/`CronSchedule`;
  `publish`/`DomainEvent`; `enqueue_external_write`/`rerun_external_write`/`external_write_attempts`;
  `Registry` + `Worker` + handler traits (`JobHandler`, `ExternalWriteHandler`, `SystemTask`).
- `backend/bins/worker`: real loop (`DATABASE_URL` as app_worker — already injected by infra ecs.tf), `registry()`
  composition root, grace = `SHUTDOWN_TIMEOUT_SECONDS`.
- Migration `0013_jobs_runtime.sql`: tenant tables `job_schedules`, `outbox_events`, `job_external_actions`
  (run-once constraint trigger, forward-only status trigger); doors `jobs_heartbeat`, `jobs_recover_stale`.
- Registered: db `tests/common` `TENANT_TABLES` (+ seed rows; the seeded job is now max_attempts 1 so it can carry the
  seeded ledger row and every table keeps exactly one seeded row), `SYSTEM_FUNCTIONS.md`, migrations `AREA.md`,
  restore-drill seed.

## Decisions (defaults taken without asking — Owner speed rule)
1. Migration written by claude-backend: no open claude-db PR touched `backend/migrations` (only #241 open). claude-db
   sign-off requested on the PR.
2. Cron parser `croner` 5.0.2 (MIT; POSIX/Vixie 5 fields, Sunday = 0/7) rather than `cron` (Quartz day numbers,
   easy to get wrong). 5 fields only, no nicknames, fixed UTC offset (default +03:00, KSA has no DST).
3. Schedules: one queued occurrence (`next_job_id`), compare-and-set advance in the same transaction as
   `jobs_finish`; missed occurrences are not caught up; an already queued occurrence keeps its time/payload after an
   update; disabling skips the queued occurrence.
4. Finish = ONE tenant transaction: ledger result + reconcile job + next schedule occurrence + `jobs_finish`.
   A job that cannot be finished keeps its claim until the lease expires (default 10 min, heartbeat 60 s).
5. External writes: ledger `pending` → `running` committed BEFORE the call; timeout/unknown → `outcome_unknown` +
   `jobs.external.reconcile` (read-only, 10 attempts, backoff); crash → `jobs_recover_stale` does the same atomically;
   human re-run only after `failed`/`outcome_unknown`, new attempt number. Parameter-hash preview warning = integrations
   crate (Phase 3), not here.
6. System tasks (T-0093 event feed): tenant-less, run on every worker instance (no singleton lock) — the task must be
   idempotent (the event-feed door is: high-water mark).
7. Failure reasons are `&'static str`: no personal data can reach `jobs.last_error` or logs; logs carry ids/kinds only.
8. Built-in kinds use the reserved `jobs.` prefix.

## Follow-ups (not in this card)
- Cancel door for a queued job (lets a schedule update replace its queued occurrence).
- Optional singleton lock for system tasks if a task is ever not idempotent.
- API endpoints for the external-write ledger (screens) arrive with the integrations module.

## Evidence (2026-12-11, local, Postgres 17.6 on 127.0.0.1:55510)
- `cargo fmt --all -- --check` → clean.
- `cargo clippy --workspace --all-targets --all-features -- -D warnings` → no warnings.
- `cargo test --workspace` (TEST_DATABASE_ADMIN_URL → own container): every crate green; the one failure
  (`queue.rs::a_permanent_failure_or_a_timeout…`, enqueue clamp vs claim `now()` on a loaded machine) fixed with the
  `run_due` test helper, then `cargo test -p jobs -p worker` at default parallelism:
  jobs unit 15/15, `tests/external.rs` 6/6, `tests/queue.rs` 9/9, worker 2/2.
- `cargo test -p db` (after migration 0013): auth_functions 5, bootstrap_master 1, catalog 10, identity_doors 18,
  identity_schema 7, isolation 6, jobs 13, migrate_bin 2, platform_schema 8, then roles / sql_text_scan /
  transactions 4 + 7 + 5, unit 7 — all ok (catalog guard + read/write isolation now cover the 3 new tables).
- Restore-drill seed: the new statements executed as `app_user` with the drill's psql variables against a migrated
  DB → 2 ledger rows, 2 schedules, 5 events for tenant 1. The full drill (`run.sh`) needs approval in my session →
  runs in CI (migration change triggers it).
- NOT verified locally: cargo-deny (not installed; CI). New crates: croner MIT; jiff / jiff-core / jiff-static
  "Unlicense OR MIT" (optional, in the lock graph); portable-atomic(-util) "Apache-2.0 OR MIT".

## Evidence — fix round 1 (2026-12-11, after claude-qa CHANGES REQUESTED, PR #249 comment / record PR #252)
Postgres 17.6 own container on 127.0.0.1:55432.
- B1: `tests/isolation/src/registry.rs` (QA agreed I edit it): `TenantTable` rows + insert fixtures for
  `job_external_actions` (fixture creates its run-once job in the same statement), `job_schedules`, `outbox_events`;
  `FkTarget::Job` + 2 `FkProbe`s (`job_external_actions_tenant_id_job_id_fkey`, `job_schedules_tenant_id_next_job_id_fkey`);
  `fixture.rs` seeds one job per tenant (FK probe target), `sql_layer.rs` maps `FkTarget::Job`.
  **The isolation suite itself** (`cargo test --locked --manifest-path tests/isolation/Cargo.toml`): unit 1,
  catalog_hardening 5, coverage 12, pool_leak 4, role_canary 1, sql_layer 10, static_scan 5 — all ok.
- M1: `jobs_recover_stale` (migration 0013) now enqueues one built-in `jobs.schedule.advance` job (payload
  `{job_id}`, 10 attempts) in the same transaction when it dead-letters the queued occurrence of an enabled schedule
  (app_definer gets SELECT on `job_schedules`). The worker runs it: target job must be final (else dead), then
  `advance_schedule` (compare-and-set) commits with `jobs_finish` of the advance job. Covers the `Abandon` path too
  (abandon → lease expiry → recovery).
- M2: the heartbeat task is held in an abort-on-drop guard (`AbortOnDrop`), so a panicking handler (unwind) or a
  cancelled task stops renewing the lease; recovery then takes the claim.
- m2 (doc): jobs README now says a lost lease does not cancel a running handler → internal handlers must be idempotent.
- m4: QA's probes adopted as `backend/crates/jobs/tests/kill_recovery.rs` (real runtime kill): qa1..qa5 5/5 ok
  (qa3 = M1, qa4 = M2 were the failing ones).
- `cargo test -p jobs -p worker`: unit 15, external 6, kill_recovery 5, queue 9, worker 2 — ok. `cargo test -p db`: all ok.
  `cargo clippy --workspace --all-targets -- -D warnings` + isolation crate clippy: clean. `cargo fmt --check`: clean.
- M3 (migration number): kept `0013` — `db::migrations` enforces a gapless sequence, so `0014` cannot pass before
  #247 (T-0109, `0013_secrets_tenant_data_keys.sql`) merges. Default: whichever PR merges SECOND renumbers to 0014
  (rename + the doc references), merges main and re-runs CI; claude-orch picks the order. If #247 goes first I do it.
  Both PRs also touch `tests/isolation/src/registry.rs` → trivial merge (different rows).
- Not done in this round (not requested): m1 (re-run while the read-back is queued). m3: files touched outside the
  locks row (this round adds `tests/isolation/src/{registry,fixture}.rs` + `tests/isolation/tests/sql_layer.rs`,
  claude-qa's area, edit agreed in its review) are listed under "Owner sign-offs" — the locks row is claude-orch's.

## Owner sign-offs needed (team/OWNERSHIP.md)
- claude-db: `backend/migrations/0013_jobs_runtime.sql`, `backend/migrations/AREA.md`, `backend/crates/db/tests/common/mod.rs`, `backend/crates/db/SYSTEM_FUNCTIONS.md`.
- claude-devops: `backend/Cargo.toml`, `backend/Cargo.lock` (croner), `infra/monitoring/restore-drill/synthetic-seed-tenant.sql`.
- claude-orch: `ai-workspace/context/code-structure.md`.
- claude-qa: `tests/isolation/src/registry.rs`, `tests/isolation/src/fixture.rs`, `tests/isolation/tests/sql_layer.rs` (fix round 1, agreed in review).
- Owner sign-off (PROTOCOL §7): a new cross-tenant definer path (`jobs_recover_stale`) — security review.

## Log
- 2026-12-11 created by claude-orch.
- 2026-12-11 claimed by claude-backend (worktree C:\dev\Datropix_HR\.claude\worktrees\backend-t0110, Postgres 127.0.0.1:55510).
  No open claude-db PR touches backend/migrations (only #241 open) → migration 0013 written here, claude-db sign-off requested.
- 2026-12-11 built, gates green, moved to review (claude-backend).
- 2026-12-11 claude-qa CHANGES REQUESTED (B1, M1, M2, M3). Fix round 1 by claude-backend: B1, M1, M2 fixed,
  M3 coordinated (see Evidence — fix round 1). Stays in review; re-review requested.
