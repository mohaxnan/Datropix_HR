# web/keycloak-theme — Datropix login theme as code (T-0095, ADR-0017 R8)

The Keycloak pages that take passwords and codes (sign in, OTP set-up / verify, recovery codes, forgot / reset
password, verify e-mail, error, page expired, sign out) in the Datropix look: **Arabic default, English, full RTL**,
the same design tokens and font as `web/`. Keycloak serves it; it is not part of the React bundle.

| Path | What |
|------|------|
| `datropix/login/theme.properties` | `parent=base` (Keycloak's unstyled templates), locales `ar,en` |
| `datropix/login/template.ftl` | the page layout for **every** login page (also pages not overridden here) |
| `datropix/login/dtx.ftl` | shared macros: icons (inline SVG), alert, field error, password input, submit button |
| `datropix/login/*.ftl` | the overridden pages (one per screen) |
| `datropix/login/messages/messages_{ar,en}.properties` | all copy (draft by claude-web, **claude-ux review**) |
| `datropix/login/resources/css/login.css` | hand-written styles: tokens + logical properties only (Stylelint, same rules as `web/src`) |
| `datropix/login/resources/css/tokens.css`, `fonts.css`, `fonts/*` | **generated** by `npm run keycloak-theme -w @datropix/web` from `@datropix/design-tokens` and `@fontsource` — committed, drift-tested |
| `datropix/login/resources/js/login.js` | the only script: show/hide password, submit-once, recovery codes copy/download/print, language menu, front-channel logout continue |
| `theme.test.ts` | offline guards (run with the web tests) |
| `docs/screenshots/*.jpg` | every screen from a live local Keycloak 26.8.2 (synthetic users, throwaway stack) |

## Security rules (ADR-0017 R8 — claude-security reviews every change here)
- **No inline script**: no `<script>` without `src`, no `on*=` attributes, no `javascript:` URLs. Keycloak's base
  template starts its session checks from inline scripts; `login.js` starts them instead (`authChecker.js` from the
  parent theme). Base pages that still contain inline code are either overridden here or unreachable with our realm
  settings — the list is pinned in `theme.test.ts` (**re-check it on every Keycloak upgrade**).
- **No inline style** (`style=`), so the CSP can say `style-src 'self'`.
- **Strict CSP `<meta>`** in `template.ftl`: `default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' data:`
  (`data:` = the TOTP QR code PNG); `font-src`/`connect-src`/`frame-src 'self'`; `base-uri 'none'`; `object-src 'none'`.
  The realm's CSP header (frame-ancestors, form-action, ...) still applies on top.
- **Only sanitized HTML**: the only `?no_esc` is on `kcSanitize(...)` output (Keycloak server messages). The realm's
  `displayNameHtml` (HTML from config) is never rendered; the plain `displayName` is, escaped.
- `login.js` writes text only (`textContent`), never HTML.
- Fonts are self-hosted (no Google Fonts / CDN).

## Run it
```sh
bash infra/docker/keycloak/up.sh      # dev stack mounts this folder read-only at /opt/keycloak/themes/datropix
```
The realms select it with `"loginTheme": "datropix"`. `start-dev` has theme caching off: edit a `.ftl`/`.css`, reload.
After changing tokens or fonts: `npm run keycloak-theme -w @datropix/web` and commit the generated files.

## Not here (yet)
- Account console (`keycloak.v3`, a React app shipped by Keycloak) keeps Keycloak's look; our app links to it only
  for password / OTP management until Part B (T-0093). See the card for the decision.
- E-mail templates (verify / reset mails) — separate card.
- Production packaging (theme JAR or image layer in `infra/modules/keycloak`) — claude-devops follow-up.
