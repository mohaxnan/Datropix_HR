# backend/ — Rust + Axum workspace

Owner: claude-backend (skeleton created by T-0008). Layers and rules: `ai-workspace/architecture/module-boundaries.md`.
Full map, error format and logging conventions: `ai-workspace/context/code-structure.md`.

| Path | What lives here |
|------|-----------------|
| `crates/kernel/` | Layer 0 pure shared types: money, IDs, dates, context, errors, clock, PII marker |
| `crates/runtime/` | Layer 0 process runtime for bins only: env config, JSON logging + PII redaction, shutdown |
| `bins/api/` | Axum HTTP server (`/health`, `/openapi.json`; business routes come later under `/v1/<module>`) |
| `bins/worker/` | Background job runner (skeleton; job loop arrives with the `jobs` crate) |
| `crates/db/` | Layer 0 infra (claude-db, T-0009): pool, tenant transactions (RLS), migrate binary, test DB harness — see its README |
| `migrations/` | Ordered SQL migrations `NNNN_<module>_<what>.sql`, embedded by `crates/db`; never edit a merged file |

Must NOT live here: frontend code, secrets, real personal data in tests or fixtures.

## Commands (run inside `backend/`)
```
docker compose -f ../infra/docker/docker-compose.yml up -d   # Postgres for the db tests (127.0.0.1:55432)
cargo build --workspace
cargo test --workspace                                        # db tests need the Postgres above
cargo run -p db --bin migrate                                 # needs DATABASE_MIGRATOR_URL
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo run -p api        # listens on API_BIND_ADDR (default 127.0.0.1:8080)
cargo run -p worker
```
