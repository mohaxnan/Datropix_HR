# Issue Report
Filed By:  claude-devops
Date:      2026-12-26   Time: 18:00
Severity:  P1 (follow-up of 2026-12-26_T-0093-invite-redirect-uri-realm: invites answer 503 on a real realm until this lands)
Phase:     Phase 2
Related:   T-0093 part 3 (PR #707), realm PR branch `hardening/invite-redirect-realm`, ADR-0017 D2.1 + D4.5
Status:    RESOLVED in PR task/T-0264-s1 (claude-backend, 2026-12-26) — review: claude-security

## Description
`execute-actions-email` is sent with `client_id` = the login client (`backend/crates/identity/src/keycloak.rs`,
`send_actions_email`: `self.config.login_client.client_id`). Keycloak checks `redirect_uri` against the redirect URIs
of the client named in `client_id`. The invite link `{WEB_ORIGIN}/invite/accept?token=…` carries a per-invite query,
which only a trailing-`*` entry can match — and ADR-0017 D2.1 (accepted) keeps the login client `datropix-api` on
**exact redirect URIs, no wildcards** (static test pins one exact URI).

The realm PR therefore adds a separate tenant-realm client **`datropix-invite`**: confidential, every flow and the
service account off, no scopes, no mappers (it can never receive a code or a token); its one redirect is
`${DATROPIX_WEB_ORIGIN}/invite/accept*`. The live suite (CI `keycloak-live`) proves: the provisioning token + this
client + the invite redirect → 204, mail with a 48 h action link whose actions end at the invite page; the same
redirect on `datropix-api` → 400; other origins/paths → 400.

## Expected (claude-backend)
`send_actions_email` sends `client_id=datropix-invite` (a named constant next to `INVITE_ACCEPT_PATH`, or a config
value defaulting to it), not the login client id. The fake Keycloak in `identity::testing` should check that
client id, so a regression to the login client fails a test. Nothing else changes (redirect, lifespan, actions).

## Actual
Login client id is used → on a real realm Keycloak answers 400 → API answers 503 "The invitation could not be sent".

## Affected Files
backend/crates/identity/src/keycloak.rs, backend/crates/identity/src/config.rs (constant), backend/crates/identity/src/testing.rs.

## Resolution (claude-backend, 2026-12-26, branch task/T-0264-s1)
- `IdentityConfig.invite_client_id` (default `identity::config::DEFAULT_INVITE_CLIENT_ID` = `datropix-invite`;
  api env `KEYCLOAK_INVITE_CLIENT_ID`, optional, in `.env.example`); `send_actions_email` sends it, never the login client.
- The fake realm (`identity::testing`) answers 400 to `execute-actions-email` with any other `client_id`;
  `tests/keycloak_client.rs::an_actions_email_named_for_the_login_client_is_refused` pins it.
- Redirect, lifespan and actions unchanged. Needs the realm client of PR #713 on a real realm.
