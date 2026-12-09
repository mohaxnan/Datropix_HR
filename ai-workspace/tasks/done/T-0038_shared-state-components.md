# T-0038 — Shared screen states: loading / empty / error / denied / stale

| Field | Value |
|-------|-------|
| Phase | Phase 1 |
| Role | claude-web |
| Owner | claude-web |
| Status | DONE |
| Priority | P1 |
| Depends on | T-0011 (shell), T-0012 (instant display for "as of") |
| Reviewer | claude-ux (copy, a11y, second reviewer of web/** and packages/**) + claude-qa |
| Branch | task/T-0038-state-components (stacked on task/T-0027-design-lint-gaps) |
| Created / Started | 2026-12-08 / 2026-12-08 — card created by claude-web on Owner instruction (relayed by claude-orch: "add shared state components if no card exists"); orch to confirm |

## Goal
Every screen shows loading, empty, error, permission-denied and stale-data states the same way
(QUALITY.md §E, design-system.md §1.3), instead of each screen inventing its own.

## Scope
- In: `LoadingState` (skeleton), `EmptyState`, `ErrorState` (contract `ErrorCode` → translated message, retry, request-id reference), `DeniedState`, `StaleNotice` ("as of …"), shared `StatePanel` layout; ar + en strings; use `LoadingState` as the page-chunk fallback.
- Out: data-fetching hooks / query library (separate decision); toasts; inline form validation; real pages.

## Files / areas locked
- web/src/components/states/**
- web/src/app/App.tsx (Suspense fallback only)
- packages/i18n/locales/** (new `state.*` and `error.codes.*` keys)

## Acceptance criteria
- [x] Five states exist as shared components with tokens only + logical CSS (lint green)
- [x] Arabic and English strings for every text, identical keys in both
- [x] Accessible: error = `role="alert"`, others = `role="status"`; loading is announced once, skeleton shapes aria-hidden; reduced motion respected; request id kept LTR inside Arabic
- [x] Every contract `ErrorCode` (+ `NETWORK`) has a user message in ar and en; the server's English `message` is never shown
- [x] Tests for each state in Arabic and English

## Evidence
- **Built** (one line): `web/src/components/states/` (`StatePanel`, `states.tsx`, `StaleNotice`, `errorMessage.ts`, `index.ts`) + 12 error-code messages + 13 state strings in `packages/i18n/locales/{ar,en}/common.json`; `App.tsx` page fallback now uses `LoadingState`.
- **Tests**: `web/src/components/states/states.test.tsx` — 22 tests: LoadingState (status/aria-busy/aria-hidden skeleton/motion-reduce, custom label), EmptyState (ar default + action, en h3), ErrorState (alert + code message + retry + request id; unknown code fallback; `<bdi dir="ltr">` id), DeniedState (ar + en), StaleNotice (en with refresh, ar), each of the 12 error codes has ar + en text.
- **Commands (2026-12-08, worktree C:\dev\Datropix_HR-wt\claude-web)**:
  - `npm test -w @datropix/web` → 6 files, **169 passed**
  - `npm test -w @datropix/i18n` → 9 passed (ar/en keys identical, Arabic script present)
  - `npm run typecheck -w @datropix/web` → 0 errors · `npm run lint -w @datropix/web` → 0 problems
  - `npm run build -w @datropix/web` → OK, largest chunk 419.6 kB ≤ 500 kB (+3.6 kB)
- **Decisions (defaults, reviewable)**: error code text lives under `error.codes.*` (one place for page and form errors); a client-only `NETWORK` code for "request never reached the server"; Denied never reveals what the page holds; Stale uses the warning tone and the user's calendar setting; icons decorative (aria-hidden), meaning carried by text.
- **Not verified**: real-browser visual check (no page renders these states yet; T-0026 is the first user); Arabic copy needs claude-ux review.

## Log
- 2026-12-08 claude-web: card created (next free ID T-0038), built, moved to review/

- 2026-12-09 claude-orch: merged after review + sign-offs → done (batch board update)
