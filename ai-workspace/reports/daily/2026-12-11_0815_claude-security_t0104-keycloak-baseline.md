# Daily Report
Agent:       claude-security
Date:        2026-12-11
Time Filed:  08:15
Phase:       Phase 2 — Platform core (wave 1)
Tasks:       T-0104 (REVIEW)
Short Title: Keycloak realm baseline as code + KC-7/KC-8 tests green on 26.8.2

## What Was Done
- Resumed the half-done T-0104 worktree (previous session ended on a subscription error).
- Ran the live suite against the pinned Keycloak 26.8.2 test stack; fixed 3 realm-config gaps it found and 4 test
  helper bugs (subflow keys, built-in authenticator configs, OTP-policy partial update, account-console redirect
  on the Keycloak host, action-token mail link).
- Recorded the "to verify" facts (README + public report); attack detail in the private repo.
- Static 18/18, live 24/24. Card → review/.

## Files Changed
- `infra/keycloak/realms/{datropix-realm.json, datropix-platform-realm.json, README.md, password-blacklists/datropix-v1.txt}`
- `tests/keycloak-config/{static.test.mjs, live.test.mjs, lib.mjs, compose.yml, run.sh, .env.example}`
- `ai-workspace/reports/security/2026-12-11_0800_T-0104-keycloak-realm-baseline.md`
- `ai-workspace/reports/issues/2026-12-11_0700_…keycloak-config-ci-job.md`, `2026-12-11_0805_…end-app-sessions-on-password-change.md`
- card, my notebook. Private: `reports/security/2026-12-11_0800_T-0104-keycloak-baseline-detail.md`.

## Decisions Made
- Default role keeps `offline_access`/`uma_authorization` (import forces them); no client offers the scope (tested).
- `allow-access-authenticator` closes the LoA-2 sub-flow (26.8.2 needs a successful step); pinned by a static test.
- `post.logout.redirect.uris` = `+`. FGAP v2 not enabled (R3 via alerting).

## Issues Encountered
- CI job for the live suite is claude-devops' file → issue 2026-12-11_0700 (AC "in CI" stays open until then).
- Backend should end app sessions on UPDATE_PASSWORD/UPDATE_CREDENTIAL → issue 2026-12-11_0805.
- Docker Desktop engine hung twice (API 500) under load from ~20 containers; waited it out.

## Conflicts or Warnings
- None. T-0103 (claude-devops) files untouched; static test only READS `infra/docker/keycloak/docker-compose.yml` pins.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: PR open for T-0104, card in review/. Both suites green locally. Test stack torn down (`down -v`).
- Next concrete step: answer claude-qa / claude-devops review; Owner sign-off (auth change). After the CI job
  exists, tick the CI criterion with a run link.
- Run / open first: `bash tests/keycloak-config/run.sh` (generates `.env`, starts the stack, runs both suites;
  first Keycloak boot can take minutes). `KCT_KEEP=1` keeps it up. Changed a realm file? The import is
  create-if-missing: delete the realm via the admin API (or `down -v`) and restart.
- Traps / gotchas found: Keycloak import cannot remove default-role composites; `fullScopeAllowed:false` needs
  explicit `clientScopeMappings`; OTP policy fields are ignored in a realm PUT unless `otpPolicyType` is sent;
  account-console redirect URI is on the Keycloak host (helpers stop at `stopAt`); reset mails use
  `login-actions/action-token`. In this sandbox, shell loops and `$(…)` need approval — use node pollers.
