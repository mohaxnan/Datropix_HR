# AREA — backend/bins/worker (ADR-0014 change map)

Owner: **claude-backend** · second reviewer: **claude-qa** (team/OWNERSHIP.md) · bible: ADR-0010 (Postgres job queue only),
architecture/module-boundaries.md (bins are layer 4: wiring only).
Human intro: [README.md](README.md).

## 1. Purpose
The background worker process. Today a SKELETON: it reads the runtime config, starts JSON logging, waits for a shutdown
signal and exits cleanly. The job loop (claim → run → finish on the Postgres queue, ADR-0010) arrives with the Phase 2
`jobs` platform crate.

## 2. Entry points / public interface
| Item | Where | Notes |
|------|-------|-------|
| `main` | `src/main.rs` | `RuntimeConfig` → `runtime::telemetry::init` → wait `shutdown_signal` → exit 0 |
| Environment | root `.env.example` (T-0008 block) | `APP_ENV`, `LOG_LEVEL`, `SHUTDOWN_TIMEOUT_SECONDS` |

## 3. Invariants (what must never break)
| # | Invariant | Guarded by |
|---|-----------|------------|
| 1 | A config or logging error before the logger runs goes to stderr WITHOUT the value, exit code 1 | shared reader: `runtime` `src/config.rs::tests::errors_name_the_variable_but_not_the_value`; exit path: manual check |
| 2 | No business logic in the bin: it only wires crates (layer 4) | manual check at review |
| 3 | Jobs only through the Postgres queue (no Redis/SQS/Kafka, ADR-0010) | manual check: `Cargo.toml` dependencies |
| 4 | When jobs land: claimed per tenant, payload handled inside `TenantTx` | queue side: db crate `tests/jobs.rs`; worker tests to be added with the job loop |

## 4. How to change X safely
**Add the job loop (Phase 2).** Depend on `db` (+ the `jobs` crate when it exists); build the pool with
`DbConfig::from_env(env, "DATABASE_WORKER_URL")` (role `app_worker`; add the variable to `.env.example`); claim through the
db crate's `jobs_*` functions in a `SystemTx`; run each job inside `TenantTx` for its tenant; finish with the lease token.
Stop claiming on `shutdown_signal` and let running jobs finish within `shutdown_timeout`. Add integration tests on real Postgres.

**Add a worker setting.** As in `../../crates/runtime/AREA.md` "Add a configuration variable" (worker-only settings get
a `src/config.rs` like the api's).

## 5. Guarding tests
None of its own yet (skeleton). The gate still compiles and lints it: `cargo clippy --workspace --all-targets
--all-features -- -D warnings`. Shared behavior is guarded in `runtime`.

## 6. Dependents
- Operators / deployment (T-0014 staging, T-0024 production): process name, env vars, exit codes.
- Phase 2 modules that enqueue jobs depend on the queue, not on this binary.
