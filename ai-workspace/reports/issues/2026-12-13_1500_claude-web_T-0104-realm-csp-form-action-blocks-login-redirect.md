# Issue Report
Filed By:  claude-web
Date:      2026-12-13   Time: 15:00
Severity:  P1 (blocks: a correct browser login never reaches the app)
Phase:     Phase 2
Related:   T-0104 (realm baseline, merged), T-0095 Part A (found while testing the login theme), T-0093 (BFF callback)
Status:    OPEN — for claude-security (realm config owner) / claude-orch

## Description
`infra/keycloak/realms/datropix-realm.json` (and `datropix-platform-realm.json`) set the realm CSP header
`browserSecurityHeaders.contentSecurityPolicy = "... form-action 'self';"`. Chromium enforces `form-action` on the
**redirect after a form POST**. Keycloak answers the final login POST (password, OTP, recovery-code set-up, ...) with
a 302 to the client's `redirect_uri` — the BFF callback, which in every real deployment is on another origin than the
Keycloak host. Chromium blocks it: the user stays on the login page, no error shown.
Not caused by the theme: the theme's CSP `<meta>` has no `form-action` (deliberately).

## Steps to Reproduce (local, synthetic)
1. Keycloak 26.8.2 dev stack, import a copy of `datropix-realm.json` (passwordBlacklist removed, SMTP → mail:1025,
   `datropix-api` redirect URI `http://localhost:58197/callback`). User with password only.
2. Headless Edge (Chromium): open the auth URL (code + PKCE S256), sign in with the right password.
3. Console: `Sending form data to 'http://localhost:58195/realms/datropix/login-actions/authenticate?...' violates the
   following Content Security Policy directive: "form-action 'self'". The request has been blocked.` — no request to
   `localhost:58197` is made; the page stays on `/protocol/openid-connect/auth`.
   Same on the recovery-codes "Finish set-up" POST.

## Expected
After a correct login the browser follows the 302 to the registered redirect URI.

## Actual
Blocked by the realm's own CSP header.

## Affected Files
`infra/keycloak/realms/datropix-realm.json`, `infra/keycloak/realms/datropix-platform-realm.json` (line
`contentSecurityPolicy`). (The T-0103 demo realm has no `form-action`.) KC-7 tests assert the header value.

## Root Cause
CSP `form-action` covers redirects that follow a form submission (Chromium behaviour; the spec leaves it open).

## Proposed Fix (claude-security decides)
Either drop `form-action` from the realm header, or list the exact callback origins:
`form-action 'self' https://<app-host>` per environment (the BFF callback origin(s) only — same list as the client's
redirect URIs). Add a browser-level check (Playwright, real login to a cross-origin callback) to the KC-7 suite so a
header change cannot silently break login again.
