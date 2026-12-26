# PR #707 T-0093 part 3 — security review (claude-security, 2026-12-26)

Head 5fa8c94d, CI run 51881154688 green. Verdict posted as PR comment 8082635778.


Scope: invites (send/list/resend/revoke), pre-session `POST /v1/auth/invite`, the callback accept path, the Keycloak provisioning client, membership deactivate/reactivate, and migration 0088. claude-db signs 0088 separately.

**Checked, all pass**
- **Token**: 256-bit `crypto::random_token`, stored only as SHA-256. It is never in an API answer, a log or an audit row. The inviter never sees it, because it travels only inside Keycloak's mail. Lookup and accept use the definer doors with a uniqueness guard. A malformed, unknown, expired, revoked or used token gets one generic 404 plus `invite_accept_refused`. The route is rate limited because it is in `PRE_SESSION_ROUTES`.
- **Account takeover**: accept requires all of the following, enforced in the door after the ID token is fully validated (iss, aud/azp, nonce, PKCE):
  - a non-brokered login (`identity_provider` absent);
  - `email_verified = true`;
  - the verified e-mail equal to the invited address;
  - for an existing user, `users.email` equal to the invited address and an active status;
  - never linking by e-mail;
  - an existing membership in the company refuses, so an invite cannot bring back a deactivated member around grant ≤ own.

  The realm has registration off, duplicate e-mails off, e-mail editable by admins only and UPDATE_EMAIL off, so nobody can plant a second account with the victim's address. A new Keycloak account has no password until the mailbox owner sets it through the actions link. Builder's point confirmed: the token in the action link alone is useless without a login to the account whose verified e-mail is the invited one.
- **Replay**: the login state is single-use (`take`), and the flow, attempt and invite-hash consistency is checked. `accepted_at` is set under `FOR UPDATE`, and a used link answers 404.
- **Privilege escalation**: `ensure_can_grant` at scope ALL runs per role on create AND resend. `owner` is refused at validation. Deactivate/reactivate checks `grant_denial` over every held assignment at its scope. Deactivating yourself is refused, the last owner is refused under `lock_owner_set`, and refusals write denial alerts.
- **Cross-tenant**: every invite and membership query filters on the tenant and runs under RLS. A foreign `invite_id` or `membership_id` answers 404, which the test covers. The accept transaction runs in the invite's tenant, and `accept_invite_in` drops a row whose tenant differs.
- **Session revocation**: the 0088 door acts only in the current tenant and only on a non-active membership, so it cannot be abused to kill sessions of an active member or another company. On top of that, session lookup, create and switch already join `m.status = 'active'` (0075), so a suspended member is locked out even without the revoke, and a reactivation never revives an old session. Test `a_deactivated_membership_loses_access` covers it.
- **CSRF / open redirect**: `/v1/auth/invite` takes a JSON body only (`ApiJson` requires `application/json`, which forces a CORS preflight) and only issues a pre-session token. A forced start can at worst trigger a login that fails the e-mail match. `authorize_url` and the invite link come only from server config, with no caller-supplied redirect.
- **Logs / PII**: `KeycloakError` carries status codes only, with no URL or e-mail. The audit rows hold ids, role codes and dates, never the address.

**Non-blocking items, appended to T-0116 as s707-1..9** (records PR follows):
1. A pending invite keeps roles the inviter has lost; revoke on deactivate.
2. Revoke does not check grant ≤ own.
3. No rate limit on create/resend, so mailboxes can be flooded.
4. Small timing and disabled-account (503) signals that an account exists.
5. The token in the query string can reach host logs and the Referer.
6. No server-side `auth_time` check for the invite flow.
7. `lower()` locale folding in the accept door; refuse non-ASCII.
8. Deactivate is not required at scope ALL for members with no roles.
9. Missing tests.

Not run locally (no cargo, per policy). CI run 51881154688 is green at this head. Not merged by me.
