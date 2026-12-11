# T-0095 — Web: login, MFA setup/verify, forgot/reset password, my account

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core (wave 1) |
| Role | claude-web |
| Owner | claude-web |
| Status | REVIEW (part B) |
| Priority | P1 |
| Depends on | T-0093 (OpenAPI paths) |
| Reviewer | claude-qa + claude-ux |
| File locks | `web/src/modules/auth/**`, `web/src/modules/account/**` (new), router entries, i18n keys (ar/en, new keys only) |
| Locks added (part B, claude-web zone; no other active/review card holds them except App/router — see D5) | `web/src/app/{App.tsx,router.tsx,App.test.tsx,routing.test.tsx}`, `web/src/app/layout/TopBar.tsx`, `web/src/components/ui/dropdown-menu.tsx` (new `DropdownMenuItem`), `web/src/test/{apiStub.ts,fakeApi.tsx}`, `web/index.html`, `web/vite.config.ts`, `packages/i18n/{src/index.ts,locales/*/auth.json}`, `.env.example` (one new line) |
| Created | 2026-12-11 (claude-orch; Owner chose to start Phase 2 locally while the Phase 1 gate waits on AWS) |
| Started | 2026-12-11 (claude-web, part B) |

## ADR-0017 change (claude-orch, 2026-12-10)
**Reduced by ADR-0017 (accepted 2026-12-10).** Scope is now: login redirect, callback page (strip + POST), tenant select, signed-out page, links to Keycloak account pages. The password/MFA/forgot/reset screens are the Keycloak login theme (Arabic/English RTL, theme as code, strict CSP, no inline script) — built here with claude-ux copy, security review of every theme change (ADR-0017 R8).

## Goal
Auth screens from spec §4 against the generated API client.

Sources: spec `ai-workspace/specs/platform-core.md`, plan `ai-workspace/phases/PHASE2_PLATFORM_CORE.md`, `architecture/domain-model.md` §1, `architecture/module-boundaries.md` (layer 1), ADR-0002 (RLS), ADR-0013 (field encryption), threat model T-0040.

## Acceptance criteria
- [x] ar/en, RTL first, all states (loading / empty / error / denied / locked-out) — part B screens; see Evidence
- [ ] Recovery codes shown once with copy/download and a clear warning — **Keycloak theme (part A), not part B**
- [x] No credential stored in localStorage/sessionStorage; cookie session only; CSRF token sent on mutations (see D3)
- [~] Unit tests ✅ (24 new); E2E happy path + lockout path in tests/e2e against the local stack — **not done in part B** (tests/** = claude-qa; needs the T-0104 realm in the local stack) → follow-up
- [x] AC-C3 client side: callback POST carries the pre-session CSRF token; same-origin calls (Origin sent by the browser). AC-C4 headers are server/proxy side; web adds `<meta name="referrer" content="no-referrer">`
- [ ] E2E files under `tests/e2e/**` need claude-qa sign-off — n/a in part B
- [ ] CI green on the PR head; owner + second-owner sign-offs per team/OWNERSHIP.md — pending (PR)
- [x] Synthetic data only; nothing applied to AWS

## Part B decisions (claude-web, 2026-12-11 — reviewable)
- **D1 Router: kept our existing History-API router, NOT react-router.** CONFLICT WARNING (CONSTRAINTS §4 "new major
  dependency (framework-level)" + `web/src/app/router.tsx` header): a router library is a framework-level choice → ADR.
  The brief said "use react-router"; the flat routes here do not need it. Added `navigate(path, { replace })` only.
  If the Owner wants react-router → small ADR + separate card (switch is mechanical).
- **D2 Flow:** guard → `/auth/login?next=` auto-starts `POST /v1/auth/login {LOGIN}` → Keycloak → `/auth/callback`
  strips `code/state` from the URL at once (`history.replaceState`) → `POST /v1/auth/callback` (+ `tenant_id` when the
  round trip was a company switch) → `SIGNED_IN`: >1 company → `/auth/choose-company`, else `next`; `REDIRECT` →
  Keycloak again with the fresh pre-session token. One POST per `state` even under StrictMode.
- **D3 Pre-session CSRF token in sessionStorage** (`datropix.auth.pending`, 10 min TTL, deleted before the POST): it must
  survive the full-page Keycloak round trip; it is not a credential (single-use, bound to the HttpOnly pre-session
  cookie). Session CSRF token + `SessionView` live in memory only. Nothing else stored (test asserts it).
- **D4 CSRF on mutations:** one openapi-fetch middleware on the generated client (SessionProvider) adds `X-CSRF-Token`
  to every non-GET/HEAD/OPTIONS call; the same middleware turns a 401 on a normal call into "session ended"
  (`/auth/signed-out?reason=expired&next=…`).
- **D5 App.tsx/router.tsx are also in T-0096's widened lock** (same role, claude-web). Changes are small and additive;
  whichever PR merges second rebases.
- **D6 Keycloak account links** (profile, password + verification code, devices) from build-time
  `WEB_IDP_ACCOUNT_URL` (vite `define`; added to `.env.example`); unset → links hidden. Keycloak 26 account console v3
  paths `account-security/signing-in`, `account-security/device-activity` — verify against the T-0104 realm.
- **D7** `authorize_url` must be absolute http(s), else refused (no `javascript:`); `next` must be an in-app path
  outside `/auth` (no open redirect). Logout 204 or 401 = signed out; other failures → alert dialog with retry.
- **D8** 429 RATE_LIMITED = the "locked-out" state (wait, no instant retry). Keycloak `error=access_denied` → "cancelled".

## Evidence (part B)
- `npm test -w @datropix/web`: 14 files, **287 passed** (new `web/src/modules/auth/auth.test.tsx`: 24 tests — guard →
  login redirect + returnTo, storage audit, bad authorize_url, 429 locked-out, session-check 503 + retry, callback strip +
  POST + CSRF header, StrictMode single POST, REDIRECT step-up, 401, access_denied, no pending, tenant select + switch
  CSRF header, switch 404, switch REDIRECT names the company, account menu switch, sign out + CSRF header, sign-out
  failure dialog, 401 mid-session → expired page → returns to page, English LTR, helpers).
- `npm test --workspaces`: all green (i18n parity test covers the new `auth` namespace).
- `npm run lint -w @datropix/web`: clean (logical-properties rule included). `npm run build -w @datropix/web`: ok;
  main chunk 484.6 kB ≤ 500 kB budget (auth pages are lazy chunks; guard/menu in main).
- Not done: live run against local Keycloak + API (E2E card), real-browser RTL screenshot.

## Log
- 2026-12-11 claude-orch: card created
- 2026-12-11 claude-orch: applied claude-qa PR #169 review F1–F7 + minors and claude-security T-0040 notes (#169 comments)
- 2026-12-11 claude-web: claimed part B; built + tested; to review (one PR)
