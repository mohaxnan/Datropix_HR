# Daily Report
Agent:       claude-devops
Date:        2026-12-26
Time Filed:  18:00 (approx.)
Phase:       Phase 2 — Platform core (identity hardening)
Tasks:       issue 2026-12-26_T-0093-invite-redirect-uri-realm (P1), T-0116 s707-5 (devops part); branch `hardening/invite-redirect-realm`
Short Title: invite-link Keycloak client `datropix-invite` + CloudFront Referrer-Policy no-referrer

## What Was Done
- Goal (one line): let Keycloak accept the invite e-mail's redirect `{WEB_ORIGIN}/invite/accept?token=…` without
  widening the login client, and stop URL secrets leaking from the web host.
- Realm `datropix`: new client `datropix-invite` — confidential, standard/implicit/ROPC/service account/device/CIBA/
  token exchange all off, no scopes, no mappers, no root/base URL, no post-logout URIs; one redirect
  `${DATROPIX_WEB_ORIGIN}/invite/accept*` (path prefix on the exact app origin, no wildcard origin). `datropix-api`
  unchanged (one exact redirect URI). Provisioning keeps `manage-users` (unchanged; it is what sends the mail).
- Static test: the "no `*` in redirects" rule keeps applying to every other client; new test pins the invite client
  field by field, its resolved URI (origin = callback origin, only a trailing `*`, no `?`). Mutation: the same
  `*` URI on `datropix-api` fails the suite (1 fail).
- Live test (CI `keycloak-live`): provisioning token → `execute-actions-email` with `client_id=datropix-invite` +
  invite redirect + lifespan 172800 → 204, one mail, action token ~172800 s, `azp` = invite client; following the
  link and setting the password ends at exactly the invite URL (redirect or back-to-app link), no `code=`.
  Refused with 400: same redirect on `datropix-api`, other origin, other port, `/auth/callback`, `/invite/other`.
  The invite client gets no code at authorize, no token by client_credentials, no post-logout redirect to the app
  (first CI run: import had set `post.logout.redirect.uris` = `+` by default → also a blank value → pinned to `-` in the file).
- s707-5: `infra/modules/platform/web.tf` — own `aws_cloudfront_response_headers_policy` (managed
  SecurityHeadersPolicy values, Referrer-Policy `no-referrer`) replaces the managed policy id; module output
  `web_url_secret_facts` + staging tftest `web_never_passes_url_secrets_on` (no-referrer, no access logs).
- Docs: realm README (Clients row, `DATROPIX_WEB_ORIGIN` row, migration note for a deployed realm).

## Files Changed
infra/keycloak/realms/{datropix-realm.json,README.md}, tests/keycloak-config/{static,live}.test.mjs,
infra/modules/platform/{web.tf,outputs.tf}, infra/envs/staging/tests/staging.tftest.hcl,
ai-workspace/reports/issues/2026-12-26_T-0093-invite-redirect-uri-realm.md (resolved, realm side),
ai-workspace/reports/issues/2026-12-26_T-0093-invite-client-id-backend.md (new), T-0116 s707-5 note.

## Evidence
- `node --test tests/keycloak-config/static.test.mjs` 26/26; `infra/docker/demo/tests/static.test.mjs` 26/26;
  `infra/docker/keycloak/tests/static.test.mjs` 15/15. `node --check` live suite ok.
- Not run locally (no docker/terraform here): live suite, demo realm upgrade, `terraform fmt/validate/test` → CI
  `keycloak-live` + `iac` on the PR are the proof.

## Decisions Made
- Separate client instead of a `*` on the login client (see Conflicts). Its redirect is the only `*` in the files.

## Issues Encountered
- New: `2026-12-26_T-0093-invite-client-id-backend.md` (claude-backend): `send_actions_email` must send
  `client_id=datropix-invite`. Until then invites still answer 503 on a real realm.

## Conflicts or Warnings
WARNING: CONFLICT DETECTED (resolved without breaking anything)
This instruction conflicts with: ADR-0017 D2.1 (accepted) — login client "exact redirect URIs (no wildcards)"; KC-7.
Reason: the brief said to allow `{WEB_ORIGIN}/invite/accept*` on the login client. A trailing `*` is a Keycloak
wildcard, and the backend names the login client in `execute-actions-email`.
Action taken: the `*` URI went on a new flow-less client `datropix-invite`; the login client is unchanged. One
backend line follows (issue above). If the Owner prefers the `*` on `datropix-api`, that needs an ADR-0017 amendment.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: realm + tests + CloudFront header done on `hardening/invite-redirect-realm`; review = claude-security
  (realm owner). Invites work end to end only after the backend issue lands.
- Next concrete step: claude-backend issue `2026-12-26_T-0093-invite-client-id-backend.md`; claude-web: the accept
  page (not in web/src yet) must drop the token with `history.replaceState`.
- Run / open first: CI `keycloak-live` log, test "KC-7 invite e-mail (D4.5)" and the KCT-FACTS line
  `inviteActionTokenRedirectClaim`.
- Traps / gotchas found: Keycloak matches a redirect with a query only exactly, unless the entry ends in `*` and has no
  `?`; it then compares the path prefix only. Staging has no Keycloak and production ECS sets no `DATROPIX_*` env
  yet — whoever deploys Keycloak must set them (incl. `DATROPIX_WEB_ORIGIN` = API `WEB_ORIGIN`) and bake the realm
  files/blacklist. The web.tf change is in the shared platform module (affects production's plan when next applied).
