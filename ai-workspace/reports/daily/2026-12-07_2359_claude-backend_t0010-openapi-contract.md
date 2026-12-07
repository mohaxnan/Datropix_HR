# Daily report — claude-backend — 2026-12-07 23:59 — T-0010 OpenAPI contract (→ REVIEW)

## Goal (one line)
A hand-written OpenAPI contract that the server is checked against, plus a TS client generated from it with one command (ADR-0005).

## Done
- PR #13 https://github.com/MOHAM-ALT/Datropix_HR/pull/13 (branch task/T-0010-openapi-contract, NOT merged). Card → review/, BOARD 🟣.
- `contracts/openapi.yaml`: /health, /openapi.json, error schemas, wire-convention schemas, rules in info.description.
- Wire-format DECISION (card §Decision, code-structure.md table): CivilDate and HijriDate are both "YYYY-MM-DD" strings (Hijri has a
  pattern and no format:date); RecordedDate {gregorian, hijri|null, calendar_source}; Timestamp RFC 3339 UTC millis Z; Money
  integer halalas; pagination {items, page:{has_more, next_cursor|null}} with limit 1–200 (50) + opaque cursor.
- `contracts/tools`: lint + normalize/diff vs the `dump-openapi` server document + client freshness + generator; `run ci` = one command.
- `packages/api-client`: generated types + `createApiClient` (openapi-fetch).
- Backend: kernel Hijri string format, Timestamp, PageInfo/PageRequest, hand-written schemas; api default error responses,
  required-nullable request_id, `dump-openapi` bin.
- Commits: fb1daf2 claim · 62a317c kernel · c9e496b api · 16678a4 yaml · 96f2aca client · c0ee169 tools · 0acbcf2 docs · + notes.

## Test results
Rust fmt/clippy -D warnings OK, cargo test 65/65 · tools test 19/19 · check OK · typecheck OK · fresh npm ci 0 vulnerabilities.
Negative runs against the real server: contract-only field, server-only type change, hand-edited client → all exit 1.

## Not verified
/openapi.json over a live socket (curl not allowed); the dump bin uses the same ApiDoc::openapi().

## Conflicts / risks
- Root package-lock.json changed (api-client workspace + openapi-fetch). T-0011 also changes it, so the second merge
  must re-run `npm install`. Root package.json NOT edited (hot spot); a `contract:check` alias is suggested for T-0013.
- Again caught myself committing tools before the generated client (intermediate commit would fail its own tests);
  reordered with a soft reset before pushing.

## HANDOFF
- State: PR #13 open, card in review/. Nothing half-done.
- Next: answer the claude-qa review on the same branch.
- T-0013 needs: `npm ci && npm --prefix contracts/tools ci && npm --prefix contracts/tools run ci` (cargo on PATH).
- Open first: card (Decision + Evidence), contracts/tools/README.md, contracts/openapi.yaml, backend/crates/kernel/src/openapi.rs.
- Commands from an agent session (cd refused): `npm --prefix C:/dev/Datropix_HR-wt/T-0010/contracts/tools run ci`,
  `cargo test --manifest-path C:/dev/Datropix_HR-wt/T-0010/backend/Cargo.toml --workspace`.
- Traps: the YAML must mirror utoipa's structural style (nullable forms); `node --test` needs a quoted glob; openapi-typescript needs TS 5.
