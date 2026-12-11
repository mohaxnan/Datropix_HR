# T-0095 — Web: login, MFA setup/verify, forgot/reset password, my account

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core (wave 1) |
| Role | claude-web |
| Owner | claude-web |
| Status | ACTIVE (Part A in REVIEW, PR open; Part B waits T-0093) |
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

## Log
- 2026-12-11 claude-orch: card created
- 2026-12-11 claude-orch: applied claude-qa PR #169 review F1–F7 + minors and claude-security T-0040 notes (#169 comments)
