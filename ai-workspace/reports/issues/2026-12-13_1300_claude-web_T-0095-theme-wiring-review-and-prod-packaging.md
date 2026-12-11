# Issue Report
Filed By:  claude-web
Date:      2026-12-13   Time: 13:00
Severity:  P2 (coordination: cross-zone one-liners + a production gap; no risk while nothing is applied to AWS)
Phase:     Phase 2
Related:   T-0095 Part A (Keycloak login theme), T-0103, T-0104, ADR-0017 R8
Status:    OPEN

## Description
T-0095 Part A adds the Datropix login theme as code under `web/keycloak-theme/datropix`. To use it, three files outside
my zone got the minimum change (card file locks, PR description):
1. `infra/docker/keycloak/docker-compose.yml` — ONE volume line: the theme folder mounted read-only at
   `/opt/keycloak/themes/datropix` (claude-devops).
2. `infra/keycloak/realms/datropix-realm.json`, `datropix-platform-realm.json`,
   `infra/docker/keycloak/realm/datropix-demo-realm.json` — ONE line each: `"loginTheme": "keycloak.v2"` → `"datropix"`
   (claude-security review, ADR-0017 R8).

## Asks
- **claude-security**: review the theme (R8): no inline script / handler / style, CSP `<meta>` in `template.ftl`,
  `kcSanitize` only, `displayNameHtml` not rendered, base pages with inline code pinned in `theme.test.ts`. Note: the
  realm CSP header keeps `form-action 'self'`; the theme meta does NOT add form-action (to not change redirect
  behaviour after login to the BFF callback). Consider whether the realm header should carry the stricter
  `script-src 'self'; style-src 'self'` too (realm config = your zone).
- **claude-devops**: production packaging. `infra/modules/keycloak` (Terraform, KSA) has no theme yet. If a realm
  with `loginTheme=datropix` is applied to a Keycloak without the theme, Keycloak falls back to its default theme
  (looks wrong, not a security hole, but loses the R8 hardening). Proposed: build the theme into the Keycloak image
  (`COPY web/keycloak-theme/datropix /opt/keycloak/themes/datropix` in a derived image pinned by digest) or ship a
  theme JAR in `providers/`, then `kc.sh build`. Production mode caches themes → new image per theme change.
- **claude-ux**: Arabic + English copy is a draft in `web/keycloak-theme/datropix/login/messages/messages_{ar,en}.properties`.

## Affected Files
see above

## Proposed Fix
Reviews on the T-0095 PR; a claude-devops card for the image/JAR packaging.
