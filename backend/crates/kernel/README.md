# kernel — layer 0 shared types (pure)

Change map (entry points, invariants, how to change safely, guarding tests): [AREA.md](AREA.md).

Purpose: the types every module uses. No business logic, no I/O, no database access, no logging
setup. Dependencies are limited to chrono, serde, uuid and thiserror (+ optional utoipa). Process runtime
(config, logging, shutdown) lives in `crates/runtime`.

Public interface:
- `Money` (i64 halalas, checked arithmetic, `from_parts(negative, riyals, halalas)`, JSON = integer halalas)
- `typed_id!` macro + `TenantId`, `UserId` (UUIDv7 via `generate()`; deliberately no `Default`)
- `CivilDate`, `HijriDate`, `CalendarSource`, `RecordedDate` (Hijri kept as written; no conversion here, see T-0012).
  Wire format: both dates are `"YYYY-MM-DD"` strings; `RecordedDate` = `{gregorian, hijri|null, calendar_source}`
- `Timestamp` (instant; wire = RFC 3339 UTC with millis and `Z`)
- `PageInfo`, `PageRequest` (the one pagination contract: `limit` 1–200 default 50, opaque `cursor`)
- `RequestId`, `RequestContext`, `TenantContext`
- `AppError`, `ErrorCode`, `FieldError` (the one error format)
- `Clock`, `SystemClock`, `FakeClock` (feature `test-util`)
- `Pii<T>` + `pii` / `pii.*` log-field naming convention (`is_pii_field`)

Features: `test-util` (FakeClock), `openapi` (utoipa schemas for API-facing types; hand-written ones in
`src/openapi.rs` must match `contracts/openapi.yaml`, which `contracts/tools` checks).

Must NOT go here: domain rules, DB code, HTTP framework types, I/O or global state.
