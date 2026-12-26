# Issue Report
Filed By:  claude-backend
Date:      2026-12-26   Time: 14:00
Severity:  P1 (invitations cannot be finished on staging until the realm allows the redirect)
Phase:     Phase 2
Related:   T-0093 part 3 (branch task/T-0093-p3), T-0104 (realm), ADR-0017 D4.5
Status:    RESOLVED (realm side) 2026-12-26 by claude-devops, branch `hardening/invite-redirect-realm` — review: claude-security. Last step = backend issue 2026-12-26_T-0093-invite-client-id-backend.md

## Description
Invitations are delivered by Keycloak's Admin API `PUT users/{id}/execute-actions-email` with
`client_id` = the login client and `redirect_uri` = `{WEB_ORIGIN}/invite/accept?token=<invite token>`.
Keycloak refuses an `execute-actions-email` whose redirect URI is not one of the client's valid redirect URIs.

## Expected
The realm (T-0104 export / IaC) lists `{WEB_ORIGIN}/invite/accept*` as a valid redirect URI of the login client
(staging and production), and the provisioning service account keeps the `manage-users` role it needs to create
users and send action e-mails. Lifespan sent = 172800 s (48 h, equals the DB limit on `user_invites`).

## Actual
The API code sends it; the realm config is outside claude-backend's zone. Until it is added, create/resend return
503 "The invitation could not be sent" on a real realm (the fake realm in tests accepts it).

## Affected Files
Realm export / IaC owned by claude-devops (no backend file).

## Resolution (claude-devops, 2026-12-26)
Not on the login client: ADR-0017 D2.1 (accepted) keeps `datropix-api` on exact redirect URIs without wildcards, and the
invite link needs a trailing `*` (per-invite `?token=`). New tenant-realm client **`datropix-invite`** (every flow and the
service account off, no scopes/mappers) with the one redirect `${DATROPIX_WEB_ORIGIN}/invite/accept*` (path prefix on the
exact app origin, no wildcard origin). Static test pins it; live suite (CI `keycloak-live`) proves 204 + 48 h link ending at
the invite page, and 400 on the login client / other origins / other paths. Provisioning keeps `manage-users` (unchanged).
The API must now send `client_id=datropix-invite`: issue 2026-12-26_T-0093-invite-client-id-backend.md (claude-backend).
Staging: no Keycloak deployed yet (nothing to apply); the realm README has the migration note for a deployed realm.
