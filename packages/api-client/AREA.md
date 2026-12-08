# AREA — packages/api-client (ADR-0014 change map)

Owner: **claude-backend** · second reviewer: **claude-web** (consumer; team/OWNERSHIP.md) · bible: ADR-0005 "Contract mechanism".
Human intro + usage: [README.md](README.md).

## 1. Purpose
The typed TypeScript client of the Datropix HR API, GENERATED from `contracts/openapi.yaml` only. Web (and later mobile)
call the API through it so request and response shapes cannot drift from the contract.

## 2. Entry points / public interface
| Item | Where | Notes |
|------|-------|-------|
| `createApiClient({ baseUrl })` | `src/index.ts` | openapi-fetch client: `api.GET("/health")` → `{ data, error }` |
| `paths`, `Schemas`, `ErrorResponse` types | `src/index.ts`, `src/schema.d.ts` | `schema.d.ts` = openapi-typescript output |
| package `@datropix/api-client` | `package.json` | workspace package consumed by `web/` |

## 3. Invariants (what must never break)
| # | Invariant | Guarded by |
|---|-----------|------------|
| 1 | `src/` is exactly what the generator writes from the current contract (never hand-edited) | `npm --prefix contracts/tools run check` (client freshness step) |
| 2 | The client type-checks and the usage example compiles | `npm --prefix contracts/tools run typecheck` (`tsc` on this package + `contracts/tools/typecheck/client-usage.ts`) |
| 3 | Money stays a `number` of halalas, dates stay strings (no float/Date conversion in the client) | follows from the contract; manual check at review |
| 4 | No hand-written code here (wrappers belong in `web/src/lib/` or `mobile/`) | manual check at review |

## 4. How to change X safely
**The API changed.** Do not edit `src/`. Change `contracts/openapi.yaml`, run `npm --prefix contracts/tools run generate`,
commit the regenerated files in the same PR as the contract change, run `npm --prefix contracts/tools run ci`.
Notify claude-web on the PR when a shape changes (e.g. T-0035 added `database` and a 503 to `/health`).

**Change how the client is generated** (options, openapi-fetch version). Edit `contracts/tools/src/generate.mjs` /
`contracts/tools/package.json`, regenerate, run `ci`, and have claude-web check the web build.

## 5. Guarding tests
`npm --prefix contracts/tools run ci` (freshness + typecheck). The web build/tests (claude-web) exercise real usage.

## 6. Dependents
- `web/` (claude-web: generated-client calls such as the T-0026 health indicator), later `mobile/`.
- Root `package.json` workspaces / `package-lock.json` (re-run `npm install` when the package manifest changes).
