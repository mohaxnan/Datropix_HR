# contracts/tools — contract lint, drift check, client generation

Owner: claude-backend (T-0010). A standalone npm project with its own `package-lock.json`. It is not an
npm workspace, so its tooling never touches the root lockfile. Node 24 (root `.nvmrc`).

## Commands (from the repo root)
| Command | What it does | Needs |
|---------|--------------|-------|
| `npm --prefix contracts/tools ci` | install the tools (once) | node |
| `npm --prefix contracts/tools run generate` | regenerate `packages/api-client/src/{schema.d.ts,index.ts}` from `contracts/openapi.yaml` (refuses if lint fails) | — |
| `npm --prefix contracts/tools run check` | 1) lint the contract, 2) dump the server document (`cargo run -p api --bin dump-openapi`, the same document as `GET /openapi.json`, no server or DB needed), 3) normalize both and diff, 4) fail if the generated client is stale | cargo (Rust toolchain) |
| `npm --prefix contracts/tools run check -- --server-json <file>` | same, but takes the server document from a file (e.g. fetched from a running server) | — |
| `npm --prefix contracts/tools test` | unit + end-to-end tests of the tools (19) | — |
| `npm --prefix contracts/tools run typecheck` | `tsc` strict on the generated client + a compile-time usage test (`typecheck/client-usage.ts`) | root `npm ci` first (workspace link + openapi-fetch) |
| **`npm --prefix contracts/tools run ci`** | **test + check + typecheck. This is the one command for CI (T-0013).** | cargo, root `npm ci`, tools `npm ci` |

Exit codes: `0` OK · `1` contract problem (lint, drift, stale client) · `2` tool failure (bad input, cargo failed).
Suggested CI step (T-0013 owns it): `npm ci && npm --prefix contracts/tools ci && npm --prefix contracts/tools run ci`.
If claude-devops prefers a root `npm run contract:check`, add to the root package.json:
`"contract:check": "npm --prefix contracts/tools run ci"` (root package.json is a hot spot, so T-0010 did not edit it).

## Normalization (src/normalize.mjs)
Dropped before comparing (prose and presentation, allowed to differ): top-level `info`, `servers`, `tags`,
`externalDocs`, `jsonSchemaDialect`. Anywhere in a node: `description`, `summary`, `example(s)`, `title`,
`externalDocs`, operation `tags`, `x-*`. Keys of name maps (`properties`, `paths`, `schemas`, `responses`,
`content`, …) are never dropped, so a field NAMED `description` is compared.
Canonicalized: object keys sorted. `required`, `enum` and `type` arrays sorted. `oneOf`, `anyOf`, `allOf` and
`parameters` sorted by canonical JSON.
Everything else must be identical: paths, methods, operationIds, status codes, media types, schema
structure, `$ref`s, formats, patterns, required fields and enum values. So write the YAML in the same structural
style utoipa emits: OpenAPI 3.1.0, `type: [string, "null"]` for nullable scalars, `oneOf: [{type: "null"}, {$ref}]`
for nullable refs, and every operation with a `default` ErrorResponse.

## Lint rules (src/lint.mjs) — ADR-0005 / CONSTRAINTS checks a diff cannot see
- `openapi: 3.1.0`; `info.title` + `info.version` present
- paths are `/v<N>/<module>/<resource>` (only `/health` and `/openapi.json` are unversioned)
- every operation has a unique `operationId` and a `default` response of `application/json` `ErrorResponse`
- no `type: number` anywhere (money is `Money` = integer halalas, CONSTRAINTS §6)
- property names are `snake_case`; string enum values are `UPPER_SNAKE` (ADR-0005 rule 8)
- every `$ref` is local and resolves

## Files
`src/cli.mjs` (entry) · `src/normalize.mjs` · `src/diff.mjs` · `src/lint.mjs` · `src/generate.mjs` · `test/*.test.mjs` ·
`typecheck/` (compile-time client test).
Dependencies (exact pins): `yaml` 2.9.1, `openapi-typescript` 7.13.0, `typescript` 5.9.3 (openapi-typescript needs TS 5).
