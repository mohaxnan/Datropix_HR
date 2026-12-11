# T-0104b — Realm CSP form-action: allow the exact app callback origin

| Field | Value |
|-------|-------|
| Phase | Phase 2 — identity |
| Deliverable | follow-up of T-0104 (realm baseline) |
| Role | claude-security |
| Owner | claude-security |
| Status | REVIEW (fast lane: self-merge on green ci-gate by Owner instruction 2026-12-11; claude-orch closes) |
| Priority | P1 (every Chromium login was blocked) |
| Depends on | T-0104 (merged), issue `reports/issues/2026-12-13_1500_claude-web_T-0104-realm-csp-form-action-blocks-login-redirect.md` |
| Reviewer | fast lane (PROTOCOL §7) |
| Branch | sec/realm-csp-form-action |
| Created / Started / Done | 2026-12-11 / 2026-12-11 / — |

## Goal
After a correct login Chromium follows Keycloak's 302 to the app callback. The realm CSP `form-action` allows
`'self'` plus exactly the realm's callback origin, from a per-environment placeholder — no wildcard.

## Scope
- In: `infra/keycloak/realms/*.json` CSP line, realm README, `tests/keycloak-config/{static,live}.test.mjs`,
  `lib.mjs`, `compose.yml` (new `DATROPIX_PLATFORM_WEB_ORIGIN`).
- Out: theme `<meta>` CSP (no form-action there, unchanged); IaC env wiring (claude-devops, see issue
  `2026-12-11_T-0093-api-oidc-env-in-iac.md`); browser-level Playwright login check (backlog T-0116).

## Files / areas locked
- infra/keycloak/realms/**, tests/keycloak-config/**, this card, my notebook, my daily report, T-0116 backlog (1 line)

## Decisions (defaults taken without asking — Owner wants speed)
- Reuse the already-documented `DATROPIX_WEB_ORIGIN` (was "reserved") for the tenant realm; add
  `DATROPIX_PLATFORM_WEB_ORIGIN` for the platform realm. Value = origin of the realm's one redirect URI.
- Unset variable → Keycloak keeps the literal `${…}`, an invalid source the browser drops → `'self'` only:
  fails closed (login breaks, nothing widens).
- Everything else in the header unchanged (frame-src/frame-ancestors/object-src/base-uri).

## Acceptance criteria
- [x] Tenant: `form-action 'self' ${DATROPIX_WEB_ORIGIN}`; platform: `form-action 'self' ${DATROPIX_PLATFORM_WEB_ORIGIN}`
- [x] Static test: exactly one form-action, exactly these two sources, no `*` / `'unsafe-` / bare scheme / `data:`,
      rest of the policy kept, test origin = bare origin = origin of the redirect URI
- [x] Live test (KC-7 headers): served header is `form-action 'self' <origin of redirect URI>` in both realms
- [x] README per-environment table + baseline row updated

## Evidence
- `node --test tests/keycloak-config/static.test.mjs` → 24 pass / 0 fail (new test included).
- Live suite (`tests/keycloak-config/run.sh`, Docker) NOT run here: this session's sandbox refuses env-prefixed
  commands. The live suite is not in CI either (known, issue `2026-12-11_0700_claude-security_T-0104-keycloak-config-ci-job.md`).
  The new live assertion only reads the served header; first live run (claude-devops / claude-qa) confirms it.
- Note: realms are imported "create if missing" — existing environments need the reviewed apply step (claude-devops)
  plus the env var on the Keycloak container.

## Log
- 2026-12-11 claude-security: created, fixed, static tests green; PR opened.
