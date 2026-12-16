# api — Axum HTTP server

Change map (entry points, invariants, how to change safely, guarding tests): [AREA.md](AREA.md).

Purpose: the one public API used by web and mobile (ADR-0005). It is a library (`build_router`, `serve`) plus a thin `main`, so tests drive the exact router that production serves.

| File | Role |
|------|------|
| `src/routes.rs` | All routes, registered ONLY with `.routes(routes!(handler))` on the `OpenApiRouter` in `documented()` (so every route is in `/openapi.json`, T-0031); modules mount under `/v1/<module>` |
| `src/middleware.rs` | request_id, request span + access log, panic → 500 |
| `src/error.rs` | `ApiError` → standard JSON error body |
| `src/extract.rs` | `ApiJson` / `ApiPath` / `ApiQuery`: the ONLY request extractors handlers use (standard error, no input echo) |
| `src/openapi.rs` | `ApiDoc` (info, shared schemas, tags) + `document()` = ApiDoc + registered routes, served at `/openapi.json` (for the T-0010 drift check) |
| `src/server.rs` | serve with graceful shutdown + grace timeout |
| `ops/` | Read-only queries an operator runs by hand (how: in the file's header); the server never runs them. `builtin_request_facts.sql` (T-0188): built-in approval requests whose facts are not those of their record |
| `tests/` | `http.rs` behavior, `routes.rs` route ⇔ document guard, `extract.rs` rejections, `logging.rs` + `logging_trace.rs` log capture (one test each, own binary), `shutdown.rs` real socket |

Must NOT go here: business rules (they live in domain crates), SQL.
