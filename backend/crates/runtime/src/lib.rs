//! Layer 0 process runtime (architecture/module-boundaries.md, orchestrator decision PR #6).
//!
//! Everything a PROCESS needs to start and stop: configuration from the environment, the
//! JSON logger with PII redaction, and the shutdown signal. Used ONLY by `bins/*` (and later
//! infrastructure crates such as `db`). Domain and platform crates must not depend on it:
//! they use `kernel` types and emit `tracing` events, nothing more.

pub mod config;
pub mod shutdown;
pub mod telemetry;
