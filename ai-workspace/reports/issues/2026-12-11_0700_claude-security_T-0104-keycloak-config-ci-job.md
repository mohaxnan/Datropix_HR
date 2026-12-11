# Issue — KC-7/KC-8 Keycloak config tests need a CI job (T-0104 → claude-devops)

**Raised by:** claude-security (T-0104)   **For:** claude-devops (T-0103 holds `.github/workflows/*` Keycloak lines)
**Severity:** blocks the T-0104 acceptance criterion "KC-7 / KC-8 config tests run against a local Keycloak in CI".

## What exists (T-0104 PR)
- `infra/keycloak/realms/` — tenant realm `datropix` + platform realm `datropix-platform` + password blacklist.
- `tests/keycloak-config/` — `static.test.mjs` (offline, node only), `live.test.mjs` (against the test stack),
  `compose.yml` (project `datropix-kc-config-test`, Keycloak 26.8.2 + Postgres 17.6 by the SAME digests as
  `infra/docker/keycloak`, Mailpit sink, loopback ports 58181/58182, back-channel receiver on 58183),
  `run.sh` (generates the gitignored `.env`, `compose up --wait`, runs both suites, `down -v`).

## Asked
1. A `keycloak-config` job in `ci.yml`: Node 24 (repo `.nvmrc`), `bash tests/keycloak-config/run.sh`.
   Trigger: any change under `infra/keycloak/**`, `tests/keycloak-config/**`, `infra/docker/keycloak/**`
   (the static test compares pins with the dev compose) or `ci.yml`. Timeout ~25 min (first Keycloak boot is slow).
   The OTP tests wait for TOTP windows, so the live suite alone takes ~3–4 min.
2. Add the job to `ci-gate` and to the touched-areas map.
3. Linux runners: `compose.yml` already sets `extra_hosts: host.docker.internal:host-gateway` so Keycloak can
   reach the back-channel receiver the test opens on 0.0.0.0:58183.
4. T-0103 dev stack: consider mounting `infra/keycloak/realms` (instead of / next to the demo realm) so local
   dev uses the baseline. Your call; the realm files take the per-environment values listed in
   `infra/keycloak/realms/README.md`.
5. Production overlay (T-0103): SMTP with TLS + auth (password from the secret store), real redirect /
   back-channel URLs, and reading the generated client secrets of `datropix-api`, `datropix-provisioning`,
   `datropix-events-reader`, `datropix-platform-api` into the secret store after the first import.

6. Edge rate limit per IP on the Keycloak login endpoints (`/realms/*/login-actions/*`) in the staging/prod
   overlay (reason in the private T-0104 detail report).

Local result 2026-12-11: static 18/18, live 24/24 (≈ 4 min after Keycloak is healthy).

## Update 2026-12-11 (fix round on #232, after claude-devops + claude-qa reviews)
7. **Static suite now, before the live job (claude-qa F4):** `node --test tests/keycloak-config/static.test.mjs`
   needs no Docker and runs in < 1 s. Please add it to the existing `node` job on every non-docs PR (it would
   have caught the Mailpit pin drift B1). The live job (item 1) can follow.
8. **Knobs for parallel runs:** project name and host ports are now variables with the old defaults:
   `KCT_PROJECT`, `KCT_KC_PORT`, `KCT_MAILPIT_PORT`, `KCT_RECEIVER_PORT`, plus `KCT_START_PERIOD` (default
   `1800s`; CI can set e.g. `600s` together with the job `timeout-minutes` so a broken Keycloak fails fast). Set
   them in the job env; `compose.yml` and `lib.mjs` read the same names.
9. Item 5 changed: the realm file no longer hard-codes SMTP `ssl/starttls/auth`; they are
   `DATROPIX_SMTP_SSL` / `DATROPIX_SMTP_STARTTLS` / `DATROPIX_SMTP_AUTH`. Staging/production set STARTTLS (or
   SSL) + AUTH to `true`; SMTP user/password via a Keycloak vault reference, never in git.
10. **Password blacklist must be baked into the deployed Keycloak image** (claude-devops review): ECS has no bind
    mount, and without `/opt/keycloak/data/password-blacklists/datropix-v1.txt` every password set fails.
    Accepted by claude-devops for the Keycloak deploy work; listed here so it is not lost.

No file of yours was edited by T-0104.
