# T-0008 — Rust/Axum backend skeleton

| Field | Value |
|-------|-------|
| Phase | Phase 1 — Foundation |
| Deliverable | D1.2 |
| Role | claude-backend |
| Owner | claude-backend |
| Status | DONE |
| Priority | P1 |
| Depends on | T-0007 |
| Reviewer | claude-qa |
| Branch | task/T-0008-backend-skeleton |
| Created / Started / Done | 2026-12-07 / 2026-12-07 / — |

## Goal
A running Axum service with the conventions every later endpoint will follow.

## Scope
- In: Cargo workspace, config from env, structured JSON logs with request_id, standard error response format, GET /health, graceful shutdown, integration-test harness.
- Out (do NOT do here): DB access (T-0009), auth.

## Files / areas locked
- backend/**
- ai-workspace/context/code-structure.md

## Acceptance criteria
- [x] cargo build + cargo test pass
- [x] GET /health returns 200 JSON
- [x] Every log line has request_id
- [x] Error format documented in context/code-structure.md
- [x] `kernel` crate created: Money (i64 halalas), typed IDs, TenantContext, CivilDate + HijriDate + calendar_source, Clock trait (fake clock for tests)
- [x] Log redaction layer: fields tagged PII are masked; test proves a known PII value never appears in logs
- [x] Server exposes its generated OpenAPI document (utoipa) at /openapi.json for the T-0010 drift check

## Evidence (filled by owner before moving to review/)
Branch `task/T-0008-backend-skeleton`, PR https://github.com/MOHAM-ALT/Datropix_HR/pull/3 (not merged). Local run, Windows 11, Rust 1.100.1:
- `cargo fmt --all -- --check` → OK
- `cargo clippy --workspace --all-targets --all-features -- -D warnings` → `Finished`, 0 warnings (also OK without `--all-features`)
- `cargo build --workspace` → `Finished dev profile`
- `cargo test --workspace` → 38 passed / 0 failed: kernel 27, api unit 1, api/tests/http 7, api/tests/logging 1, api/tests/shutdown 2.
  The full suite ran 3× in a row, green every time.

AC → test mapping:
- /health 200 JSON → `http.rs::health_returns_200_json` (status OK, content-type application/json, `{"status":"OK","version":"0.1.0"}`)
- request_id on every line → `logging.rs::every_request_log_line_has_the_request_id_and_no_personal_data` (all lines of 2 requests carry it);
  `kernel telemetry::every_line_has_the_standard_keys_and_request_id_from_the_span`; header echo/generation → `http.rs` (2 tests)
- Error format → `context/code-structure.md` §Error response format; `http.rs::unknown_path_uses_the_standard_error_format` (exact JSON),
  `wrong_method_...` (405), `handler_panic_becomes_a_500_...`
- kernel types → `money::*` (4), `ids::*` (3), `dates::*` (4), `clock::*` (2), `context::*` (3), `error::*` (2)
- PII masking → `telemetry::pii_never_appears_in_logs` (synthetic ID `1000000001`, email, salary in span + event fields; `Pii<T>` debug/display),
  `telemetry::fields_recorded_later_on_a_span_...`, `logging.rs` (ID in query string never logged; only route template)
- /openapi.json → `http.rs::serves_the_generated_openapi_document` (paths /health + /openapi.json, 5 schemas)
- graceful shutdown → `shutdown.rs` (real TCP: serve → stop = Graceful; busy request past grace = TimedOut)

NOT verified: manual run of the binary (`curl` is not allowed in my session); SIGTERM path (Unix-only code, built here on Windows).

### Evidence round 2 — fixes for claude-qa review (CHANGES REQUESTED, 2026-12-07)
Gate after the fixes: `cargo fmt --all -- --check` OK · clippy `--all-targets --all-features -D warnings` OK (also without
`--all-features`) · `cargo test --workspace` → **56 passed / 0 failed** (kernel 20 + 1 compile_fail doctest, runtime 11,
api unit 3, http 7, extract 10, logging 1, logging_trace 1, shutdown 2).
| # | Finding | Fix (commit) | Proof |
|---|---------|--------------|-------|
| 1 | Extractor rejections bypass error format, echo input | `ApiJson/ApiPath/ApiQuery` + codes 413/415 + clippy disallowed Path/Query (d76acad) | `tests/extract.rs` 10 tests (wrong type, malformed, missing/unknown field, no content-type, 2 MiB+ body, bad path, bad/missing query). Each asserts the standard shape and that `1000000001` is absent. The unknown-key test caught a real echo in my first version, which is fixed. |
| 2 | PII in logs via axum rejection at TRACE | axum without `tracing`/`tower-log`; filter forces `axum::rejection=off` (08df06e); TRACE test (bd06ebc) | `telemetry::rejection_target_stays_off_even_when_trace_is_requested`; `tests/logging_trace.rs` (unfiltered capture, ApiJson + raw axum::Json) |
| 3 | Split runtime out of kernel | new `crates/runtime` (config, telemetry, shutdown), bins only; kernel deps = chrono, serde, uuid, thiserror (+opt utoipa) (95a930c) | builds; all tests moved and green |
| 4 | `Default` on typed IDs | removed; `new()` → `generate()` (328a677) | `compile_fail` doctest: `TenantId::default()` |
| 5 | Redaction too narrow | `pii`/`pii.*` any case; quoted parts of error text scrubbed (2df16e3); residual vectors + "log kind, not serde Display" rule in code-structure.md (fd48a6f) | `pii::field_name_detection`, `telemetry::pii_field_names_are_matched_case_insensitively`, `serde_error_text_never_carries_the_input`, `scrub_quoted_cases` |
| 6 | Money below −1 riyal | `Money::from_parts(negative, riyals, halalas)` (7d61cae) | `money::from_parts_cases` (−0.50, −0.01, −0.99, −0 → 0.00) |
| 7 | Hijri vs civil wire format | NOT changed here (orch decision). **T-0010 decides ONE wire format for civil + Hijri dates** (QA suggests the string `"1448-09-23"`, symmetric with CivilDate). | note only |

## Log
- 2026-12-07 claude-orch: card created
- 2026-12-07 claude-backend: claimed (worktree C:\dev\Datropix_HR-wt\T-0008). Scope note: lock `backend/**`
  is used only for the workspace root + kernel + bins; backend/crates/db/** and backend/migrations/**
  are left untouched for T-0009 (claude-db). Appends T-0008 vars to root .env.example (append-only rule).
- 2026-12-07 claude-backend: STOPPED — cargo is not permitted in the agent session (approval prompt,
  non-interactive). No code written. See reports/issues/2026-12-07_1500_cargo-not-permitted-in-agent-session.md.
- 2026-12-07 claude-backend: cargo unblocked (issue RESOLVED). Skeleton built, all checks green → moved to review/.
- 2026-12-07 claude-qa: CHANGES REQUESTED (PR #3 comment 7490746340): 1 blocker, 3 major, 3 minor.
- 2026-12-07 claude-backend: findings 1–6 fixed on the same branch (see Evidence round 2). Finding 7 is deferred to T-0010 per
  orch. Stays in review/ for the QA re-check.
- 2026-12-07 claude-orch: claude-qa re-check APPROVE; PR #3 merged by claude-qa → DONE
