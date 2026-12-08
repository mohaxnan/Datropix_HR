# AREA — backend/crates/kernel (ADR-0014 change map)

Owner: **claude-backend** · second reviewer: **claude-qa** (team/OWNERSHIP.md) · bible: architecture/module-boundaries.md (layer 0),
ADR-0005 (wire formats), CONSTRAINTS §6 (money, dates, logs).
Human intro: [README.md](README.md).

## 1. Purpose
Layer-0 shared kernel: the pure types every module uses — money, typed IDs, dates, instants, pagination,
request/tenant context, the standard error, the clock and PII marking. Their JSON shapes ARE the wire formats published in
`contracts/openapi.yaml`. No I/O, no database, no logging setup, no business logic.

## 2. Entry points / public interface
| Item | Where | Notes |
|------|-------|-------|
| `Money` | `src/money.rs` | i64 halalas; checked arithmetic; JSON = integer halalas; `from_parts` (sign + SAR + halalas) |
| `typed_id!`, `TenantId`, `UserId` | `src/ids.rs` | UUIDv7 `generate()`; NO `Default`; JSON = UUID string |
| `CivilDate`, `HijriDate`, `CalendarSource`, `RecordedDate` | `src/dates.rs` | both dates `"YYYY-MM-DD"`; Hijri years `HIJRI_YEAR_MIN`–`HIJRI_YEAR_MAX` = 1300–1600 (`HIJRI_DATE_PATTERN`); `RecordedDate {gregorian, hijri|null, calendar_source}` |
| `Timestamp` | `src/instant.rs` | RFC 3339 UTC, millis, `Z` |
| `PageRequest`, `PageInfo`, `InvalidCursor` | `src/pagination.rs` | limit 1–200 (default 50), opaque cursor ≤ 512 base64url; `PageInfo::more` refuses an unusable cursor |
| `RequestId`, `RequestContext`, `TenantContext` | `src/context.rs` | client request IDs accepted only if safe, else generated |
| `AppError`, `ErrorCode`, `FieldError` | `src/error.rs` | the ONE error format; `ErrorCode` → HTTP status |
| `Clock`, `SystemClock`, `FakeClock` (feature `test-util`) | `src/clock.rs` | modules read time through `Clock`, never `Utc::now()` directly |
| `Pii<T>`, `is_pii_field` | `src/pii.rs` | `Debug`/`Display` never show the value; `pii` / `pii.*` field names |
| OpenAPI schemas (feature `openapi`) | `src/openapi.rs` | hand-written schemas matching the wire formats above |

## 3. Invariants (what must never break)
| # | Invariant | Guarded by |
|---|-----------|------------|
| 1 | Money is integer halalas, never float; overflow is an error, not a wrap | `src/money.rs::tests::arithmetic_is_checked`, `…::serializes_as_integer_halalas`, `…::from_parts_cases`, `…::display_cases` |
| 2 | Typed IDs are UUIDv7, distinct, no `Default`; malformed IDs rejected | `src/ids.rs::tests::generated_ids_are_v7_and_distinct`, `…::rejects_malformed_ids`, `…::round_trips_through_string_and_json`; no `Default`: manual check (no `impl Default` / `derive(Default)` in `src/ids.rs`) |
| 3 | Civil and Hijri dates are `"YYYY-MM-DD"` strings; the contract pattern and the parser accept exactly the same Hijri values | `src/dates.rs::tests::civil_date_parses_and_formats_iso`, `…::hijri_wire_format_is_a_padded_string`, `…::hijri_date_validates_structure`, `…::hijri_pattern_and_parser_accept_exactly_the_same_values` |
| 4 | `RecordedDate` always sends the `hijri` key (null for Gregorian) and its source is consistent | `src/dates.rs::tests::recorded_date_requires_the_hijri_key`, `…::recorded_gregorian_date_sends_hijri_as_null`, `…::recorded_date_keeps_hijri_as_written`, `…::recorded_date_rejects_inconsistent_source` |
| 5 | Timestamps serialize as UTC millis with `Z`; bad input is rejected without echo | `src/instant.rs::tests::serializes_as_utc_millis_with_z`, `…::accepts_offsets_and_normalizes_to_utc`, `…::rejects_non_rfc3339_input_without_echoing_it` |
| 6 | Pagination bounds; `has_more: true` always comes with a usable cursor | `src/pagination.rs::tests::defaults_and_bounds`, `…::cursor_is_opaque_but_restricted`, `…::page_info_wire_shape`, `…::page_info_never_has_more_without_a_usable_cursor` |
| 7 | Error codes are UPPER_SNAKE and map to fixed HTTP statuses | `src/error.rs::tests::codes_serialize_as_upper_snake`, `…::statuses_match_codes` |
| 8 | PII never shows in `Debug`/`Display`; PII field names are detected | `src/pii.rs::tests::debug_and_display_never_show_the_value`, `…::field_name_detection` |
| 9 | Unsafe client request IDs are replaced | `src/context.rs::tests::accepts_safe_client_ids`, `…::rejects_unsafe_client_ids`, `…::falls_back_to_generated_id` |
| 10 | Time is read through `Clock` (testable) | `src/clock.rs::tests::fake_clock_moves_only_when_told`, `…::clock_is_usable_as_trait_object` |
| 11 | The kernel stays pure: no I/O, DB, logging setup or async runtime | manual check: `Cargo.toml` `[dependencies]` stay chrono, serde, thiserror, uuid (+ optional utoipa) — no sqlx/tokio/tracing |
| 12 | Kernel OpenAPI schemas equal the published contract | `npm --prefix contracts/tools run check` (drift check, CI) |

## 4. How to change X safely
**Add a shared type.** Only if at least two modules need it and it has no business rule (else it belongs in the module).
Add the module + `pub use` in `src/lib.rs`, unit tests for its wire format, and — if it travels over HTTP — a hand-written
schema in `src/openapi.rs` AND the same schema in `contracts/openapi.yaml` (contract first, hot-spot lock).

**Change a wire format** (e.g. Money, dates, pagination). This is a contract break: claude-orch approval + card note
(PROTOCOL §4). Change `contracts/openapi.yaml` first, then the type + its tests, then `src/openapi.rs`; run
`npm --prefix contracts/tools run ci`; tell claude-web (generated client + date-utils consume it).

**Add an `ErrorCode`.** Add the variant + its status in `src/error.rs` (both tests list every code), add it to the
`ErrorCode` enum in the contract, regenerate the client.

**Widen the Hijri range.** Change `HIJRI_YEAR_MIN/MAX` + `HIJRI_DATE_PATTERN` together;
`hijri_pattern_and_parser_accept_exactly_the_same_values` must stay green; update the pattern in the contract (the drift
check compares them).

## 5. Guarding tests
`cargo test -p kernel --all-features` (unit tests in `src/*`, no DB). The contract drift check
(`npm --prefix contracts/tools run check`) guards invariant 12. CI runs both.

## 6. Dependents
- Backend crates: `db` (`AppError` mapping, ids, context), `bins/api` (errors, pagination, request context, schemas), and
  every Phase 2+ module crate. (`runtime` and `bins/worker` do not depend on it today.)
- The contract (`contracts/openapi.yaml`) and therefore `packages/api-client`, web and mobile: kernel JSON shapes are
  what they receive.
