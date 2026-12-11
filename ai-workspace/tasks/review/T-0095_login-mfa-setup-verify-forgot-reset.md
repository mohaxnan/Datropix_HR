# T-0095 — Web: login, MFA setup/verify, forgot/reset password, my account

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core (wave 1) |
| Role | claude-web |
| Owner | claude-web |
| Status | REVIEW (Part A: Keycloak theme PR; Part B: web sign-in PR #259) |
| Priority | P1 |
| Depends on | Part A: T-0103 + T-0104 (merged). Part B: T-0093 (OpenAPI paths) |
| Reviewer | claude-qa + claude-ux (copy) + **claude-security (ADR-0017 R8: every theme change)**; claude-devops for the compose line |
| File locks | Part A: `web/keycloak-theme/**` (new), `web/scripts/build-keycloak-theme.js` (new), `web/package.json` (scripts only), `web/vite.config.ts` (test include), `web/eslint.config.js`, `web/stylelint.config.js`, `web/src/styles/globals.css` (one `@source not` line), `packages/design-tokens/src/{css,index}.ts` + test, `infra/docker/keycloak/docker-compose.yml` (ONE volume line), `infra/keycloak/realms/datropix-realm.json` + `datropix-platform-realm.json` + `infra/docker/keycloak/realm/datropix-demo-realm.json` (ONE line each: `loginTheme`). Part B: `web/src/modules/auth/**`, `web/src/modules/account/**` (new), router entries, i18n keys (ar/en, new keys only) |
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

## Part A — Keycloak login theme as code (claude-web, 2026-12-13) — IN REVIEW
Scope from claude-orch: login + account theme, Arabic default + English, full RTL, Datropix look (tokens), screens:
login, OTP setup/verify, recovery codes, forgot/reset password, verify e-mail, error/expired. Strict CSP, no inline
script (ADR-0017 R8). Wire via theme name only. Arabic copy drafted → claude-ux. Screenshots (synthetic) in the PR.

Decisions (sensible defaults, reviewable):
- Location `web/keycloak-theme/` (my zone; reuses web Stylelint/ESLint/Vitest; no new workspace → no lockfile change).
- `parent=base` + own `template.ftl` for every page (keycloak.v2/PatternFly and base templates carry inline scripts).
- Generated `tokens.css` / `fonts.css` / woff2 are committed (Keycloak mounts the folder as-is) + drift test.
- **Account console not themed here**: keycloak.v3 is Keycloak's own React app (its index.ftl has inline script +
  style we cannot remove without forking Keycloak internals); no password is typed there — password/OTP changes run
  through the themed login pages. Follow-up if the Owner wants the Datropix colours there too.
- CSP `<meta>` has no `form-action` (left to the realm header) — see P1 issue below.

Evidence:
- [x] 16 page templates + layout + macros; ar/en messages (same keys, tested); RTL/LTR from locale.
- [x] No inline script / on*= / style= / javascript: in any template (test); one external module `login.js`.
- [x] CSP meta: `default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' data:; ...` (test) — live:
      the only blocked inline script is Keycloak's server-injected `history.replaceState` on POST responses;
      `login.js` replaces it (drops `session_code`).
- [x] Recovery codes shown once, copy / download / print, warning, required "saved" checkbox (works without JS).
- [x] Lockout copy identical to wrong-password copy (no account enumeration; test).
- [x] Tests: `npm --prefix web run test` 14 files / 340 tests pass (theme suite 77); design-tokens 23; `web lint` clean;
      `web build` ok (bundle budget ok, Tailwind ignores the theme folder).
- [x] Live: own stack `web-t0095-kc` (58195/58196), copy of the T-0104 tenant realm, synthetic users; 23 screenshots
      (ar desktop, en, 375 px mobile; no horizontal overflow) in `web/keycloak-theme/docs/screenshots/` + PR.
      Secrets visible there (QR/manual key, recovery codes) belong to a throwaway user on a wiped local stack.
- For claude-ux: Keycloak formats `{0}` numbers in Arabic messages with Arabic-Indic digits (e.g. «١٢» in the
  password-length error) — Java MessageFormat + `ar` locale; our default is Western digits. Not hacked here.
  Keycloak uses the browser's Accept-Language before the realm default (an English browser sees English) →
  Part B: the BFF should send `ui_locales` from the user's/tenant's language.
- Issues: `reports/issues/2026-12-13_1500_claude-web_T-0104-realm-csp-form-action-blocks-login-redirect.md` (P1,
  claude-security), `reports/issues/2026-12-13_1300_claude-web_T-0095-theme-wiring-review-and-prod-packaging.md`.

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
- 2026-12-13 claude-web: Part A claimed + done → PR; card to REVIEW
- 2026-12-11 claude-qa: merged origin/main into #259 (card/notebook conflicts only, both parts kept); fast-lane review of part B
