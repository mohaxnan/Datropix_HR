# AREA — backend/bins/api (ADR-0014 change map)

Owner: **claude-backend** · second reviewer: **claude-qa** (team/OWNERSHIP.md) · bible: ADR-0005 (one public API, one error
format, contract mechanism), architecture/module-boundaries.md (bins = layer 4: wiring), CONSTRAINTS §6.
Human intro: [README.md](README.md). Contract: [`contracts/openapi.yaml`](../../../contracts/openapi.yaml).

## 1. Purpose
The Axum HTTP server: the ONE public API used by web, mobile and integrations. It wires routes (each registered with its
OpenAPI operation), the shared middleware (request id, access log, panic → 500), the safe extractors and the standard
error body. Business rules live in module crates, not here.

## 2. Entry points / public interface
| Item | Where | Notes |
|------|-------|-------|
| `main` | `src/main.rs` | config → logging → bind → lazy `app_user` pool → `serve` until signal → close pool (5 s bound) |
| `ApiConfig` (`API_BIND_ADDR`, `DATABASE_URL` required) | `src/config.rs` | `Debug` never prints the URL |
| `build_router(database)`, `build_router_with_access(database, access)` | `src/lib.rs` | all routes + middleware; `build_router` uses the deny-all permission check |
| `routes::documented()`, `routes::router()`, `routes::router_with_access()`, `routes::finish()`, `routes::finish_with_access()`, `AppState {openapi, database, access}` | `src/routes.rs` | routes ONLY via `OpenApiRouter::routes(routes!(handler))`; runtime guard: undocumented route → 500 |
| `Authenticated`, `Meta` | `src/auth.rs` | `Authenticated` = the `access::Principal` request extension (inserted by the session middleware of T-0093; absent → 401, never built from request input); `Meta` = audit request id |
| `/v1/tenancy/company-profile` (GET, PUT), `/v1/tenancy/legal-entities` (GET, POST), `/v1/tenancy/legal-entities/{legal_entity_id}` (GET, PUT), `/v1/tenancy/settings` (GET, PATCH), `/v1/tenancy/feature-flags` (GET) | `src/routes/tenancy.rs` | thin: call the `tenancy` crate (permission + audit live there) (T-0092) |
| `/v1/audit/events` (GET) | `src/routes/audit.rs` | calls `audit::list` (T-0092) |
| `GET /health` (`getHealth`) | `src/routes/health.rs` | 200 `{status, version, database}`; 503 SERVICE_UNAVAILABLE when `Database::ping` fails (T-0035) |
| `GET /openapi.json` (`getOpenApiDocument`), `ApiDoc`, `document()` | `src/openapi.rs` | generated doc; the `dump-openapi` bin (`src/bin/dump-openapi.rs`) prints it for the drift check |
| `ApiJson` (body in + out), `ApiPath`, `ApiQuery` | `src/extract.rs` | the only extractors; reject in the standard format, never echo input or client keys (T-0025) |
| `ApiError`, `ErrorResponse`, `ErrorBody`, 404/405 fallbacks | `src/error.rs` | the ONE error body, with `request_id` |
| `middleware::apply`, `REQUEST_ID_HEADER` | `src/middleware.rs` | `x-request-id` in/out, access log with the route TEMPLATE only, panic → 500 |
| `server::serve`, `ShutdownOutcome` | `src/server.rs` | graceful stop with a grace period |

