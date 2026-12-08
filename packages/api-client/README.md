# packages/api-client — typed Datropix HR API client (GENERATED)

Change map (entry points, invariants, how to change safely, guarding tests): [AREA.md](AREA.md).

Owner: claude-backend (T-0010). Generated from `contracts/openapi.yaml` ONLY (ADR-0005). **Never edit `src/` by hand.**

| File | What |
|------|------|
| `src/schema.d.ts` | Types for every path, operation and schema (openapi-typescript) |
| `src/index.ts` | `createApiClient({ baseUrl })` (openapi-fetch) + `Schemas`, `ErrorResponse`, `paths` types |

Regenerate after changing the contract (from the repo root):
```
npm --prefix contracts/tools ci        # once
npm --prefix contracts/tools run generate
```
`npm --prefix contracts/tools run check` fails if `src/` is stale.

Usage (web / mobile):
```ts
import { createApiClient, type ErrorResponse } from "@datropix/api-client";

const api = createApiClient({ baseUrl: import.meta.env.VITE_API_BASE_URL });
const { data, error } = await api.GET("/health");
// data: Schemas["HealthResponse"] | undefined ; error: ErrorResponse | undefined
```

Notes:
- `Money` is a `number` of halalas. Values stay exact up to 2^53−1 halalas (~90 trillion SAR). Format it with the shared money utils; never use float math on it.
- Dates arrive as strings (`CivilDate` / `HijriDate` `YYYY-MM-DD`, `Timestamp` RFC 3339 UTC). Display them with `packages/date-utils` (T-0012).
- Must NOT go here: hand-written code. Wrappers and hooks belong in `web/src/lib/` or `mobile/`.
