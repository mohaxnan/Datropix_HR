# T-0026 — Web calls /health through the generated API client

| Field | Value |
|-------|-------|
| Phase | Phase 1 |
| Role | claude-web |
| Owner | claude-web |
| Status | REVIEW |
| Priority | P2 |
| Depends on | T-0010 (contract + generated client), T-0011; coordinate with T-0035 (changes the /health response shape — whichever lands second adapts) |
| Reviewer | claude-qa |
| Branch | task/T-0026-web-health-call (stacked on task/T-0038-state-components) |
| Created / Started | 2026-12-07 (deferred from T-0011) / 2026-12-08 |

## Goal
Prove the end-to-end path web → generated client → api, and show API status in the shell.

## Scope
- In: one shell status indicator using the generated client's health call.
- Out: any other endpoint; shared state components (separate card).

## Files / areas locked
- web/src/** (shell status component + its test only)

## Acceptance criteria
- [x] Uses packages/api-client only (no hand-written fetch)
- [x] Shows connected / unreachable state using the shared state patterns
- [x] Test with a mocked client; manual run against the local api documented

## Evidence
- **Built**: `web/src/lib/api.tsx` (`createWebApiClient` on the web origin, `ApiClientProvider`, `useApiClient` = the only
  way screens reach the API), `web/src/lib/apiHealth.ts` (`checkApiHealth` + `useApiHealth`: check on mount, every 60 s,
  `recheck()`, aborts stale requests), `web/src/components/common/ApiStatus.tsx` in the TopBar (status badge, text always
  present for screen readers, re-check button when down/degraded), `apiStatus.*` strings in ar + en.
  `AppProviders` now takes `apiClient` (main.tsx passes the real one, tests a stub).
  Vite `server.proxy` + `preview.proxy` forward `/health` and `/v1` to `WEB_API_PROXY_TARGET` (default `http://127.0.0.1:8080`).
- **States**: `checking` (neutral), `ok` (success tone), `degraded` (warning tone — API up, `db: "unavailable"`, T-0035
  shape), `down` (danger tone — network error, non-2xx, non-JSON proxy page). Same semantic tone tokens as the T-0038
  state components; a full-page `StatePanel` would be wrong for a shell badge.
- **T-0035 coordination**: reads `db` only if present → works with today's contract (no `db`) and with T-0035's
  (`db: ok|unavailable`, 503 when unavailable). No change needed when T-0035 lands.
- **Tests** (real generated client, stubbed `fetch` — `web/src/test/apiStub.ts`):
  `web/src/components/common/ApiStatus.test.tsx` — 10 tests: `GET /health` goes through the client; 6 response shapes
  (200 today, 200 + db ok, 503 + db unavailable, 503 error body, 502 HTML, network failure); checking → connected (ar);
  unavailable + labelled re-check button that calls again (en); partly working (ar).
  `web/src/app/App.test.tsx` — shell shows "حالة الاتصال بالنظام: متصل".
- **Commands (2026-12-08, worktree C:\dev\Datropix_HR-wt\claude-web)**:
  - `npm test` in web → 7 files, **180 passed** (one earlier run had 3 timeouts in unrelated files while the machine was
    loaded; re-run clean)
  - `npm run lint` in web → 0 problems
  - `npm run build` in web → OK (typecheck, built-CSS check), largest chunk 428.8 kB ≤ 500 kB (+9 kB: api-client + openapi-fetch)
- **Manual run**: steps in `web/README.md` § "Talking to the API". Not executed this session (no API binary built in
  my worktree) — reviewer or next session runs it.
- **Decisions (defaults, reviewable)**: same-origin calls via proxy (no CORS, no API URL in the bundle; staging/prod
  reverse proxy must serve `/health` + `/v1` on the web origin — devops to confirm in T-0014); poll every 60 s; badge
  text hidden visually below `sm` but always read by screen readers.
- **Outside my lock (noted, not hidden)**: `web/package.json` + root `package-lock.json` (+1 line: `@datropix/api-client`
  dependency), `web/vite.config.ts` (proxy), `web/README.md`, `packages/i18n/locales/*` (my zone). I did NOT edit the
  root `.env.example`; `WEB_API_PROXY_TARGET` is documented in web/README.md — claude-orch/devops may add it there.

## Log
- 2026-12-07 claude-orch: card created
- 2026-12-08 claude-web: claimed, built (session cut by power loss; resumed same day), moved to review/
