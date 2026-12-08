# AREA — backend/crates/runtime (ADR-0014 change map)

Owner: **claude-backend** · second reviewer: **claude-qa** (team/OWNERSHIP.md) · bible: architecture/module-boundaries.md
(layer 0, "runtime is used ONLY by bins" + infra crates), CONSTRAINTS §6 (logs: request_id, never PII; new env var →
`.env.example`). Human intro: [README.md](README.md).

## 1. Purpose
Process plumbing shared by the binaries (api, worker, db `migrate`): configuration from environment variables, JSON
logging with PII masking, and the shutdown signal. Module crates never depend on it; the kernel stays pure.

## 2. Entry points / public interface
| Item | Where | Notes |
|------|-------|-------|
| `EnvSource` (`ProcessEnv`, `HashMap` for tests), `read_or`, `ConfigError` | `src/config.rs` | errors name the variable, never the value |
| `RuntimeConfig` (`APP_ENV`, `LOG_LEVEL`, `SHUTDOWN_TIMEOUT_SECONDS` 1–300), `AppEnv` | `src/config.rs` | every process reads it |
| `telemetry::init(log_level)`, `build_filter`, `JsonLogLayer`, `scrub_quoted` | `src/telemetry.rs` | one JSON line per event; `pii`/`pii.*` fields masked; quoted text in error messages scrubbed; `axum::rejection` target forced off |
| `telemetry::CapturedLogs` (feature `test-util`) | `src/telemetry.rs` | capture log lines in tests |
| `shutdown::shutdown_signal()` | `src/shutdown.rs` | Ctrl-C / SIGTERM |

## 3. Invariants (what must never break)
| # | Invariant | Guarded by |
|---|-----------|------------|
| 1 | PII never reaches a log line (field names `pii`, `pii.*`, any case; values recorded later on a span too) | `src/telemetry.rs::tests::pii_never_appears_in_logs`, `…::pii_field_names_are_matched_case_insensitively`, `…::fields_recorded_later_on_a_span_are_included_and_masked` |
| 2 | Every log line has the standard keys and the request_id of its span | `src/telemetry.rs::tests::every_line_has_the_standard_keys_and_request_id_from_the_span` |
| 3 | Error text in logs never carries client input (serde messages quote it) | `src/telemetry.rs::tests::serde_error_text_never_carries_the_input`, `…::scrub_quoted_cases` |
| 4 | axum's rejection logs (they contain the request body) stay off even at TRACE | `src/telemetry.rs::tests::rejection_target_stays_off_even_when_trace_is_requested`, `bins/api/tests/logging_trace.rs::rejected_input_never_reaches_logs_even_at_trace` |
| 5 | Config errors name the variable, never the value (it may be a secret) | `src/config.rs::tests::errors_name_the_variable_but_not_the_value` |
| 6 | Defaults apply when a variable is unset or blank | `src/config.rs::tests::defaults_when_unset_or_blank`, `…::reads_values` |
| 7 | A bad log filter is a startup error, not a silent default | `src/telemetry.rs::tests::invalid_filter_is_rejected` |
| 8 | Only bins and infra crates (db) depend on runtime; never kernel or module crates | manual check: `cargo tree -i runtime` |
| 9 | The shutdown signal reacts to SIGTERM / Ctrl-C | manual check (the api's graceful stop is tested with an injected signal in `bins/api/tests/shutdown.rs`) |

## 4. How to change X safely
**Add a configuration variable.** Read it with `read_or` (or `EnvSource::get` for required ones) in the crate that needs
it (process-wide → `RuntimeConfig`; api-only → `bins/api/src/config.rs`). Return `ConfigError { name, reason }` with
fixed text. Append it to the root `.env.example` under a `--- T-XXXX ---` header the same day. Unit test with a `HashMap`.

**Add a log field / change the log format.** Edit `JsonLogLayer` in `src/telemetry.rs`. Keep the standard keys; run the
telemetry tests. A new field that may hold personal data must be named `pii.*` (it is then masked).

**Silence or raise a noisy target.** Change `build_filter`; keep `axum::rejection=off` forced last
(`rejection_target_stays_off_even_when_trace_is_requested`).

## 5. Guarding tests
`cargo test -p runtime --all-features` (unit tests in `src/`, no DB) + `bins/api/tests/logging.rs` and
`bins/api/tests/logging_trace.rs` (end to end through the api, each in its own process: tracing caches callsite interest).

## 6. Dependents
- `bins/api` (config, telemetry, shutdown), `bins/worker` (same), `crates/db` (`EnvSource`, `ConfigError`, `read_or` in
  `DbConfig::from_env`; `migrate` binary logging).
- Operators: the variable names and the JSON log shape (log shipping / monitoring, T-0014 staging).
