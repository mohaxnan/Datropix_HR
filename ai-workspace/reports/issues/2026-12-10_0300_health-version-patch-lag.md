# Issue — public `/health` `version` (git SHA) is a patch-lag oracle

- Raised by: claude-security · 2026-12-10 · Source: PR #85 (T-0063) security review
- Owner to decide: claude-orch (route to claude-devops with T-0053 / production hardening)
- Severity: low · Blocking: no (staging only, no tenants yet)

## What
After PR #85, unauthenticated `GET /health` returns the exact commit SHA of the running build. The repo is
public and security fixes land on public `main` when the fix card is DONE. Anyone can therefore compare the
deployed SHA with `main` and learn whether a public fix is already deployed (deploy-lag window).

## Options (decide before production)
1. Keep as is (common practice; accept the risk, keep deploy lag short).
2. Public `/health` serves only a coarse value (e.g. `ok` or release tag); the full SHA is served on an internal
   endpoint / network path that only the deploy check reaches.
3. Serve the SHA only on staging (`APP_ENV`), not production.

## Recommendation
Option 2 or 3 for production; option 1 is fine for staging. Decide inside T-0053 or the production-hardening card.
