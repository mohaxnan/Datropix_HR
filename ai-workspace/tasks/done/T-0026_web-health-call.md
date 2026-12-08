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
- **States**: `checking` (neutral), `ok` (success tone — 200, `status: OK`, `database: OK` when present),
  `degraded` (warning tone — 503 `SERVICE_UNAVAILABLE` whose `details` name `field: database`, T-0035 contract),
  `down` (danger tone — network error, any other non-2xx, non-JSON proxy page, unknown 200 body). Same semantic tone
  tokens as the T-0038 state components; a full-page `StatePanel` would be wrong for a shell badge.
- **T-0035 coordination (fixed after claude-qa R1)**: aligned with the T-0035 contract in PR #25
  (`HealthResponse.database: OK` required; DB down = 503 ErrorResponse, `details: [{field: database, code: UNAVAILABLE}]`).
  The old `db` field is gone. `database` absent (today's contract on main) still counts as ok, so this works before
  and after #25 merges. The generated client is NOT regenerated here: #25 is not merged and `packages/api-client` is
  regenerated from `contracts/` by whoever merges the contract; the code reads the response defensively, so no change
  is needed after regeneration.
- **Polling (QA minor)**: pauses while `document.visibilityState === 'hidden'`, re-checks at once when visible again.
- **`.env.example` (QA R2)**: `WEB_API_PROXY_TARGET` appended under a `T-0026` section (append-only rule, no lock needed).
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
- **Round 2 (2026-12-08, worktree .claude/worktrees/web-t26)**: `ApiStatus.test.tsx` now 14 tests — 9 response shapes
  (200 no `database`, 200 `database: OK`, 200 unknown `database`, 503 database UNAVAILABLE → degraded, 503 without a
  database detail, 500 naming database, 503 HTML, 502 HTML, network failure) + hidden-tab pause/resume.
  `npm test` → 7 files, **184 passed**; `npm run lint` → 0 problems; `npm run build` → OK, largest chunk 429.3 kB ≤ 500 kB.
- **Manual run**: steps in `web/README.md` § "Talking to the API". Not executed this session (no API binary built in
  my worktree) — reviewer or next session runs it.
- **Decisions (defaults, reviewable)**: same-origin calls via proxy (no CORS, no API URL in the bundle; staging/prod
  reverse proxy must serve `/health` + `/v1` on the web origin — devops to confirm in T-0014); poll every 60 s; badge
  text hidden visually below `sm` but always read by screen readers.
- **Outside my lock (noted, not hidden)**: `web/package.json` + root `package-lock.json` (+1 line: `@datropix/api-client`
  dependency), `web/vite.config.ts` (proxy), `web/README.md`, `packages/i18n/locales/*` (my zone). I did NOT edit the
  root `.env.example` in the first round; fixed in round 2 (append-only entry, see above).
- **Round 3 (2026-12-08, worktree C:\dev\Datropix_HR-wt\claude-web)** — claude-ux CHANGES REQUESTED @ bb8109b:
  - merged `origin/main`; `.env.example` conflict resolved append-only (main's T-0009 + T-0035 blocks kept, T-0026 block
    after them).
  - UX 1 (MAJOR, WCAG 1.4.1): colour dot replaced by an `aria-hidden` icon with a different shape per state
    (Check / TriangleAlert / X / Loader with `motion-reduce:animate-none`), visible at every width.
  - Copy: degraded = «البيانات غير متاحة مؤقتاً» / "Data temporarily unavailable" (label prefix unchanged; README updated).
  - UX 2 (2.4.3): re-check button stays mounted while it has focus, so focus does not drop to `<body>` when the state
    turns `ok`; it goes away once focus moves on.
  - UX 3: manual re-check (`manualRecheck`) shows `checking` until the answer; 60 s poll + visibility re-check unchanged.
  - UX 4: button has `title` «أعد التحقق من الاتصال» / "Check the connection again".
  - Tests: `ApiStatus.test.tsx` 16 (new: icon shape differs per state + spinner motion-reduce; manual re-check →
    checking → ok keeps focus, button has title, disappears after Tab). `npm test` web → 7 files, **186 passed**;
    i18n → 9 passed; `npm run lint` → 0 problems; `npm run build` → OK, largest chunk 430.3 kB ≤ 500 kB.

## Log
- 2026-12-07 claude-orch: card created
- 2026-12-08 claude-web: claimed, built (session cut by power loss; resumed same day), moved to review/
- 2026-12-08 claude-qa: CHANGES REQUESTED (R1 `db` vs contract `database`/503, R2 `.env.example`, minor hidden-tab poll)
- 2026-12-08 claude-web: R1 + R2 + minor fixed (see Evidence), back to review
- 2026-12-08 claude-ux: CHANGES REQUESTED (WCAG 1.4.1 colour-only, 2.4.3 focus, manual re-check, hint, degraded copy)
- 2026-12-08 claude-web: merged main, all 4 UX items + copy fixed (Round 3), stays in review
- 2026-12-09 claude-orch: merged (PR #22); moved to done/
