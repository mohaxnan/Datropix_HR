# CODE STRUCTURE (living map)

Owner of this file: whoever changes the structure updates it in the same task.
Target layout: architecture/repo-structure.md · layers: architecture/module-boundaries.md.
Last updated: 2026-12-07 by claude-db (T-0009; previous: claude-backend T-0010).

## Repo root + how to run locally
- Repo: `C:\dev\Datropix_HR`. Rust toolchain pinned by root `rust-toolchain.toml` (1.100.1).
- Env vars: copy root `.env.example` to `.env` (gitignored). Every variable is documented there.
- Backend: `cd backend && cargo run -p api` → http://127.0.0.1:8080/health

## backend/ crates (what each owns)
| Crate | Layer | Owns |
|-------|-------|------|
| `crates/kernel` | 0 | PURE shared types: Money (i64 halalas), typed IDs (`typed_id!`, UUIDv7, no `Default`), CivilDate / HijriDate / CalendarSource / RecordedDate, Timestamp, PageInfo / PageRequest, RequestId / RequestContext / TenantContext, AppError / ErrorCode / FieldError, Clock (+ FakeClock with `test-util`), `Pii<T>` + pii field-name rule. No I/O, no logging setup. |
| `crates/runtime` | 0 | Process runtime, used ONLY by bins (and later infra crates like `db`): env config (`RuntimeConfig`), JSON logging + PII redaction (`telemetry`), shutdown signal. Orchestrator decision PR #6. |
| `bins/api` | top | Axum server: routes, middleware, extractors (`ApiJson`/`ApiPath`/`ApiQuery`), error rendering, `/openapi.json`, graceful shutdown; bin `dump-openapi` (prints the generated document, used by the contract check) |
| `bins/worker` | top | Job runner: `registry()` composition root + `jobs::Worker` (T-0110); `DATABASE_URL` as `app_worker` |
| `crates/db` | 0 | Infra (T-0009, claude-db): `Database` pool per runtime role, `TenantTx` (transaction-local `app.tenant_id`), `SystemTx` (definer calls), `DbError`, embedded migrations + `migrate` bin, `testing::TestDb` (feature `test-util`). Uses `runtime` for config. Details: `backend/crates/db/README.md` |
| `migrations/` | — | `NNNN_<module>_<what>.sql`, linear, never edited after merge. Roles come first from `crates/db/bootstrap/roles.sql` |
| `crates/access` | 1 | Permission seam (T-0092): `Principal` (from authentication only), `Permission` codes, `AccessControl` (+ `Caller::require` inside the tenant tx), `DenyAll` default. Roles/scopes: T-0094 |
| `crates/audit` | 1 | Append-only audit log (T-0092): `record` in the caller's `TenantTx` (changed fields only, credential deny-list), `list` with filters + keyset cursor, `security_alert.*` action category |
| `crates/identity` | 1 | Empty until T-0093 (users, sessions, MFA) |
| `crates/secrets` | 1 | Per-tenant data keys wrapped by a KEK (`LocalKek` dev/test, AWS KMS feature `aws-kms`), AES-256-GCM fields with AAD, blind index, rotation, crypto-shred; implements `audit::pii::PiiCipher` (T-0109, migration 0014) |
| `crates/jobs` | 1 | Postgres job queue (T-0110, ADR-0010): `enqueue` / `upsert_schedule` / `publish` / `enqueue_external_write` in the caller's `TenantTx`; `Registry` + `Worker` (claim SKIP LOCKED, per-tenant run, backoff, dead-letter, heartbeat, stale recovery, graceful stop, system tasks). Migration 0013 |
| `crates/tenancy` | 1 | Company profile (settings keys `company.*`), legal entities, typed settings registry (`current_settings`), feature flags (`is_enabled`); API services check permission first and audit in the same tx (T-0092) |

Domain and platform crates depend on `kernel` (and emit `tracing` events) but never on `runtime`.

