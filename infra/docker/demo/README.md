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

### Fast start on Windows — no compiling (prebuilt bundle, T-0155)
Every push to `main` (and a manual run) of the workflow **release build + perf** (`.github/workflows/perf.yml`) builds
optimised Windows binaries + the built web app into the artifact `demo-bundle-windows-x64` (kept 7 days). The same
run seeds a fresh database with them and starts the api, so a bundle is tested before anyone uses it.
```sh
git checkout main && git pull
bash scripts/demo-up.sh --fetch      # downloads the bundle of THIS commit (GitHub CLI `gh`, signed in), then starts
```
`--fetch` takes only bundles of this repository's (`origin`) perf.yml runs from a push to `main` (never a pull-request
run). When the checked-out commit has none (a docs-only commit does not start perf.yml), it takes the newest earlier
main bundle whose code paths (backend, web, packages, infra/docker/demo, infra/keycloak, demo-up.sh) are the same (T-0162).
Without `gh`: download the artifact from the run page (Actions → release build + perf → the run of your commit),
unzip it, then `bash scripts/demo-up.sh --prebuilt <folder>`. A bundle of another commit is used only when the
backend/web code is the same; otherwise demo-up stops and prints the three ways out (`--fetch`, `git checkout
<bundle commit>`, or `DEMO_ALLOW_STALE_BUNDLE=1`). A database set up by a newer build than the binaries fails at the
migrations with a hint (use the newer bundle, or `demo-down` for clean data).

Six synthetic people, so nobody approves his own request (T-0132). Passwords are generated once into
`infra/docker/demo/.env` (gitignored, never printed, never committed).

| User | Role (scope) | Employee record | What they do in the demo | Password variable | First sign-in |
|------|--------------|-----------------|--------------------------|-------------------|---------------|
| `tenant.admin` | OWNER (ALL) | none | approves payroll runs and EOS settlements; company set-up | `DEMO_TENANT_ADMIN_PASSWORD` | TOTP set-up (owner ⇒ MFA, ADR-0017 D5) |
| `hr.demo` | HR administrator (ALL) | an HR specialist | 2nd approval step (HR) of leave, corrections, loans, letters; records violations | `DEMO_HR_PASSWORD` | TOTP set-up (hr_admin ⇒ MFA) |
| `payroll.demo` | HR officer (ALL) + `payroll_officer` (ALL: every `payroll.*` code) | an accountant | prepares, calculates, sends and locks payroll runs | `DEMO_PAYROLL_PASSWORD` | password only |
| `manager.demo` | Manager (TEAM) + Employee (SELF) | the general manager, direct manager of every employee | 1st approval step (direct manager) | `DEMO_MANAGER_PASSWORD` | password only |
| `employee.demo` | Employee (SELF) | one report of the manager (UAT: EMP-0027) | self-service: requests, payslips, custody, letters | `DEMO_EMPLOYEE_PASSWORD` | password only |
| `employee2.demo` | Employee (SELF) | another report of the manager | a second employee (refusals, own data only) | `DEMO_EMPLOYEE2_PASSWORD` | password only |

Roles are **not** a hand-kept list: `demo-seed-access roles` creates the five default roles from the code registry
(`access::roles::sync_system_roles`, the same call a new company gets) plus `payroll_officer` (every registered
`payroll.*` code), assigns the table above (`backend/bins/api/src/demo.rs`) and fails if a catalog permission reaches
nobody. CI test `backend/bins/api/tests/demo_seed.rs` checks the same against all migrations, so a new module's
permissions (notifications 0027, reports 0028, …) reach the demo the day they are registered.

Seeded company: «شركة داتروبكس التجريبية» with two legal entities (Riyadh, Jeddah; invented numbers in valid formats),
company display names, 40 synthetic employees, leave balances + requests, a month of attendance, payroll
(**last month LOCKED** with payslips — approved by the owner through the real approvals engine and the worker, locked
by the payroll officer; **this month one open DRAFT**), loans + an EOS draft, custody + violations, daily alerts.
Newer screens (`seed-modules.mjs`, through the running api as `tenant.admin`): 4 work patterns (evening, split, night
over midnight, flexible hours), a roster published from tomorrow (standing, two-week temporary incl. `employee.demo`,
one rest day) plus one standing change left as a **draft**; 7 tasks (open, in progress, waiting, done, cancelled, one
with a checklist for `hr.demo`, one urgent for `manager.demo`); the company-defined request type «طلب رحلة عمل /
Business trip request» with a 5-field form, published (fallback chain: HR admin).
Re-running `demo-up` changes nothing (also on a database seeded by an older demo: the newer screens are added);
`demo-down` + `demo-up` = clean data again.

