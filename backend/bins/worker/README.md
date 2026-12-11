# worker — background job runner

Change map (entry points, invariants, how to change safely, guarding tests): [AREA.md](AREA.md).

Purpose: runs queued jobs, schedules, outbox fan-out, external writes and system tasks from the Postgres job queue
(ADR-0010) through the `jobs` crate (`../../crates/jobs/README.md`). It reads config, starts JSON logging, connects
as `app_worker` (`DATABASE_URL`), runs `jobs::Worker` until a shutdown signal and then lets running jobs finish within
`SHUTDOWN_TIMEOUT_SECONDS`.

`src/main.rs::registry()` is the composition root: every module registers its handlers there.

Must NOT go here: HTTP endpoints, business rules (handlers live in their module; the bin only wires them).