## Error response format (every non-2xx response)
```json
{
  "error": {
    "code": "VALIDATION_FAILED",
    "message": "The request has invalid fields.",
    "request_id": "0193a0c4-...",
    "details": [ { "field": "iqama_expiry", "code": "MUST_BE_FUTURE" } ]
  }
}
```
| `code` | HTTP | When |
|--------|------|------|
| VALIDATION_FAILED | 400 | malformed request or invalid fields (`details` lists them) |
| UNAUTHENTICATED | 401 | no valid session |
| FORBIDDEN | 403 | not allowed |
| NOT_FOUND | 404 | unknown path or resource not visible |
| METHOD_NOT_ALLOWED | 405 | known path, wrong method |
| CONFLICT | 409 | duplicate / stale state |
| PAYLOAD_TOO_LARGE | 413 | request body over the limit (axum default 2 MiB) |
| UNSUPPORTED_MEDIA_TYPE | 415 | JSON endpoint called without `Content-Type: application/json` |
| RATE_LIMITED | 429 | too many requests |
| INTERNAL | 500 | unexpected failure (also handler panics); cause only in logs |
| SERVICE_UNAVAILABLE | 503 | dependency down / shutting down |

Rules: `code` is a stable English UPPER_SNAKE code that the UI translates (ADR-0005 rule 8).
`message` is English developer text with no personal data, and it NEVER echoes request input. `request_id`
equals the `x-request-id` response header. `details` is always present (empty when not a validation error).
Handlers return `Result<_, ApiError>` and build errors from `kernel::AppError`.

Request extractors: handlers use `api::extract::{ApiJson, ApiPath, ApiQuery}`, never axum's
`Json`/`Path`/`Query` as extractors (clippy `disallowed-types` blocks Path/Query; `axum::Json` stays OK
as a RESPONSE type). Their rejections become `VALIDATION_FAILED` / `UNSUPPORTED_MEDIA_TYPE` /
`PAYLOAD_TOO_LARGE`. `details[].field` is a schema field path (`items[0].unit_price`, `body`, `query`,
or a path parameter name), never a client-chosen key. `details[].code` is one of:
| detail code | meaning |
|-------------|---------|
| INVALID_VALUE | the value has the wrong type or format |
| INVALID_JSON | the body is not valid JSON |
| MISSING_FIELD | a required field is absent (`field` names it) |
| UNKNOWN_FIELD | an unexpected key was sent (reported on its parent, key not echoed) |

## Logging conventions
- One JSON object per line on stdout. Keys: `timestamp` (UTC RFC 3339 ms), `level`, `target`,
  `message`, `request_id`, `fields`.
- `request_id`: every line logged while handling a request carries it (from the `http_request` span).
  It is `null` only for process-level lines (startup, shutdown).
- Request IDs: the client may send `x-request-id` (1–64 chars of `[A-Za-z0-9._-]`), otherwise a UUIDv7
  is generated. It is always echoed in the response header.
- Access log: one "request completed" line per request with `method`, `route` (the route TEMPLATE,
  or `UNMATCHED`), `status` and `latency_ms`. Raw paths and query strings are never logged.
- PII: wrap personal data in `kernel::Pii<T>` (Debug/Display print `[REDACTED]`) and/or name the log
  field `pii` or `pii.<name>` (any case, always masked).
- Error text: values recorded as `&dyn Error`, and fields named `error`, `err`, `cause`, `source`,
  `reason`, `rejection`, `body` or `*_error`, have every quoted part (`"…"`, `` `…` ``) replaced by
  `[REDACTED]`. serde/axum/sqlx quote the offending input that way.
- RULE: never log an extractor, serde or sqlx error's Display under another field name. Log the error
  KIND (e.g. `code = ?ErrorCode`) instead. `ApiError` already logs only the code.
- Residual vectors the layer CANNOT catch (by design, so review for them): personal data interpolated
  into the message string; unprefixed field names (`national_id = …`); values taken out with
  `Pii::expose()` and logged; error text under a non-error field name via `%`/`?`.
- axum is built without its `tracing`/`tower-log` features, and the filter always forces
  `axum::rejection=off` (`runtime::telemetry::ALWAYS_OFF_TARGETS`), whatever `LOG_LEVEL` says.
