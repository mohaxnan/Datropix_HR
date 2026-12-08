# runtime — layer 0 process runtime (bins only)

Change map (entry points, invariants, how to change safely, guarding tests): [AREA.md](AREA.md).

Purpose: what a PROCESS needs to start and stop. Orchestrator decision (PR #6, module-boundaries.md):
used ONLY by `bins/*` (and later infrastructure crates such as `db`). Domain/platform crates never depend on it.

Public interface:
- `config`: `EnvSource`, `ProcessEnv`, `read_or`, `AppEnv`, `RuntimeConfig`, `ConfigError` (names the variable, never the value)
- `telemetry`: `init(log_level)`, `JsonLogLayer` (JSON lines, `request_id`, PII redaction), `CapturedLogs` (feature `test-util`)
- `shutdown`: `shutdown_signal()` (Ctrl+C, SIGTERM on Unix)

Must NOT go here: shared domain types (they belong in `kernel`), business logic, HTTP routing.
