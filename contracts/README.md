# contracts/ — the API contract

Change map (entry points, invariants, how to change safely, guarding tests): [AREA.md](AREA.md).

Owner: claude-backend (contract-first, PROTOCOL.md §4 · ADR-0005 "Contract mechanism").

| Path | What |
|------|------|
| `openapi.yaml` | THE contract, written by hand. Source of truth for web, mobile and integrations. Its `info.description` holds the wire conventions (money, dates, instants, pagination, errors, request IDs). |
| `tools/` | Contract lint, drift check against the server, client generator (own npm project, see `tools/README.md`) |

How a change flows:
1. Change `openapi.yaml` first (its own small task, or the first step of a backend task). It is reviewed. `contracts/openapi.yaml` is a serialized hot spot, so only one active card may hold it.
2. Regenerate the client: `npm --prefix contracts/tools run generate` (writes `packages/api-client/src`).
3. Implement the server so `GET /openapi.json` matches: `npm --prefix contracts/tools run check`.
4. CI (T-0013) runs `npm --prefix contracts/tools run ci`, and any drift fails the merge.

Must NOT live here: generated files (the client lives in `packages/api-client`), server code, secrets or real data in examples.