**Sign-in settings after a realm change (T-0162).** Keycloak's `--import-realm` skips a realm that already exists, so
a demo database made before a change of `infra/keycloak/realms/datropix-realm.json` would keep the old sign-in
settings (2026-12-13: the pre-T-0139 realm made `employee.demo` enrol TOTP). `demo-up` remembers the file's sha256
(`.state/realm-datropix.sha256`) after a good set-up. When it differs (or is missing) and the realm already has demo
users, `keycloak-realm-upgrade.mjs` backs up the Keycloak database (`.state/keycloak-backup-<UTC>.dump`), deletes realm
`datropix`, restarts Keycloak (it imports the current file) and puts the six demo users back **with their ids** (the
app's `users.kc_subject` link, set once by a trigger, is never touched); passwords come from `.env` again. Users who
had an authenticator app must link it again at their next sign-in. Any failure stops with the backup path and the
restore command. Same file → nothing happens; a fresh database → the normal way. CI: job `keycloak-live` runs it from
the pre-T-0139 realm and signs in a password-only user without enrolment.

## What runs
| Piece | Where | Port (knob) |
|-------|-------|-------------|
| App PostgreSQL 17.6 (roles + `datropix` DB, same init as `infra/docker/docker-compose.yml`) | container `db` | 127.0.0.1:55440 (`DEMO_DB_PORT`) |
| Keycloak 26.8.2, `start-dev`, realm baseline `infra/keycloak/realms` (T-0104), theme `web/keycloak-theme/datropix` (T-0095, mounted only if present) | container `keycloak` | 127.0.0.1:58280 (`DEMO_KC_PORT`) |
| Keycloak's own PostgreSQL | container `kc-db` (internal network, not published) | — |
| Mail catcher (verify / reset mails; nothing is delivered) | container `mail` | 127.0.0.1:58225 (`DEMO_MAIL_PORT`) |
| File storage (T-0111 F0): private S3-compatible SeaweedFS, see [../storage/README.md](../storage/README.md) | container `storage` (own network) | 127.0.0.1:58333 (`DEMO_S3_PORT`) |
| API (`backend/bins/api`, debug build) | host process | 127.0.0.1:58300 (`DEMO_API_PORT`) |
| Worker (`backend/bins/worker`, role `app_worker`, `WEB_ORIGIN` = the web address): applies approval decisions (leave, corrections, payroll runs, loans, EOS, letters + their PDF, violations), step timeouts, daily alerts | host process | — (log `.state/worker.log`) |
| Web dev server (Vite; forwards `/v1` + `/health` to the API) | host process | localhost:5180 (`DEMO_WEB_PORT`) |

Own compose project `datropix-demo` (`DEMO_PROJECT`), own ports: it never touches `datropix-local` (55432),
`datropix-keycloak-local` (58080) or the KC config-test stack (58181). Knobs go in the environment or in `.env`.

## Memory budget (< 6 GB)
| Piece | Limit / typical |
|-------|-----------------|
| Keycloak | 1536 MiB limit (JVM heap ≈ 1 GiB) |
| App PostgreSQL / Keycloak PostgreSQL | 256 MiB limit each |
| Mail catcher | 128 MiB limit |
| File storage | 256 MiB limit (not measured yet) |
| API | ≈ 50–100 MiB |
| Worker | ≈ 30–80 MiB |
| Vite dev server | ≈ 300–500 MiB |
| **Running total** | **≈ 2.5–3 GiB** (container limits 2.4 GiB) |
| Measured 2026-12-11 after a sign-in (`docker stats`) | Keycloak 759 MiB, app PG 50 MiB, KC PG 59 MiB, mail 13 MiB = **0.9 GiB** of containers |
| First run only: `cargo build` of the API | +2–3 GiB for a few minutes (no limit needed afterwards) |

Docker Desktop needs at least 3 GB for its VM (Settings → Resources) when nothing else runs in it.

## Files
| File | What |
|------|------|
| `compose.yml` | the containers (every password `${VAR:?}`: no default password) |
| `compose.theme.yml` | overlay mounting the login theme; added by `demo-up.sh` only if the theme folder exists |
| `keycloak-setup.mjs` | creates the six Keycloak users, writes the `datropix-api` / `datropix-provisioning` client secrets into `.env` (Node built-in fetch, never prints secrets) |
| `keycloak-password.mjs` | T-0292: draws a new generated password when Keycloak's blacklist filter refuses one by chance (about 1 in 2,200); "generated" is judged by the shape (24 letters and digits), so a chosen value of that shape may be replaced too; the new one is saved in `.env` |
| `demo-users.mjs` | the six synthetic users (one list for the two Keycloak scripts) |
| `keycloak-realm-upgrade.mjs` | T-0162: rebuilds realm `datropix` when its file changed since the last set-up (backup, users back with their ids); loopback Keycloak only |
| `tests/realm-upgrade.live.mjs` | live check of the upgrade, run by CI job `keycloak-live` |
| `seed.sql` | the synthetic company, its six users + memberships (psql inside the `db` container; same role pattern as the restore-drill seed) |
| `backend/bins/api/src/bin/demo-seed-*.rs` | the rest of the data through the real service code; each refuses unless `APP_ENV=local` |
| `seed-modules.mjs` | shifts + roster, tasks, one custom request type through the api (a 15-minute admin session row written and deleted by `demo-up.sh`; token only in the environment; prints counts) |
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

Sign-in from the web app works: the web has its `/auth/callback` route and starts `/v1/auth/login` (the earlier
"no sign-in wiring" gap of T-0096 is closed). `smoke-login.mjs` still drives the chain with same-origin `fetch()`
calls for speed; a person simply opens the web address and clicks sign-in.

## Troubleshooting
- **Keycloak slow on first start**: it builds its config on first boot (minutes on a busy laptop); `up` waits up to 25 min.
- **Port in use**: set another `DEMO_*_PORT` (environment or `.env`), then `demo-down` + `demo-up` (the redirect URI
  inside Keycloak is set at import from `DEMO_WEB_PORT`).
- **"refusing: … is not gitignored"**: the root `.gitignore` must keep the `.env` rule.
- **Back-channel logout** (Keycloak → API) is not wired locally (the API listens on 127.0.0.1; T-0093 part 2).
- **"the approval was not applied in time: is the worker running?"** (payroll seed): read `.state/worker.log`; the
  worker connects as `app_worker` with the generated `DEMO_APP_ROLE_PASSWORD`. Re-run `demo-up` (idempotent).
- **An approved request stays pending**: the worker is not running (`.state/worker.pid`); re-run `demo-up`.
- **403 on a screen for every user**: a module added a permission that is in no role; `demo-seed-access roles`
  names it and stops. Register it in the module's `PERMISSIONS` (it then reaches the owner at least).
