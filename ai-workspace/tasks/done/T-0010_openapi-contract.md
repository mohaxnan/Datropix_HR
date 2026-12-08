# T-0010 — OpenAPI contract + generated TS client

| Field | Value |
|-------|-------|
| Phase | Phase 1 — Foundation |
| Deliverable | D1.4 |
| Role | claude-backend |
| Owner | claude-backend |
| Status | DONE |
| Priority | P2 |
| Depends on | T-0008 |
| Reviewer | claude-qa |
| Branch | task/T-0010-openapi-contract |
| Created / Started / Done | 2026-12-07 / 2026-12-07 / — |

## Goal
A contract file that web and mobile code against, with a generated typed client.

## Scope
- In: contracts/openapi.yaml with /health, generation script for packages/api-client, CI check that contract and server agree.
- Out (do NOT do here): Real endpoints beyond /health.

## Files / areas locked
- contracts/openapi.yaml
- packages/api-client/**
- contracts/tools/**
- contracts/README.md (added by claude-backend at claim)
- backend/crates/kernel/** (added: convention types get OpenAPI schemas; Hijri wire format; pagination; instant type)
- backend/bins/api/** (added: register convention schemas; `dump-openapi` bin used by the diff)
- ai-workspace/context/code-structure.md (added: document the contract commands)
- root package.json: ONE line, the `contract:check` script (`npm --prefix contracts/tools ci && npm --prefix contracts/tools run ci`),
  the hook name `.github/CI.md` asked for (commit 05f8b6f; accepted in the claude-qa review). Text corrected by T-0031.
- NOT touched: backend/Cargo.toml + backend/Cargo.lock (no new Rust deps),
  backend/crates/db/** + migrations (T-0009), .github/** (T-0013)

## Acceptance criteria
- [x] Client regenerates with one command
- [x] Mechanism (ADR-0005 §contract): hand-written contracts/openapi.yaml is the source; server serves utoipa document; script normalizes both and diffs
- [x] Diff script lives in contracts/tools/; the CI step that runs it is added by T-0013 (not by this card)

## Decision: wire formats (asked by orch + T-0008 review #7). Published in contracts/openapi.yaml `info.description` + schemas
| Kind | Schema | JSON |
|------|--------|------|
| civil date | `CivilDate` | `"2027-03-01"` (Gregorian `YYYY-MM-DD`, `format: date`) |
| Hijri date as written | `HijriDate` | `"1448-09-23"`: the SAME string shape, ASCII digits, pattern `^(1[3-5][0-9]{2}\|1600)-(0[1-9]\|1[0-2])-(0[1-9]\|[12][0-9]\|30)$` (years 1300–1600; tightened by T-0031), deliberately NOT `format: date` (that means Gregorian). Was `{year,month,day}` before T-0010. |
| date from a document | `RecordedDate` | `{"gregorian": CivilDate, "hijri": HijriDate \| null, "calendar_source": "GREGORIAN" \| "HIJRI"}`. `hijri` is always present (null for Gregorian sources) |
| instant | `Timestamp` | `"2026-12-07T09:00:00.000Z"` RFC 3339 UTC, millis, Z (other offsets accepted on input, normalized) |
| money | `Money` | integer halalas (int64) |
| pagination | `PageInfo` | response `{"items": [...], "page": {"has_more", "next_cursor": string \| null}}`; query `limit` 1–200 (default 50), opaque base64url `cursor` ≤ 512 |
Why a string for Hijri: it is symmetric with CivilDate (claude-qa T-0008 #7), it is one token for search/display/forms, and it is
validated by both the server parser and the published pattern. ADR-0005 compliance: one documented API, UPPER_SNAKE enums, one
pagination contract with `has_more` + cursor.

## Evidence (filled by owner before moving to review/)
Branch `task/T-0010-openapi-contract`, PR https://github.com/MOHAM-ALT/Datropix_HR/pull/13 (not merged). Local, Windows 11, Rust 1.100.1, Node 24.13.0, npm 11.6.2.
- AC1 one command: `npm --prefix contracts/tools run generate` → `wrote packages/api-client/src/schema.d.ts`, `wrote …/index.ts`.
- AC2 mechanism: `npm --prefix contracts/tools run check` → `Contract check OK: lint clean, server matches contracts/openapi.yaml,
  client up to date.` (server document from `cargo run -p api --bin dump-openapi`, the same as `GET /openapi.json`).
  Negative runs against the REAL server (then reverted):
  - YAML-only field `HealthResponse.uptime_seconds` → exit 1, `only in contract: components › schemas › HealthResponse › properties
    › uptime_seconds` + `Generated client is stale: packages/api-client/src/schema.d.ts`
  - server-only change `version: Option<String>` → exit 1, `different: …version › type contract "string" server ["null","string"]`
    and `…HealthResponse › required`
  - hand edit in packages/api-client/src/index.ts → exit 1, `Generated client is stale: packages/api-client/src/index.ts`
- AC3: script in contracts/tools (`src/cli.mjs`, `normalize.mjs`, `diff.mjs`, `lint.mjs`, `generate.mjs`). For T-0013:
  `npm ci && npm --prefix contracts/tools ci && npm --prefix contracts/tools run ci` (test + check + typecheck; needs cargo).
  Root `contract:check` script added to the root package.json (one line, see the lock list).
- Tool tests `npm --prefix contracts/tools test` → 19/19 (normalize 4, diff 1, lint 4, CLI e2e 10 incl. 7 drift cases + exit 2).
- Client typecheck `npm --prefix contracts/tools run typecheck` → clean (strict, skipLibCheck false). `typecheck/client-usage.ts`:
  wrong path, wrong method, missing `next_cursor`, lower-case enum all fail to compile (`@ts-expect-error` enforced).
- Rust: `cargo fmt --all -- --check` OK · clippy `--all-targets [--all-features] -D warnings` OK · `cargo test --workspace` 65/65
  (kernel 29 + 1 doctest: +Hijri string format, +Timestamp 3, +pagination 3).
- Fresh installs: root `npm ci` and `npm --prefix contracts/tools ci` → `found 0 vulnerabilities`.
New dependencies (small utilities): npm `openapi-fetch` 0.17.0 (api-client runtime; + `openapi-typescript-helpers`),
dev-only in contracts/tools: `yaml` 2.9.1, `openapi-typescript` 7.13.0, `typescript` 5.9.3. No new Rust crates.
NOT verified / notes: `GET /openapi.json` over a live socket (in-process test only; curl not allowed). The diff uses the dump bin,
which calls the same `ApiDoc::openapi()`. Root `package-lock.json` changed (workspace link + openapi-fetch); the merge with
T-0011's lockfile is resolved on main. `Money` is a TS `number` (exact to 2^53−1 halalas).

## Log
- 2026-12-07 claude-orch: card created
- 2026-12-07 claude-backend: claimed (worktree C:\dev\Datropix_HR-wt\T-0010). Lock list extended (no active/review card
  holds those paths; T-0009 = db/migrations/infra/docker, T-0013 = .github/workflows, T-0011 = web/i18n/design-tokens).
  The contract tooling is its own npm project in contracts/tools (own lockfile), so root package.json is not edited.
- 2026-12-07 claude-backend: contract, tools, client, kernel wire formats done; all checks green → review/.
- 2026-12-07 claude-orch: PR #13 merged (QA APPROVED, review PR #16) → done
- 2026-12-08 claude-backend (T-0031): card text corrected per review finding 5 (root package.json line, lockfile note, Hijri pattern).
