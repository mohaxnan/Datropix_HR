# infra/docker/demo — one-command local demo (T-0115)

LOCAL ONLY. Synthetic data only (invented company, `.test` e-mails, generated throwaway passwords). Never staging or
production: those run from `infra/envs` + `infra/modules` in AWS KSA (ADR-0004).

## Use it
```powershell
powershell -ExecutionPolicy Bypass -File scripts\demo-up.ps1      # Windows (runs scripts/demo-up.sh with Git Bash)
powershell -ExecutionPolicy Bypass -File scripts\demo-down.ps1    # stop + remove the volumes
```
```sh
bash scripts/demo-up.sh          # macOS / Linux / Git Bash
bash scripts/demo-down.sh        # stop + remove volumes;  --purge also deletes .env (new passwords next time)
```
Then open the printed web address (default <http://localhost:5180>).

| User | Role | Password (in `infra/docker/demo/.env`) | First sign-in |
|------|------|----------------------------------------|---------------|
| `tenant.admin` | company OWNER (scope ALL) | `DEMO_TENANT_ADMIN_PASSWORD` | sets up TOTP (owner ⇒ MFA, ADR-0017 D5), then saves recovery codes |
| `employee.demo` | EMPLOYEE (own data) | `DEMO_EMPLOYEE_PASSWORD` | password only |

Seeded company: «شركة داتروبكس التجريبية» with two legal entities (Riyadh, Jeddah; invented numbers in valid formats),
the five default roles with the registry's default permissions, company display names. Re-running `demo-up` changes
nothing; `demo-down` + `demo-up` = clean data again.

## What runs
| Piece | Where | Port (knob) |
|-------|-------|-------------|
| App PostgreSQL 17.6 (roles + `datropix` DB, same init as `infra/docker/docker-compose.yml`) | container `db` | 127.0.0.1:55440 (`DEMO_DB_PORT`) |
| Keycloak 26.8.2, `start-dev`, realm baseline `infra/keycloak/realms` (T-0104), theme `web/keycloak-theme/datropix` (T-0095, mounted only if present) | container `keycloak` | 127.0.0.1:58280 (`DEMO_KC_PORT`) |
| Keycloak's own PostgreSQL | container `kc-db` (internal network, not published) | — |
| Mail catcher (verify / reset mails; nothing is delivered) | container `mail` | 127.0.0.1:58225 (`DEMO_MAIL_PORT`) |
| API (`backend/bins/api`, debug build) | host process | 127.0.0.1:58300 (`DEMO_API_PORT`) |
| Web dev server (Vite; forwards `/v1` + `/health` to the API) | host process | localhost:5180 (`DEMO_WEB_PORT`) |

Own compose project `datropix-demo` (`DEMO_PROJECT`), own ports: it never touches `datropix-local` (55432),
`datropix-keycloak-local` (58080) or the KC config-test stack (58181). Knobs go in the environment or in `.env`.

## Memory budget (< 6 GB)
| Piece | Limit / typical |
|-------|-----------------|
| Keycloak | 1536 MiB limit (JVM heap ≈ 1 GiB) |
| App PostgreSQL / Keycloak PostgreSQL | 256 MiB limit each |
| Mail catcher | 128 MiB limit |
| API | ≈ 50–100 MiB |
| Vite dev server | ≈ 300–500 MiB |
| **Running total** | **≈ 2.5–3 GiB** (container limits 2.1 GiB) |
| Measured 2026-12-11 after a sign-in (`docker stats`) | Keycloak 759 MiB, app PG 50 MiB, KC PG 59 MiB, mail 13 MiB = **0.9 GiB** of containers |
| First run only: `cargo build` of the API | +2–3 GiB for a few minutes (no limit needed afterwards) |

Docker Desktop needs at least 3 GB for its VM (Settings → Resources) when nothing else runs in it.

## Files
| File | What |
|------|------|
| `compose.yml` | the containers (every password `${VAR:?}`: no default password) |
| `compose.theme.yml` | overlay mounting the login theme; added by `demo-up.sh` only if the theme folder exists |
| `keycloak-setup.mjs` | creates the two Keycloak users, writes the `datropix-api` / `datropix-provisioning` client secrets into `.env` (Node built-in fetch, never prints secrets) |
| `seed.sql` | the synthetic company (psql inside the `db` container; same role pattern as the restore-drill seed) |
| `smoke-login.mjs` | browser check of the whole chain (below) |
| `.env` | generated passwords + client secrets (gitignored by the root `.env` rule; `demo-up` refuses if it is not ignored) |
| `.state/` | logs (`api.log`, `web.log`, `migrate.log`), pids, smoke screenshots (gitignored) |

## Smoke test (whole chain in a real browser)
```sh
npm ci --prefix tests/e2e && npx --prefix tests/e2e playwright install chromium    # once
node infra/docker/demo/smoke-login.mjs            # screenshots → infra/docker/demo/.state/screens
```
web → `/v1/auth/login` → Keycloak (Arabic, RTL) → password → MFA step-up (TOTP set-up) → `/v1/auth/callback` →
session → company screen shows both legal entities. Run it on a fresh demo (`demo-down` + `demo-up`): it enrols TOTP
for `tenant.admin`, which you would otherwise do yourself with an authenticator app.

Screenshots of a passing run (2026-12-11): `docs/screenshots/` — Arabic login, company profile, legal entities,
settings, audit log (with the two sign-ins).

**Known gap (claude-security, realm baseline):** the realm CSP header `form-action 'self'` makes Chrome block the
redirect from Keycloak back to the web app, so no browser could finish a sign-in. `keycloak-setup.mjs` adds the demo
web origin to `form-action` on the LOCAL demo realm only (git realm files unchanged). Issue:
`ai-workspace/reports/issues/2026-12-11_1800_claude-devops_T-0115-csp-form-action-blocks-browser-login.md`.

**Known gap (claude-web, T-0096):** the web app has no sign-in wiring yet (on 401 it shows «انتهت الجلسة» instead of
starting `/v1/auth/login`, and there is no `/auth/callback` route). Until then a person cannot sign in from the web app
alone; the smoke test plays the web's part with same-origin `fetch()` calls. Issue:
`ai-workspace/reports/issues/2026-12-11_1800_claude-devops_T-0115-web-sign-in-wiring.md`.

## Troubleshooting
- **Keycloak slow on first start**: it builds its config on first boot (minutes on a busy laptop); `up` waits up to 25 min.
- **Port in use**: set another `DEMO_*_PORT` (environment or `.env`), then `demo-down` + `demo-up` (the redirect URI
  inside Keycloak is set at import from `DEMO_WEB_PORT`).
- **"refusing: … is not gitignored"**: the root `.gitignore` must keep the `.env` rule.
- **Back-channel logout** (Keycloak → API) is not wired locally (the API listens on 127.0.0.1; T-0093 part 2).
