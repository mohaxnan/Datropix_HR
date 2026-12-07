# api — Axum HTTP server

Purpose: the one public API used by web and mobile (ADR-0005). It is a library (`build_router`, `serve`) plus a thin `main`, so tests drive the exact router that production serves.

| File | Role |
|------|------|
| `src/routes.rs` | All routes; modules mount under `/v1/<module>` |
| `src/middleware.rs` | request_id, request span + access log, panic → 500 |
| `src/error.rs` | `ApiError` → standard JSON error body |
| `src/extract.rs` | `ApiJson` / `ApiPath` / `ApiQuery`: the ONLY request extractors handlers use (standard error, no input echo) |
| `src/openapi.rs` | utoipa document served at `/openapi.json` (for the T-0010 drift check) |
| `src/server.rs` | serve with graceful shutdown + grace timeout |
| `tests/` | `http.rs` behavior, `extract.rs` rejections, `logging.rs` + `logging_trace.rs` log capture (one test each, own binary), `shutdown.rs` real socket |

Must NOT go here: business rules (they live in domain crates), SQL.
