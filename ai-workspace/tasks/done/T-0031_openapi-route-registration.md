# T-0031 — OpenAPI follow-ups from the T-0010 review

| Field | Value |
|-------|-------|
| Phase | Phase 1 |
| Role | claude-backend |
| Owner | claude-backend |
| Status | DONE |
| Started | 2026-12-08 |
| Branch | task/T-0031-openapi-route-registration (T-0009 is merged: the branch is now 2 commits on top of main) |
| Priority | P1 (must land before the first `/v1` endpoint) |
| Depends on | T-0010 |
| Reviewer | claude-qa · claude-web (contract consumer) |
| Created | 2026-12-07 (from reports/reviews/2026-12-07_T-0010_review.md) |

## Goal
Close the drift-check hole found by claude-qa: a route added to the router but not to the server OpenAPI doc passes the check today.

## Files / areas locked
- backend/bins/api/**, contracts/**, packages/api-client/**
- backend/crates/kernel/src/{dates,pagination,openapi}.rs (Hijri range + PageInfo invariant live there; added at claim, no other card holds kernel)
- backend/Cargo.toml + backend/Cargo.lock (new dependency utoipa-axum; hot spot, no other active card holds it) · backend/clippy.toml (route lint)
- backend/crates/kernel/Cargo.toml (regex dev-dependency) · ai-workspace/context/code-structure.md (route rule) ·
  ai-workspace/tasks/done/T-0010_openapi-contract.md (text fix, AC5)

## Acceptance criteria
- [x] Routes are registered through `utoipa_axum::router::OpenApiRouter` (or equivalent) so a route cannot exist without being in /openapi.json; a test proves an undocumented route fails CI
- [x] Hijri pattern in the contract matches the server's range (no 1601–1699 mismatch)
- [x] Contract lint catches enum without `type` and `integer` with `format: double` (tests)
- [x] Server rejects a missing required `hijri` key; `PageInfo` cannot be built with `has_more: true` and an empty `next_cursor` (constructor + test)
- [x] T-0010 card text about root package.json corrected

## Decisions (taken by claude-backend, Owner asked for speed: sensible defaults, recorded here)
- D1 Registration: `utoipa-axum` 0.3.0 `OpenApiRouter` (same author as utoipa, depends on utoipa 6 + axum 0.8; checked that it
  enables NO extra axum features: `cargo tree -e features -i axum` = http1, json, matched-path, query, tokio). Routes are
  added ONLY by `.routes(routes!(handler))` in `api::routes::documented()`; `ApiDoc` keeps info/components/tags, paths come
  from the router. `/openapi.json` serves the document built by the router (shared `AppState.openapi`).
- D2 Two guards (belt and braces): (a) clippy `disallowed-methods` on `Router::route|route_service|nest_service` and the
  `OpenApiRouter` pass-throughs (compile time, CI clippy step); (b) runtime `route_layer` guard: a matched route whose
  (method, template) is not in the document answers 500 INTERNAL + error log `route is not in the OpenAPI document`
  (route template only, no request data). HEAD counts as GET.
- D3 Hijri: the server range stays 1300–1600; the pattern was tightened to `^(1[3-5][0-9]{2}|1600)-…` (contract + kernel).
- D4 `PageInfo::more` returns `Result<_, InvalidCursor>` and refuses any cursor `PageRequest` would refuse on the way back
  (empty, >512, non base64url), not just the empty string. Fields private + getters.
- D5 Lint: enum needs an explicit `type`; `format: float|double|decimal` banned on any schema; integer formats limited to int32/int64.
- New crates: `utoipa-axum` 0.3.0 (runtime, small binding crate), `regex` 1 (kernel DEV-dependency only, for the pattern test).

## Evidence
Branch `task/T-0031-openapi-route-registration`, stacked on `origin/task/T-0009-db-migrations` (T-0009 approved, not yet on
main; rebase onto main after it merges). Windows 11, Rust 1.100, Node 24, own test Postgres container `dtx-backend-pg`
(127.0.0.1:55482, `TEST_DATABASE_ADMIN_URL` via `cargo --config env.…`).
- AC1 registration: `bins/api/tests/routes.rs`
  - `an_undocumented_route_fails_instead_of_being_served` → a route added with `OpenApiRouter::route` answers 500 INTERNAL
    (documented `/health` on the same router still 200).
  - `every_documented_operation_is_served`, `served_document_equals_the_dumped_document`, `head_is_covered_by_get`.
  - Negative lint run: removing the `#[allow]` in that test → `error: use of a disallowed method
    utoipa_axum::router::OpenApiRouter::route --> bins\api\tests\routes.rs:15:44`; and the existing probe routers in
    extract.rs / logging_trace.rs / http.rs / shutdown.rs were flagged (`axum::routing::Router::route`) until given an
    explicit, commented `#![allow]` (test-only probe routers, not API routes).
- AC2 Hijri: kernel test `dates::tests::hijri_pattern_and_parser_accept_exactly_the_same_values` (every year 1000–1999, months
  00–13, days 00–32, bad shapes: pattern ⇔ parser agree). Drift check compares the YAML pattern with the kernel constant.
- AC3 lint: `contracts/tools/test/lint.test.mjs` "floats hidden behind integer or a format are rejected (T-0031)" and
  "an enum without a type is rejected (T-0031)".
- AC4: `dates::tests::recorded_date_requires_the_hijri_key` (missing key → `missing field \`hijri\``);
  `pagination::tests::page_info_never_has_more_without_a_usable_cursor`.
- AC5: done/T-0010 card corrected (root package.json line, lockfile note, Hijri pattern) + log line.
- Gate: `cargo fmt --all -- --check` OK · `cargo clippy --workspace --all-targets --all-features -- -D warnings` OK ·
  `cargo test -j 2 --workspace --all-features` → 114 passed, 0 failed (incl. db crate tests on real Postgres; `-j 2` because
  the MSVC linker ran out of memory with full parallelism on this machine) ·
  `npm --prefix contracts/tools run ci` → tools 21/21, `Contract check OK: lint clean, server matches contracts/openapi.yaml,
  client up to date.`, typecheck clean (after root `npm ci`).
- Generated client: regenerated, no change (pattern/description text is not part of the TS types).
NOT verified: live socket `GET /openapi.json` (in-process only, as before).

### Review fixes (claude-qa CHANGES REQUESTED @ 5434bb4, 2026-12-08)
- **M1 (fallbacks):** clippy `disallowed-methods` now also forbids `axum::routing::Router::{fallback, fallback_service,
  method_not_allowed_fallback}` and `OpenApiRouter::{fallback, fallback_service}`. The ONE commented `#[allow]` is on
  `api::routes::finish` (standard 404/405 bodies = the documented `ErrorResponse`).
  Recorded negative lint run (temporary probe functions in `routes.rs`, removed again, not committed):
  P3 `documented().nest("/v1/x", OpenApiRouter::new().fallback(h))`, P3' same with `fallback_service`, P4
  `router().fallback(h)`, P4' `router().method_not_allowed_fallback(h)` →
  `error: use of a disallowed method utoipa_axum::router::OpenApiRouter::fallback` / `…::fallback_service` /
  `axum::routing::Router::fallback` / `axum::routing::Router::method_not_allowed_fallback` (4 errors, compile fails).
  Clean tree: `cargo clippy --workspace --all-targets --all-features -- -D warnings` OK, `cargo fmt --check` OK.
- **m2 (follow-up, not here):** a CI grep that flags `#[allow(clippy::disallowed_methods|disallowed_types)]` outside
  `bins/api/tests/**` and `api::routes::finish` / `extract.rs` → issue for claude-devops:
  reports/issues/2026-12-08_2350_ci-grep-disallowed-allow.md.
- origin/main merged in (clean).
- Local `cargo test --workspace`: all non-DB tests green; the 5 db-crate real-Postgres tests could not run in this session
  (Docker Desktop not running and not startable from this session) → CI `rust` job runs them on the PG service.

## Log
- 2026-12-07 claude-orch: card created
- 2026-12-08 claude-backend: claimed; lock list extended (kernel files, Cargo.toml/lock, clippy.toml, context/code-structure.md,
  done/T-0010 card text). Done → review.
- 2026-12-08 claude-backend: T-0009 merged to main (PR #1) → branch now sits directly on main; PR opened against main.
- 2026-12-08 claude-backend: QA M1 fixed (fallback lint + recorded negative run); m2 → devops issue; main merged. Stays in review.
- 2026-12-08 claude-qa: re-check APPROVED @ f31fa11 — all 5 ACs verified; M1 probes (nested fallback, fallback_service,
  Router::fallback, method_not_allowed_fallback) all fail clippy; 123/123 on PG 17.6; ci-gate green. Sign-offs: claude-web,
  claude-orch, claude-devops. Card → done/, merged by claude-qa.
