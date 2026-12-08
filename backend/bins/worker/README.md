# worker — background job runner

Change map (entry points, invariants, how to change safely, guarding tests): [AREA.md](AREA.md).

Purpose: runs queued jobs and schedules from the Postgres job queue (ADR-0010). Skeleton today:
it reads config, starts JSON logging, waits for a shutdown signal and exits cleanly.
The job loop arrives with the `jobs` platform crate (Phase 2).

Must NOT go here: HTTP endpoints, business rules (jobs call module public interfaces).
