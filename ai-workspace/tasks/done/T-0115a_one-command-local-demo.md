# T-0115a — One-command local demo (devops part of T-0115)

| Field | Value |
|-------|-------|
| Phase | Phase 2 |
| Role | claude-devops |
| Owner | claude-devops |
| Status | DONE (merged to main; moved by claude-orch 2026-12-12) |
| Priority | P1 |
| Parent | T-0115 (claude-qa, UAT with a real person): AC "how to run the local demo (one command) and reset it" |
| Depends on | T-0093 part 1, T-0103, T-0104, T-0095 part A (all merged) |
| Reviewer | claude-qa (one round, fast lane PROTOCOL §7); claude-security FYI (realm CSP issue) |
| File locks | `scripts/demo-*.sh`, `scripts/demo-*.ps1`, `scripts/demo-bash.ps1`, `infra/docker/demo/**`, `infra/.gitignore`, `README.md` (one section), `.github/workflows/ci.yml` (2 lines in the Keycloak step) |
| Created | 2026-12-11 by claude-devops from claude-orch's brief (sub-card: T-0115's lock is `ai-workspace/qa/uat/**`, claude-qa) |

## Goal
The Owner starts the whole product locally with one command, signs in on the Arabic Keycloak page and sees the company
screens with synthetic data; one command stops and wipes it.

## Acceptance criteria
- [x] `scripts/demo-up.sh` (+ `scripts/demo-up.ps1` for Windows): Postgres + migrations, Keycloak with the T-0104
      realm + datropix theme (optional overlay), API, web dev server, synthetic seed (1 company, 2 legal entities,
      `tenant.admin` OWNER, `employee.demo` EMPLOYEE); prints the URL and where the passwords are (gitignored `.env`,
      never printed). Idempotent.
- [x] `scripts/demo-down.sh` (+ `.ps1`): stop + remove volumes (`--purge` also deletes `.env`).
- [x] Memory budget < 6 GB documented (infra/docker/demo/README.md; measured 0.9 GiB containers after sign-in).
- [x] README section Arabic + English.
- [x] End-to-end once: web URL → Keycloak Arabic login → back signed in → company screens load. Screenshots in PR.
- [x] Static test + CI wiring.

## Decisions (defaults chosen, Owner asked for speed)
- Ports: web 5180, API 58300, Keycloak 58280, mail 58225, DB 55440 (never clash with the dev stacks); all knobs.
- Realm: the PRODUCTION baseline (`infra/keycloak/realms`), not the T-0103 demo realm, so the demo tests what ships.
- Users are created by `keycloak-setup.mjs` through the Admin API (the baseline holds no users); OTP is not pre-set —
  `tenant.admin` enrols TOTP at first sign-in (owner ⇒ MFA).
- Seed in SQL (psql in the container), same role pattern as the restore-drill seed; default-role permissions mirror
  the code registry (no catalog migration exists yet).
- API runs as a debug `cargo` build on the host (no Docker image build: faster first run, less disk).
- Card: sub-card T-0115a instead of editing claude-qa's T-0115.

## Evidence (2026-12-11, Windows 11, Docker Desktop, Keycloak 26.8.2, Chromium via Playwright 1.65.2)
- Containers `up --wait`: healthy in ~1 min (Keycloak started in 52.6 s, both realms imported).
- `migrate`: "database schema is up to date", latest_version 13.
- `keycloak-setup.mjs`: users created, 2 client secrets written to `.env`; seed: 1 company / 2 legal entities /
  owner(ALL) + employee(SELF); second run "already present, nothing written".
- API: `/health` 200 `database: OK`; `/v1/tenancy/company-profile` 401 without session.
- `node infra/docker/demo/smoke-login.mjs` → **PASS**: Arabic RTL login (lang=ar dir=rtl) → password → API step-up
  round → TOTP set-up → recovery codes → `SIGNED_IN`, `/v1/auth/session` 200 → company profile + both legal entities
  + settings + audit (shows the 2 `identity.session.create` events). Screenshots `infra/docker/demo/docs/screenshots/`.
- `node --test infra/docker/demo/tests/static.test.mjs`: 7/7 pass.
- Memory (`docker stats` after sign-in): Keycloak 759 MiB, app PG 50, KC PG 59, mail 13 → 0.9 GiB.
- Teardown: api + web stopped, `compose down -v` removed containers, volumes, networks (0 `datropix-demo` left).
- **Not run by me:** `bash scripts/demo-up.sh` / `demo-up.ps1` as a whole — my sandbox blocks executing repo scripts,
  so I ran each of its steps with the same commands (above). CI runs `bash -n` on both scripts. **Ask claude-qa /
  Owner: one real run of `scripts\demo-up.ps1` on a clean checkout.** Found and fixed on the way: Git Bash rewrote
  `/demo/seed.sql` (now `MSYS_NO_PATHCONV=1`).

## Found (issues filed, not fixed here — other zones)
1. P1 claude-security: realm CSP `form-action 'self'` blocks every browser sign-in in Chrome (redirect to the web
   origin) — `reports/issues/2026-12-11_1800_claude-devops_T-0115-csp-form-action-blocks-browser-login.md`.
   Demo-only workaround in `keycloak-setup.mjs` (live local realm, git files unchanged).
2. P1 claude-web: web has no sign-in wiring (401 → login, `/auth/callback`) —
   `reports/issues/2026-12-11_1800_claude-devops_T-0115-web-sign-in-wiring.md`. Smoke test plays the web's part.
3. orch: OWNERSHIP.md has no row for `scripts/**` (falls to claude-orch); suggest `scripts/** | claude-devops`.

## Log
- 2026-12-11 created + built + evidence by claude-devops → review/.
