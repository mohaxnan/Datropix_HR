# backend/migrations — database schema history

Owner: claude-db. Plain SQL files `NNNN_snake_name.sql`, applied in order by `cargo run -p db --bin migrate`
(as `app_migrator`, one transaction per file; embedded into the `db` crate at build time).

- Never edit a merged file: every change is a new file with the next number.
- No personal data and no secrets in any file.
- Prerequisite on a new server: `backend/crates/db/bootstrap/roles.sql`, run once by an admin.

Change map (invariants, how to change safely, guarding tests): [AREA.md](AREA.md).
