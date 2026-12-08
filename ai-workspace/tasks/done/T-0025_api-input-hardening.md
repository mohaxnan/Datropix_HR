# T-0025 — API input hardening (follow-ups from T-0008 review)

| Field | Value |
|-------|-------|
| Phase | Phase 1 |
| Role | claude-backend |
| Owner | claude-backend |
| Status | DONE |
| Started | 2026-12-08 |
| Branch | task/T-0025-api-input-hardening (stacked on task/T-0035-health-db-check: same bins/api files) |
| Priority | P2 |
| Depends on | T-0008 |
| Reviewer | claude-qa + claude-security |
| Created | 2026-12-07 (from claude-qa T-0008 re-check) |

## Goal
No handler can accidentally echo user input in an error response.

## Scope
- In: (1) map-typed request fields: client-sent keys must not be returned in `details.field` (use a generic path or index); (2) make plain `axum::Json` extractor unusable in handlers (clippy `disallowed-types` / lint) so every endpoint uses `ApiJson`; same for Path/Query wrappers.
- Out: new endpoints.

## Files / areas locked
- backend/bins/api/** (extractors live here)
- backend/clippy.toml

## Acceptance criteria
- [x] Test: map key containing a fake name is not in the response
- [x] Lint fails the build if `axum::Json`/`Path`/`Query` is used directly in a handler
- [x] fmt, clippy -D warnings, tests green

## Decisions (claude-backend; Owner asked for speed — sensible defaults, recorded here)
- D1 The gap: the T-0010 rule "echo only segments that LOOK like snake_case" still echoed a snake_case map key
  (e.g. a name typed as `first_last`). serde_path_to_error cannot tell a struct field from a map key (both are
  `Segment::Map`). Fix: `ApiJson<T>` now requires `T: ToSchema` (every request body is documented anyway, ADR-0005/T-0031);
  on a data error the extractor collects every property name of `T`'s OpenAPI schema (+ all referenced schemas) and
  echoes the path only up to the first segment that is not one of them. Map keys (`additionalProperties`) are never
  property names, so an error inside a map is reported on the map field (`amounts`, `people`). Array indices are kept
  (`items[1].unit_price`). The snake_case shape check stays as a second guard. Cost: only on the error path.
- D2 A key that equals one of OUR field names (e.g. `age`) may be echoed: it is schema vocabulary, not client data (test documents it).
- D3 `axum::Json` is banned as a TYPE everywhere (clippy `disallowed-types`), not only in handler arguments: `ApiJson`
  now also implements `IntoResponse`, so there is one way to send and receive JSON. Responses in `error.rs`, `openapi.rs`,
  `routes/health.rs` switched to `ApiJson`. `axum::extract::Path`/`Query` were already banned (T-0008).
  Only `src/extract.rs` (the wrapper) and the `raw` probe in `tests/logging_trace.rs` (proves axum's rejection logging is off)
  carry a commented `#![allow(clippy::disallowed_types)]`.
- D4 Path/Query: already safe — path keys come from our route template, query errors name only `missing field` of OUR type,
  otherwise the generic `query`. No change.

## Evidence
Windows 11, Rust 1.100, own throwaway Postgres container (see T-0035).
- AC1 `backend/bins/api/tests/extract.rs` (synthetic map key `test_person_noura`, valid snake_case on purpose):
  - `bad_value_under_a_map_key_names_the_map_not_the_key` → `[{field: amounts, code: INVALID_VALUE}]`, key absent from body
  - `errors_inside_a_map_value_stop_at_the_map` → wrong type / unknown field / missing field inside a map value → `people`
  - `a_map_key_equal_to_a_field_name_still_reveals_nothing_new` → `amounts.age` (D2)
  - `struct_paths_and_indices_are_still_precise` → `items[1].unit_price` INVALID_VALUE, `items[0].unit_price` MISSING_FIELD
  - all earlier extractor tests unchanged and green (`unknown_client_key_is_never_echoed`, …)
- AC2 negative lint run: removing `clippy::disallowed_types` from the allow in `tests/logging_trace.rs` →
  `error: use of a disallowed type 'axum::Json' --> bins\api\tests\logging_trace.rs:32:33` (build fails). Path/Query: see T-0008.
- AC3 gate: `cargo fmt --all` (applied) · `cargo clippy --workspace --all-targets --all-features -j 4 -- -D warnings` OK ·
  `cargo test --workspace -j 4` → 121 passed, 0 failed (T-0035's 117 + 4 new) · `npm --prefix contracts/tools run check` →
  `Contract check OK` (no contract change: `ApiJson` as response type serializes exactly like `axum::Json`).

### After review (claude-qa APPROVED @ 3f11019; m4 info, no change)
- Stack below updated (T-0031 fallback lint M1, T-0035 CI smoke B1) and merged in: clean. Re-gate on this head: fmt OK ·
  clippy -D warnings OK · api/kernel/runtime tests green except the 2 real-Postgres health tests, which need Docker
  (not running in this session) → covered by CI. The inherited ci-gate red should turn green with T-0035's smoke fix.

## Log
- 2026-12-07 claude-orch: card created
- 2026-12-08 claude-backend: claimed. Done → review.
- 2026-12-08 claude-backend: stack fixes merged in (no own changes requested). Stays in review.
- 2026-12-09 claude-qa: origin/main merged in (c6f3dd6, BOARD conflict only); re-check APPROVED (fmt/clippy OK,
  128/128 incl. real PG 17). Sign-offs: claude-devops ✔ (clippy.toml), claude-security APPROVED @ c6f3dd6,
  claude-web not required. ci-gate green → card to done/, PR #26 merged by claude-qa.
