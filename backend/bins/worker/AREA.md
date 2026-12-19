# AREA — backend/bins/worker (ADR-0014 change map)

Owner: **claude-backend** · second reviewer: **claude-qa** (team/OWNERSHIP.md) · bible: ADR-0010 (Postgres job queue only),
architecture/module-boundaries.md (bins are layer 4: wiring only).
Human intro: [README.md](README.md).

## 1. Purpose
The background worker process: wires every module's job handlers into the `jobs` crate's `Worker` (T-0110) and runs
it until a shutdown signal.

## 2. Entry points / public interface
| Item | Where | Notes |
|------|-------|-------|
| `main` | `src/main.rs` | `WorkerProcessConfig` → `runtime::telemetry::init` → lazy pool → `jobs::Worker::run(shutdown_signal)` → close pool → exit 0 |
| `registry()` | `src/main.rs` | composition root: modules register job kinds, external writes, subscriptions, system tasks (today: built-ins + `approvals.step.timeout`, T-0113). The decision jobs of the request kinds are subscribed from `approvals::kinds::decision_jobs()` (T-0234); each module's handler is still registered here by hand (own ports) |
| `WorkerProcessConfig` | `src/config.rs` | `RuntimeConfig` + `DATABASE_URL` (required; role `app_worker` — the deploy injects the worker's own secret, infra/modules/platform/ecs.tf) |
| Environment | root `.env.example` (T-0008 + T-0035 blocks) | `APP_ENV`, `LOG_LEVEL`, `SHUTDOWN_TIMEOUT_SECONDS` (= job grace period), `DATABASE_URL` |

## 3. Invariants (what must never break)
| # | Invariant | Guarded by |
|---|-----------|------------|
| 1 | A config or logging error before the logger runs goes to stderr WITHOUT the value, exit code 1 | `src/config.rs::tests::*` (URL never in Debug), `runtime` `src/config.rs::tests::errors_name_the_variable_but_not_the_value`; exit path: manual check |
| 2 | No business logic in the bin: it only wires crates (layer 4) | manual check at review |
| 3 | Jobs only through the Postgres queue (no Redis/SQS/Kafka, ADR-0010) | manual check: `Cargo.toml` dependencies |
| 4 | Jobs are claimed across tenants by the definer door and run inside a `TenantTx` of their own tenant | `backend/crates/jobs/tests/queue.rs::each_job_runs_in_its_own_tenants_context` |
| 5 | Shutdown: stop claiming, let running jobs finish within `SHUTDOWN_TIMEOUT_SECONDS` | `backend/crates/jobs/tests/queue.rs::shutdown_stops_claiming_and_lets_the_running_job_finish` |

## 4. How to change X safely
**Register a module's work.** Add it in `registry()` (see `../../crates/jobs/AREA.md` §4: job kind, external write,
subscription, system task). A registration error stops the worker at start (exit 1, logged), never at run time.

**Add a worker setting.** As in `../../crates/runtime/AREA.md` "Add a configuration variable" (in `src/config.rs`;
new variable → root `.env.example` the same day).

## 5. Guarding tests
`src/config.rs` unit tests; behavior of the loop in `backend/crates/jobs/tests/` (real PostgreSQL). The gate compiles and
lints it: `cargo clippy --workspace --all-targets --all-features -- -D warnings` (+ the release clippy line in ci.yml).

## 6. Dependents
- Operators / deployment (T-0014 staging, T-0024 production): process name, env vars, exit codes.
- Phase 2+ modules register their handlers here.
