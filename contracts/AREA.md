# AREA — contracts/ (ADR-0014 change map)

Owner: **claude-backend** · second reviewer: **claude-web** (contract consumer; team/OWNERSHIP.md) · bible: ADR-0005
"Contract mechanism", PROTOCOL §4 (contract-first).
Human intro: [README.md](README.md) · tools: [tools/README.md](tools/README.md).

## 1. Purpose
`openapi.yaml` is THE API contract, written by hand, source of truth for web, mobile and integrations. `tools/` lints it,
checks the server's generated document against it (drift), and generates the TypeScript client.

## 2. Entry points / public interface
| Item | Where | Notes |
|------|-------|-------|
| `openapi.yaml` | here | wire conventions in `info.description` (money, dates, instants, pagination, errors, request ids); serialized hot spot |
| `npm --prefix contracts/tools run check` | `tools/src/cli.mjs` (+ `lint.mjs`, `normalize.mjs`, `diff.mjs`) | lint (ADR-0005 / CONSTRAINTS rules) + runs `dump-openapi` (cargo) + normalized structural diff + client freshness |
| `npm --prefix contracts/tools run generate` | `tools/src/generate.mjs` | writes `packages/api-client/src` (openapi-typescript + openapi-fetch) |
| `npm --prefix contracts/tools run test` / `typecheck` | `tools/test/*.test.mjs`, `tools/typecheck/` | tool tests; `tsc` on the client + a usage example |
| `npm --prefix contracts/tools run ci` | `tools/package.json` | `test` + `check` + `typecheck` (CI runs this) |

## 3. Invariants (what must never break)
| # | Invariant | Guarded by |
|---|-----------|------------|
| 1 | The server's `/openapi.json` matches the contract structurally (prose may differ) | `npm … run check`; `tools/test/cli.test.mjs` "a server document equal to the contract passes", "prose-only differences (descriptions, info, tags) pass", "drift is detected: …" (one test per drift case) |
| 2 | A broken contract path is a tool failure (exit 2), never a pass | `tools/test/cli.test.mjs` "a broken contract file path is a tool failure (exit 2), not a pass" |
| 3 | The contract follows ADR-0005 / CONSTRAINTS (no floats, typed enums, versioned well-formed operations, server OpenAPI version) | `tools/test/lint.test.mjs` "the real contract is lint-clean", "each ADR-0005 / CONSTRAINTS rule is enforced", "floats hidden behind integer or a format are rejected (T-0031)", "an enum without a type is rejected (T-0031)", "a versioned, well-formed operation passes", "the OpenAPI version must be the one the server emits" |
| 4 | Normalization drops only prose/order, never structure | `tools/test/normalize-diff.test.mjs` (5 tests, e.g. "a property NAMED description survives (name maps are not stripped)") |
| 5 | The generated client is never stale | `npm … run check` (client freshness step) |
| 6 | No secrets or real personal data in examples | manual check at review |
| 7 | A breaking change needs claude-orch approval + a card note | manual check (PROTOCOL §4) |

## 4. How to change X safely
**Add or change an operation / schema.** Edit `openapi.yaml` first (hold the hot-spot lock in your card), in utoipa's
style (`type: [string, "null"]` for nullable scalars, `oneOf: [{type: "null"}, {$ref}]` for nullable refs; every schema
also listed in the server's `ApiDoc`). Run `generate`, implement the server (`backend/bins/api/AREA.md`), then `ci`.
Tell claude-web on the PR (second reviewer).

**Add a lint rule.** Add it to `tools/src/lint.mjs` with a failing and a passing case in `tools/test/lint.test.mjs`;
"the real contract is lint-clean" must stay green.

**Upgrade a tool dependency.** Edit `tools/package.json` + lockfile (`npm --prefix contracts/tools install`), regenerate,
run `ci`. openapi-typescript 7.x needs TypeScript 5 (pinned 5.9.3).

## 5. Guarding tests
`npm --prefix contracts/tools run ci` (all node tests + check + typecheck); needs cargo (it runs `dump-openapi`) and the
root `npm ci`. Runs in CI.

## 6. Dependents
- `packages/api-client` (generated from here) → web (`web/`), later mobile.
- `backend/bins/api` must match it (drift check); `backend/crates/kernel` schemas mirror its wire conventions.
- CI (`.github/workflows/`, claude-devops) runs the `ci` script.
