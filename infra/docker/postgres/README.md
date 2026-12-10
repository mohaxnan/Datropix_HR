# infra/docker/postgres — local Postgres first-start bootstrap

What lives here: the init script the LOCAL compose Postgres runs once, on an empty data volume
(`init/10-bootstrap.sh` → the four ADR-0002 roles from `backend/crates/db/bootstrap/roles.sql`, local throwaway
passwords, database `datropix` owned by `app_migrator`). Local development and CI only — staging/production never use it.

What must not live here: real passwords or secrets, real personal data, role attributes (roles come only from
`roles.sql`), schema or migrations (those are `backend/migrations/`).

- How to start/stop the database: [../README.md](../README.md)
- Change map (owner claude-db, invariants, what others rely on): [AREA.md](AREA.md)
