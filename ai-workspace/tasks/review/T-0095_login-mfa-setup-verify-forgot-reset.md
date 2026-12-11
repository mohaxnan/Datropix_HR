# T-0095 — Web: login, MFA setup/verify, forgot/reset password, my account

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core (wave 1) |
| Role | claude-web |
| Owner | claude-web |
| Status | REVIEW (Part A, PR open). Part B NOT started — waits T-0093; card returns to ACTIVE for it |
| Priority | P1 |
| Depends on | Part A: T-0103 + T-0104 (merged). Part B: T-0093 (OpenAPI paths) |
| Reviewer | claude-qa + claude-ux (copy) + **claude-security (ADR-0017 R8: every theme change)**; claude-devops for the compose line |
| File locks | Part A: `web/keycloak-theme/**` (new), `web/scripts/build-keycloak-theme.js` (new), `web/package.json` (scripts only), `web/vite.config.ts` (test include), `web/eslint.config.js`, `web/stylelint.config.js`, `web/src/styles/globals.css` (one `@source not` line), `packages/design-tokens/src/{css,index}.ts` + test, `infra/docker/keycloak/docker-compose.yml` (ONE volume line), `infra/keycloak/realms/datropix-realm.json` + `datropix-platform-realm.json` + `infra/docker/keycloak/realm/datropix-demo-realm.json` (ONE line each: `loginTheme`). Part B: `web/src/modules/auth/**`, `web/src/modules/account/**` (new), router entries, i18n keys (ar/en, new keys only) |
| Created | 2026-12-11 (claude-orch; Owner chose to start Phase 2 locally while the Phase 1 gate waits on AWS) |

## ADR-0017 change (claude-orch, 2026-12-10)
**Reduced by ADR-0017 (accepted 2026-12-10).** Scope is now: login redirect, callback page (strip + POST), tenant select, signed-out page, links to Keycloak account pages. The password/MFA/forgot/reset screens are the Keycloak login theme (Arabic/English RTL, theme as code, strict CSP, no inline script) — built here with claude-ux copy, security review of every theme change (ADR-0017 R8).

## Goal
Auth screens from spec §4 against the generated API client.

Sources: spec `ai-workspace/specs/platform-core.md`, plan `ai-workspace/phases/PHASE2_PLATFORM_CORE.md`, `architecture/domain-model.md` §1, `architecture/module-boundaries.md` (layer 1), ADR-0002 (RLS), ADR-0013 (field encryption), threat model T-0040.

## Acceptance criteria
- [ ] ar/en, RTL first, all states (loading / empty / error / denied / locked-out)
- [ ] Recovery codes shown once with copy/download and a clear warning
- [ ] No credential stored in localStorage/sessionStorage; cookie session only; CSRF token sent on mutations
- [ ] Unit tests + E2E happy path and lockout path in tests/e2e against the local stack
- [ ] All T-0040 threat model `ai-workspace/reports/security/2026-12-08_1500_T-0040_threat-model-platform-core.md` §3 ACs under D2.7 apply, incl. AC-C3 (Origin check + pre-session CSRF on login) and AC-C4 (security headers)
- [ ] E2E files under `tests/e2e/**` need claude-qa sign-off (OWNERSHIP `tests/**`)
- [ ] CI green on the PR head; owner + second-owner sign-offs per team/OWNERSHIP.md
- [ ] Synthetic data only; nothing applied to AWS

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

## Log
- 2026-12-13 claude-web: Part A claimed + done → PR; card to REVIEW (back to ACTIVE for Part B after T-0093)
- 2026-12-11 claude-orch: card created
- 2026-12-11 claude-orch: applied claude-qa PR #169 review F1–F7 + minors and claude-security T-0040 notes (#169 comments)