## 3. Invariants (what must never break)
| # | Invariant | Guarded by |
|---|-----------|------------|
| 1 | Every served route is in `/openapi.json` (no undocumented route) | `tests/routes.rs::an_undocumented_route_fails_instead_of_being_served`, `…::every_documented_operation_is_served`, `…::head_is_covered_by_get`; clippy `disallowed-methods`: `Router::route|route_service|nest_service`, the `OpenApiRouter` pass-throughs, and every `fallback`/`fallback_service`/`method_not_allowed_fallback` (a fallback is NOT wrapped by the runtime guard; the one commented `#[allow]` is `routes::finish` for the standard 404/405; negative run recorded in T-0031 review fixes) |
| 2 | The served document equals the dumped one and the contract | `tests/routes.rs::served_document_equals_the_dumped_document`, `tests/http.rs::serves_the_generated_openapi_document`; `npm --prefix contracts/tools run check` |
| 3 | Every error (404, 405, panic, extractor, handler) uses the one error format with request_id | `tests/http.rs::unknown_path_uses_the_standard_error_format`, `…::wrong_method_uses_the_standard_error_format`, `…::handler_panic_becomes_a_500_in_the_standard_format`, all of `tests/extract.rs` |
| 4 | Rejections never echo the received value or a client-chosen key (map keys included) | `tests/extract.rs::wrong_json_type_names_the_field_not_the_value`, `…::unknown_client_key_is_never_echoed`, `…::bad_value_under_a_map_key_names_the_map_not_the_key`, `…::errors_inside_a_map_value_stop_at_the_map`, `…::bad_path_parameter_names_the_parameter_not_the_value`, `…::bad_query_value_is_rejected_without_echo`; `src/extract.rs::tests::safe_field_paths` |
| 5 | Code cannot use axum's `Json` / `Path` / `Query` | clippy `disallowed-types` (`backend/clippy.toml`); negative run recorded in T-0025 |
| 6 | Logs carry the request_id and never personal data or rejected input (any level) | `tests/logging.rs::every_request_log_line_has_the_request_id_and_no_personal_data`, `tests/logging_trace.rs::rejected_input_never_reaches_logs_even_at_trace` |
| 7 | Unsafe client request IDs are replaced | `tests/http.rs::echoes_a_safe_client_request_id_and_replaces_an_unsafe_one`, `…::generates_a_request_id_when_none_is_sent` |
| 8 | `/health` = 200 only when the DB answers; 503 otherwise, without host/role/db name; app_user, no tenant | `tests/health.rs::health_is_200_when_the_database_answers`, `…::health_turns_503_when_the_database_goes_away`, `…::health_is_503_when_the_database_is_unreachable` |
| 9 | Config errors / `Debug` never print the DB URL; the api refuses to start (fast, before binding) without `DATABASE_URL` in every APP_ENV | `src/config.rs::tests::database_url_is_required_and_never_printed`, `…::default_and_custom_bind_addr`, `tests/startup_config.rs::missing_database_url_stops_the_api_before_it_listens`, `…::an_invalid_database_url_is_rejected_without_echoing_it`; CI smoke step (`database: OK` on the CI Postgres) |
| 10 | Graceful shutdown, bounded by the grace period | `tests/shutdown.rs::serves_requests_then_stops_gracefully_on_signal`, `…::gives_up_after_the_grace_period_when_a_connection_stays_busy` |
| 11 | No SQL and no business logic in handlers (they call module crates; tenant SQL only via `db::TenantTx`) | manual check at review (+ db crate `tests/sql_text_scan.rs`) |
| 12 | Every `/v1/` endpoint needs a principal (401) and its permission (403, deny-all by default); another tenant's record is a 404 | `tests/tenancy_api.rs::every_endpoint_needs_authentication`, `…::the_deny_all_default_forbids_every_endpoint`, `…::company_admin_flow_is_audited_isolated_and_logs_no_values` |

## 4. How to change X safely
**Add an endpoint.** (1) Write it in `contracts/openapi.yaml` FIRST (hot-spot lock; operationId, `default` ErrorResponse,
`/v1/...` path). (2) `npm --prefix contracts/tools run generate`. (3) Handler with `#[utoipa::path(...)]` incl.
`(status = "default", body = ErrorResponse)`; extract ONLY with `ApiJson`/`ApiPath`/`ApiQuery` (body types derive
`Deserialize + ToSchema`); return `Result<ApiJson<_>, ApiError>`. (4) Register it in `routes::documented()` with
`.routes(routes!(handler))`; new schemas into `ApiDoc` `components`. (5) `npm --prefix contracts/tools run ci` + tests
(happy path, each error, no echo).

**Add middleware.** Add the layer in `src/middleware.rs` `apply` (keep the order documented there). Never log the URI
query, headers or body; log the route template. Run `tests/logging*.rs` and `tests/http.rs`.

**Add a setting.** Add it to `ApiConfig::from_env` with a `ConfigError` that names the variable only; append to the root
`.env.example`; unit test with a `HashMap` env.

**Change `/health`.** Contract first (monitoring and web T-0026 read it; the field name `database` is what the web reads);
keep the 503 body free of connection details. `/health` turns 503 during a DB outage, so it is the **readiness** probe
(take the instance out of the load balancer), never the **liveness** probe (a DB blip would restart every api instance:
restart storm). Liveness = a TCP check on the port. Tell claude-devops (T-0014) when this changes.

**Add a route fallback.** Don't. Fallbacks bypass the undocumented-route guard; clippy forbids them outside `routes::finish`.

## 5. Guarding tests
`cargo test -p api` (`tests/health.rs` needs Postgres: local compose or `TEST_DATABASE_ADMIN_URL`) ·
`cargo clippy --workspace --all-targets --all-features -- -D warnings` (route and extractor lints) ·
`npm --prefix contracts/tools run ci` (drift check). Log-capture tests sit in their own files (own process).

## 6. Dependents
- `contracts/` drift check runs the `dump-openapi` bin; `packages/api-client` is generated from the contract it matches.
- Web (`web/`, claude-web: T-0026 health indicator) and later mobile call this API.
- Operators / monitoring: `/health` status codes, `x-request-id`, JSON access log (T-0014 staging).
- Phase 2 module crates plug their routes in here.
