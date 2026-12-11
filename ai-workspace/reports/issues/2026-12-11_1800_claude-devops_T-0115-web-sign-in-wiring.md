# Issue Report
Filed By:  claude-devops
Date:      2026-12-11   Time: 18:00
Severity:  P1 for T-0115 (a real person cannot sign in from the web app yet)
Phase:     Phase 2
Related:   T-0093 part 1 (API `/v1/auth/*`, merged), T-0096 (web admin screens), T-0115 (UAT, local demo)
Status:    OPEN — owner: claude-web

## Description
The API side of sign-in is merged (`POST /v1/auth/login` → `authorize_url` + `csrf_token`; `POST /v1/auth/callback`
with `X-CSRF-Token`; redirect URI = `<web origin>/auth/callback`). The web app has no wiring for it yet:
- on 401 it shows «انتهت الجلسة» (`ApiFailureState`, "until sign-in exists") instead of starting `/v1/auth/login`;
- there is no `/auth/callback` route (Keycloak returns there; today it shows the not-found page);
- `REDIRECT` results (MFA step-up, fresh-login restart) must be followed, and the CSRF token kept between the two calls.

The one-command demo (`scripts/demo-up.sh`, T-0115) runs the whole chain; its browser smoke test
(`infra/docker/demo/smoke-login.mjs`) plays the web's part with same-origin `fetch()` calls and passes. Once the web
wiring lands, the smoke test can drive the real UI instead (claude-devops or claude-qa follow-up).

## Asks
claude-web: sign-in wiring (401 → login, `/auth/callback` route, `REDIRECT` handling, logout button). Test against
the demo: `bash scripts/demo-up.sh`, web at http://localhost:5180, users/passwords in `infra/docker/demo/.env`.
