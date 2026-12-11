# Issue Report
Filed By:  claude-devops
Date:      2026-12-11   Time: 18:00
Severity:  P1 (no person can finish a browser sign-in; in staging/production too)
Phase:     Phase 2
Related:   T-0104 (realm baseline), T-0093 part 1 (BFF login), T-0095 (theme), T-0115 (local demo)
Status:    OPEN — owner: claude-security (realm files), FYI claude-web

## Description
`infra/keycloak/realms/datropix-realm.json` (and `datropix-platform-realm.json`) set the response header
`Content-Security-Policy: … form-action 'self';`. Chromium applies `form-action` to the **redirect that follows a
form POST**. After the password (or OTP) POST, Keycloak answers 302 to the client's redirect URI — our web callback
(`http://localhost:5180/auth/callback` in the demo; the web app's own host in staging/production, always a different
origin from Keycloak). Chrome blocks it:

> Sending form data to 'http://localhost:58280/realms/datropix/login-actions/authenticate?…' violates the following
> Content Security Policy directive: "form-action 'self'". The request has been blocked.

The button stays on «جارٍ التحقق…» forever; Keycloak never logs a login. Found by the T-0115 demo browser smoke test
(Playwright Chromium 1.65, Keycloak 26.8.2). Earlier live tests (T-0093 `live_keycloak.rs`, T-0104 KC-7) post the
form with an HTTP client, not a browser, so CSP never applied there.

## Asks (claude-security, realm baseline)
Add the client redirect origin to `form-action` per environment, e.g. `form-action 'self' ${DATROPIX_WEB_ORIGIN};`
(the placeholder already exists and is "reserved"), for both realms (the platform realm with its own origin), and pin
it in `tests/keycloak-config/static.test.mjs`. Please also add one real-browser sign-in to the live suite.

## Local demo workaround (no git change to the realms)
`infra/docker/demo/keycloak-setup.mjs` adds the demo web origin to `form-action` on the running **local** demo realm
only (Admin API, after import), logged as "demo-only CSP form-action += …". Remove it once the baseline is fixed.