- Level via `LOG_LEVEL` (EnvFilter syntax).

## API contract (ADR-0005 contract mechanism, T-0010)
- `contracts/openapi.yaml` (hand-written) is the source of truth. Its `info.description` holds the wire
  conventions below. Change it FIRST, then regenerate the client, then implement the server.
- The server serves its utoipa-generated document at `GET /openapi.json`; `cargo run -p api --bin dump-openapi`
  prints the same document without a server. Every route needs a `#[utoipa::path]` with a `default`
  `ErrorResponse` and is registered ONLY as `.routes(routes!(handler))` in `bins/api/src/routes.rs::documented`
  (utoipa-axum `OpenApiRouter`, T-0031): route and document entry are one registration. clippy
  `disallowed-methods` forbids `Router::route`/`route_service`/`nest_service` (and the `OpenApiRouter` pass-throughs),
  and a matched route missing from the document answers 500 at runtime. Every schema in the YAML must still be
  listed in `bins/api/src/openapi.rs` (`ApiDoc` components).
- `contracts/tools` lints the YAML, normalizes and diffs both documents, and checks the generated client is fresh.
  CI runs `npm --prefix contracts/tools run ci` (see contracts/tools/README.md).
- `packages/api-client` is GENERATED (`npm --prefix contracts/tools run generate`): types + `createApiClient`.

Wire formats (decided in T-0010):
| Kind | Schema | JSON |
|------|--------|------|
| money | `Money` | integer halalas, e.g. `150050` (= 1,500.50 SAR) |
| instant | `Timestamp` | `"2026-12-07T09:00:00.000Z"` (RFC 3339, UTC, millis, Z; other offsets accepted on input) |
| civil date | `CivilDate` | `"2027-03-01"` (`format: date`) |
| Hijri date as written | `HijriDate` | `"1448-09-23"` (same shape, pattern-checked, NOT `format: date`) |
| date from a document | `RecordedDate` | `{"gregorian": "2027-03-01", "hijri": "1448-09-23" \| null, "calendar_source": "HIJRI" \| "GREGORIAN"}` |
| list response | `PageInfo` | `{"items": [...], "page": {"has_more": bool, "next_cursor": string \| null}}`; query `limit` (1–200, default 50) + opaque `cursor` |

## Tests
- Unit tests next to the code (`#[cfg(test)]`). API integration tests: `backend/bins/api/tests/`
  (harness in `tests/common/mod.rs`: `send`, `get`, `json_body`, `capture_logs`).
- Log-capturing tests run in their own test binary (tracing caches callsite interest process-wide):
  `tests/logging.rs` (request_id + no PII) and `tests/logging_trace.rs` (TRACE, unfiltered).
- `tests/extract.rs`: every rejection kind returns the standard body and never echoes the synthetic ID.
- Time-dependent code takes a `&dyn Clock`; tests use `FakeClock`.
- DB tests: `backend/crates/db/tests/` against a REAL Postgres (`db::testing::TestDb`, one throwaway
  database per test, real `app_user`/`app_worker` logins). `tests/catalog.rs` is the CI guard for RLS,
  policies, composite keys, isolation-test coverage and `SYSTEM_FUNCTIONS.md`.

## Commands (inside backend/)
| What | Command |
|------|---------|
| build | `cargo build --workspace` |
| test | `cargo test --workspace` |
| format check | `cargo fmt --all -- --check` |
| lint | `cargo clippy --workspace --all-targets --all-features -- -D warnings` |
| run api / worker | `cargo run -p api` · `cargo run -p worker` |
| local Postgres | `docker compose -f ../infra/docker/docker-compose.yml up -d --wait` (17.6, 127.0.0.1:55432) |
| migrate | `cargo run -p db --bin migrate` (DATABASE_MIGRATOR_URL as app_migrator) |
| generate client (repo root) | `npm --prefix contracts/tools run generate` |
| contract check (repo root) | `npm --prefix contracts/tools run ci` (test + drift check + client typecheck) |

## Still to fill
- web/ folders, routing, i18n, theming (T-0011) · packages/ shared libraries
