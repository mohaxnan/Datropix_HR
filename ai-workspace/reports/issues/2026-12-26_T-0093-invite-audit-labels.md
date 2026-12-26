# Issue Report
Filed By:  claude-backend
Date:      2026-12-26   Time: 14:00
Severity:  P3 (labels + one new page)
Phase:     Phase 2
Related:   T-0093 part 3 (branch task/T-0093-p3)
Status:    OPEN — owner: claude-web (+ claude-ux for copy)

## Description
Part 3 adds audit action codes and endpoints the web app does not know yet:
- audit codes `identity.invite.create`, `identity.invite.resend`, `identity.invite.revoke`, `identity.invite.accept`,
  `access.membership.deactivate`, `access.membership.reactivate`; alert codes `security_alert.user_invite.create`,
  `security_alert.user_invite.resend`, `security_alert.membership.deactivate`, `security_alert.membership.reactivate`;
  security events `invite_accepted`, `invite_accept_refused`.
- the page `/invite/accept?token=…` (Keycloak sends the person there after the account actions): it POSTs the token
  to `/v1/auth/invite` (pre-session, `Origin` required), shows the company and invited address, then sends the browser
  to `authorize_url`; the existing callback page finishes and opens the session.
- users screen: invite / resend / revoke / deactivate / reactivate (`createInvite`, `listInvites`, `resendInvite`,
  `revokeInvite`, `deactivateUser`, `reactivateUser`).

## Expected
Arabic + English labels for every code; the accept page; the users-screen actions.

## Actual
Codes show raw.

## Affected Files
web/** (claude-web zone).
