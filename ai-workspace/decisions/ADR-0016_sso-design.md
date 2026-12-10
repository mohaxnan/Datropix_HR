# ADR-0016 — SSO design: Microsoft Entra ID and Google Workspace (design now, build later)

**Date:** 2026-12-11 (aligned with the card's creation date; first drafted under a session clock reading 2026-12-10)
**Status:** ACCEPTED (Owner 2026-12-12, PR #171) · **Partly superseded by ADR-0017** (accepted 2026-12-10, identity via Keycloak) — see ADR-0017 D7 for which parts.
**Proposed by:** claude-security (card T-0097)   **Decided by:** Owner
**Reviewers:** claude-qa + claude-backend
**Scope:** design only. No table, crate, route or IdP app registration is built by this ADR (spec §11: "SSO build" is out of scope for Phase 2).

## Context

- `specs/platform-core.md` §5: "SSO (Microsoft/Google): designed now (UserMembership ↔ external identity), built when a
  customer needs it." PHASE2 deliverable 6.
- `architecture/domain-model.md` §1: `User` is a **global** identity (one person, many tenants); `UserMembership` is the
  person's presence in **one** tenant. Roles, settings and the MFA policy are per tenant.
- Threat model T-0040 (`reports/security/2026-12-08_1500_T-0040_threat-model-platform-core.md`) left one SSO criterion,
  **AC-SSO1** — "external identity linked by issuer + subject, never by e-mail match alone; linking an existing account
  requires that account's login + MFA" — and said the SSO ADR needs its own threat pass. This ADR is that pass.
- The core risk that shapes every rule below: an identity provider (IdP) is **controlled by the customer's IT admin**,
  not by us and not by the end user. If an assertion from tenant B's IdP could open a session in tenant A, then tenant
  B's IdP admin could act as any shared user inside tenant A (the same cross-tenant takeover class as T-0040 TM-29).

## Decision

### D1. Protocol and providers
1. **OpenID Connect only**, Authorization Code flow with **PKCE (S256)**, confidential client. No implicit or hybrid
   flow, no ROPC, no SAML in the first SSO build (SAML = later ADR if a customer needs it).
2. Providers in scope: **Microsoft Entra ID** (v2.0 endpoints) and **Google Workspace** (Google OIDC). Consumer
   accounts (personal Microsoft accounts, `@gmail.com`) are **not accepted** for SSO. How they are recognised is
   provider-specific (D6.5): Google consumer and Workspace tokens share the **same issuer**, so a Google consumer token
   is rejected because its `hd` claim is **missing** (or differs from `idp_tenant`), not by issuer; a personal
   Microsoft account is rejected because its `tid` is the consumer directory, which can never equal a connection's
   `idp_tenant`.
3. **Platform-owned app registrations**: one Datropix app per provider (Entra: multi-tenant app the customer's admin
   consents to; Google: one OAuth client). The customer does not create or hand us a client secret, so no customer
   secret is stored for SSO (rules 17/25 stay trivially satisfied). Our client credential lives in the secret store;
   for Entra a certificate / `private_key_jwt` credential is preferred over a shared secret. "Bring your own app
   registration" is out of scope.
4. Scopes requested: `openid email profile` only. **No `offline_access`**, no Graph/Workspace API scopes. We store **no
   IdP access/refresh/ID tokens** after the callback; the IdP is used to authenticate, never to call the customer's
   directory.

### D2. Tenant SSO connection (per tenant, RLS)
A tenant-owned `sso_connection` row (one per provider per tenant) holds, conceptually:

| Field | Meaning |
|-------|---------|
| provider | `ENTRA` / `GOOGLE` |
| idp_tenant | Entra directory id (`tid`) **or** Google Workspace primary domain (`hd`) — the **only** IdP tenant whose assertions this connection accepts |
| expected_issuer | derived by us from provider + `idp_tenant` (never free text from the customer) |
| verified_domains | e-mail domains the tenant has proven it controls (DNS TXT challenge); used for discovery and JIT only |
| mode | `OFF` / `OPTIONAL` / `REQUIRED` (default `OFF`) |
| jit_enabled | default `false` (see D4) |
| status, created_by, updated_at | audited |

Rules:
- Only **OWNER** can create, change or delete a connection, with fresh re-authentication (≤ 5 min, T-0040 AC-M5
  pattern). Every change is audited and raises the spec §9 security alert ("integration secret change" class).
- A domain may be **verified for discovery by at most one tenant** at a time. A verified domain is evidence for
  discovery and JIT only — it never authorises linking by itself (D3).
- **Domain re-verification:** the DNS TXT record is re-checked periodically (default every 30 days) and again when JIT
  is turned on. A failed re-check starts a short grace period (default 7 days, OWNER alerted); if it still fails the
  domain becomes unverified (discovery and JIT stop for it; existing links are untouched).
- **Domain changing hands:** a second tenant can claim a domain only after the first claim has become unverified
  (failed re-check) or been released; there is no "take over" path. Disputes go to the platform admin (audited).
- **"Already claimed" answer:** a tenant trying to verify a domain another tenant holds gets a generic "this domain
  cannot be verified for your company — contact support" answer that **never names or hints at the other tenant**
  (no tenant enumeration, T-0040 TM-27).
- IdP endpoints (authorize, token, JWKS) come from a **built-in allow-list per provider**. No tenant-supplied URL is
  ever fetched (no SSRF surface).

### D3. External identity link — membership-scoped, keyed by issuer + subject
1. The link is stored per **membership**, not per global user: `membership_external_identity`
   (tenant_id, membership_id, connection_id, issuer, subject, linked_at, linked_via, last_login_at). Tenant-owned, RLS.
   Unique on (connection_id, issuer, subject) and on (membership_id, connection_id).
2. **Link key = issuer + stable subject**, never e-mail:
   - Entra: `tid` + `oid` (stable per user in the directory; independent of app registration).
   - Google: `iss` + `sub`.
   - The `email` / `preferred_username` / `upn` claims are **display and hint only**. They can be changed by the IdP
     admin and are not proof of mailbox ownership in every provider configuration. They are never a lookup key.
3. **Tenant binding (the central rule):** an SSO login authenticates the person **only into the membership linked to
   the connection whose issuer produced the assertion**. A successful Entra login through tenant A's connection
   creates a session for tenant A only (ADR-0002 A1.4). It gives nothing in tenant B, even for the same global user;
   entering B uses B's own login method. Consequence: tenant B's IdP admin can never reach tenant A.
4. The global `User` record (password, MFA, e-mail, global status) is **never changed** by an SSO login, a link or an
   unlink (keeps T-0040 AC-U1 / G3). IdP-side e-mail changes are logged as a mismatch, not copied.
5. **"Verified e-mail" — per provider.** Wherever this ADR says *verified* e-mail (L2, D4), it means:
   - **Google:** `email_verified = true` **and** `hd = idp_tenant` **and** the e-mail's domain is in the connection's
     `verified_domains`.
   - **Entra:** the `email` claim is admin-set and **not** verified by default, so the claim alone never counts. It
     counts as verified only if its domain is in the connection's `verified_domains` (DNS-proven by this tenant, D2).
     A provider-side domain-verified signal (e.g. an Entra optional claim) may be added as an extra condition once
     confirmed against current Microsoft docs at build time — never as a replacement for `verified_domains`.
   - Outside these conditions the e-mail is a display hint only: L2 via SSO is refused (the invitee accepts by
     password first, then uses L1), and JIT does not run.

**Linking paths (exhaustive):**

| Path | Who | Requirements |
|------|-----|-------------|
| L1 Self-link | the member, from *My account* in tenant T | logged into T + fresh re-auth (D5 re-auth rule: password + MFA, or for an SSO-only user a fresh IdP round trip + TOTP; ≤ 5 min); then IdP round trip through T's connection; link created on success |
| L2 Invite acceptance | invitee of tenant T where T has an active connection | invite valid (T-0040 AC-I2); IdP round trip through T's connection; IdP returns a **verified** e-mail (per-provider rule, D3.5) equal to the invite e-mail. If a global user with that e-mail **already exists**, acceptance additionally requires that account's own login + MFA once (T-0040 AC-I3 / TM-32) — the invite never attaches an existing identity on e-mail match alone |
| L3 JIT | see D4 | only when no global user has that e-mail |

**Unlink:** by the member (re-auth) or by the tenant OWNER/HR_ADMIN of **that tenant** (it is a membership attribute,
so a tenant admin may remove it without touching global credentials). Audited; the member is e-mailed. Unlinking
revokes that member's sessions in that tenant.

**Subject changes:** if the IdP deletes and re-creates a person, the new subject has no link → treated as a new person
(invite or JIT). We never "re-attach" by e-mail.

### D4. Invite-only by default; JIT is opt-in and narrow
- Default: **invite-only**. A person with no membership cannot get one by signing in through the IdP.
- `jit_enabled = true` is allowed only if: mode is `OPTIONAL` or `REQUIRED`, at least one domain is verified, and the
  OWNER turns it on (re-auth, audited, alerted). JIT then:
  - accepts only assertions from the connection's `idp_tenant` whose verified e-mail is in a verified domain;
  - creates a **new** global user + membership with role **EMPLOYEE only** (scope SELF). No admin role is ever granted
    by JIT; IdP group → role mapping is out of scope;
  - if a global user with that e-mail **already exists** (e.g. a consultant in another tenant), JIT does **not**
    attach; the response is neutral ("ask your administrator for an invitation") and the OWNER gets an audit entry;
  - every JIT membership is audited and listed for the OWNER (daily digest; immediate alert if > N per hour, N a
    setting with a platform cap).
- **Deprovisioning** (no SCIM in the first build): an IdP-disabled person cannot start a new session; an existing
  session lives at most to **the tenant's absolute session timeout** (12 h default, at most 24 h — the platform bound
  of T-0040 AC-S6). The OWNER deactivates the
  membership for an immediate stop. SCIM = later ADR.

### D5. MFA when SSO is used
- Our MFA policy (T-0040 AC-M4) is evaluated **for the tenant being entered**, exactly as for password login.
- **Default: our TOTP step is still required** after the SSO callback whenever the policy requires MFA (always for
  OWNER/HR_ADMIN). The SSO callback yields only the pending-MFA ticket (AC-M1), never a full session.
- **Optional "trust IdP MFA"** (per connection, OWNER, re-auth, audited, default off): allowed **only for Entra** and
  only when the ID token carries a verifiable MFA signal requested by us (authentication-context / `amr` / `acrs`
  claim, exact mechanism to be verified against current Microsoft docs at build time). If the signal is absent the
  login falls back to our TOTP — never to "no MFA". Google Workspace does not provide a dependable per-login MFA
  claim → our TOTP is always required for Google SSO users under an MFA policy.
- **Users without a password (SSO-only, e.g. created by JIT):**
  - *Re-auth* (wherever this ADR or T-0040 AC-M5 says "re-auth (password + MFA)"): for an SSO-only user it is a **fresh
    IdP round trip through the same connection** (forced re-authentication at the IdP; `auth_time` ≤ 5 min checked)
    **plus our TOTP**. Never the IdP round trip alone.
  - *First-login TOTP enrolment* under an MFA policy happens right after the SSO callback; this means the customer's
    IdP admin effectively decides who enrols our second factor for that membership. **Accepted only because JIT gives
    EMPLOYEE (scope SELF) and nothing else.** The enrolment is marked `idp_bootstrapped`. Before such a membership is
    given any role above EMPLOYEE, the person must prove mailbox ownership through the global password-set/reset flow
    (sets a global password) **and re-enrol TOTP**; the role change is refused until then.
  - *Setting a global password later:* allowed, only through the normal global forgot/reset flow (mailbox proof,
    T-0040 rules). The password then becomes a normal global credential, e.g. for entering other tenants by their own
    login methods; reset never clears MFA and never touches the SSO link.
- Recovery codes and break-glass rules from T-0040 (AC-M3, AC-R5, AC-B1) apply unchanged. Password reset never clears
  MFA and never removes an SSO link.

### D6. Login flow and session rules
1. Start (pre-session): user enters work e-mail **or** company login link → discovery via verified domain → connection.
   Discovery response is identical whether or not a domain is configured (no tenant enumeration, T-0040 TM-27) — an
   unknown domain simply continues to the password form.
2. API creates a server-side **SSO login state** (pre-tenant store from T-0040 G1): random `state` (≥ 128 bits) and
   `nonce`, PKCE verifier, connection id, created_at; **single use, TTL ≤ 10 min**, bound to the browser's pre-session
   cookie. Storage: `state` is stored only as a **hash** (SHA-256) and the row is looked up by that hash; the PKCE
   verifier and `nonce` are stored **in clear** (the API must read them for the code exchange and nonce check) for at
   most the 10-min TTL; the row is **deleted on use** (success or failure) and expired rows are swept.
3. Redirect to the allow-listed authorize endpoint. `redirect_uri` is an exact, pre-registered value built from the
   **configured base URL** (T-0040 AC-I5), never from the request `Host`.
4. The IdP returns to a **web route** (not an API route). The SPA immediately removes `code`/`state` from the URL
   (`Referrer-Policy: no-referrer` on the page) and POSTs them to `/v1/auth/sso/callback` with the pre-session CSRF
   token + Origin check (T-0040 AC-C1/C3). This keeps the rule "GET never changes state" without exceptions.
5. API validates, all of which must pass: state exists, unused, unexpired, same browser binding; code exchanged at the
   token endpoint with the PKCE verifier; ID-token signature against the provider JWKS (cached, refreshed on unknown
   `kid`, fetched only from the allow-listed host); `alg` allow-list (asymmetric only, never `none`/HS*); `iss` equals
   the connection's expected issuer (for the multi-tenant Entra app the issuer is checked per `tid`, not accepted
   because the signature verifies); `aud` = our client id (and `azp` if present); `exp`/`iat`/`nbf` with ≤ 5 min skew;
   `nonce` matches; Entra `tid` = `idp_tenant`, Google `hd` present and = `idp_tenant`; consumer accounts rejected
   (Google: missing `hd`, not by issuer; Microsoft: consumer `tid` — see D1.2).
6. Lookup (issuer, subject) through a **narrow definer function** (new A1.3 door, minimal columns) → membership.
   No link → invite/JIT rules (D3/D4) or a neutral failure.
7. Session creation follows the existing rules unchanged: tenant taken from the membership row (AC-T1), new token on
   login and after MFA (AC-S1), `__Host-` cookie (AC-S3), per-request re-check of user/membership/tenant status
   (AC-S5), timeouts within platform bounds (AC-S6).
8. **Mode `REQUIRED`**: password login into **that tenant** is refused for linked members, except accounts the OWNER
   marks as break-glass (at least one OWNER must keep password + TOTP so an IdP outage or misconfiguration cannot lock
   the tenant out). Because identity is global, `REQUIRED` in tenant A does not affect how the same person enters
   tenant B.
9. Logout ends our session only. IdP single logout / back-channel logout: out of scope.
10. Platform-admin sessions (T-0040 AC-T4) **never** use customer SSO.

### D7. Audit, alerts, logs, privacy
- Audited (tenant audit, same transaction): connection create/change/delete, domain verified/removed, mode and JIT
  changes, link/unlink (with path L1/L2/L3), SSO login success, SSO login failure with a **reason code**
  (state, issuer, audience, signature, nonce, no-link, disabled …), JIT membership creation.
  Pre-tenant failures (no connection resolved yet) go to the pre-tenant security-event store (T-0040 AC-A6).
- Alerts to OWNER: connection/mode/JIT changes, burst of SSO failures, JIT burst.
- Never logged or audited: authorization codes, PKCE verifiers, state/nonce values, raw ID tokens. E-mail from the IdP
  is PII and follows the logging rule of T-0040 AC-A7.
- PDPL: we receive from the customer's IdP only subject id, e-mail, display name. We store subject + issuer (link) and
  keep e-mail only on the global user as today. The IdP is the customer's own system, not our sub-processor; the
  data map gains `membership_external_identity` (PII: subject id).
- **Classification of `membership_external_identity.subject`:** PII (pseudonymous identifier), stored **in clear**,
  not field-encrypted under ADR-0013. Reason: it is the lookup key (encryption would need a blind index on every
  login) and it is an opaque per-directory id that identifies a person only together with the customer's own IdP.
  Protected by RLS and storage encryption at rest; never logged. Listed in the PDPL data map. The authorize/token exchange runs against Microsoft
  and Google global endpoints — flagged for the PDPL checklist (cross-border transfer review) before the first build.

### D8. Prerequisites before any SSO build card starts
1. T-0040 G1 resolved (ADR-0002 amendment): pre-tenant store for SSO login state, and the new definer doors
   (SSO discovery by domain, link lookup by issuer + subject), each in SYSTEM_FUNCTIONS.md with an A1.6(e) test.
2. T-0040 G3 resolved in the spec: tenant admins manage memberships only (D3.4 depends on it).
3. Phase 2 identity cards (T-0091/T-0093) delivered with the T-0040 criteria (pending-MFA ticket, re-auth, AC-T1).
4. PDPL cross-border note (D7) answered by claude-research.
5. A customer actually needs SSO (spec §5) — Owner decides the build card.

### D9. Build-time acceptance criteria (copy into the future SSO build card)
- **SSO-1** Link key is (issuer, stable subject); a test with a matching e-mail but a different subject does not log in.
- **SSO-2** An assertion from connection B never yields a session in tenant A (test with one global user in A and B,
  two connections).
- **SSO-3** Every ID-token check in D6.5 has a negative test (wrong iss, wrong aud, wrong tid/hd, expired, bad nonce,
  reused state, missing PKCE, unknown kid, `alg` not allowed, **Google token without `hd`**, Entra consumer `tid`).
- **SSO-4** Invite to an existing global e-mail cannot be accepted via SSO without that account's login + MFA.
- **SSO-5** JIT off by default; when on, creates EMPLOYEE only, never attaches an existing global user.
- **SSO-6** Under an MFA policy the SSO callback returns only a pending-MFA ticket; Google SSO always requires our TOTP;
  Entra "trust IdP MFA" falls back to TOTP when the MFA claim is missing.
- **SSO-7** `REQUIRED` mode refuses password login into that tenant except break-glass OWNER accounts; other tenants
  of the same user are unaffected.
- **SSO-8** No IdP token, code, verifier, state or nonce appears in DB, logs or audit (pattern scan, as AC-A7) —
  except the SSO login-state row: `state` stored only as a hash and looked up by hash, verifier + nonce in clear for
  ≤ 10 min, row deleted on use and swept on expiry (test: row gone after callback; expired row unusable and removed).
- **SSO-9** Connection/mode/JIT changes need OWNER + re-auth and raise an alert; tenant admins cannot alter global
  identity fields through any SSO path.
- **SSO-10** Isolation suite (T-0041) covers `sso_connection` and `membership_external_identity` via API and SQL.
- **SSO-11** SSO-only user: re-auth = fresh IdP round trip (`auth_time` ≤ 5 min) + TOTP; an `idp_bootstrapped`
  membership cannot get a role above EMPLOYEE until a mailbox-proved password set + TOTP re-enrolment.
- **SSO-12** Entra `email` without a verified domain never counts as verified (L2 refused, no JIT); verifying an
  already-claimed domain returns the generic answer naming no tenant; a failed DNS re-check unverifies after grace.

## Alternatives considered
- **Link on the global user (user ↔ external identity)** — rejected: the IdP belongs to one customer; a global link
  lets tenant B's IdP admin authenticate a shared user into tenant A.
- **Link by verified e-mail** — rejected: e-mail claims are admin-mutable and not uniformly verified; this is the
  documented account-takeover pattern for multi-tenant OIDC apps (AC-SSO1).
- **JIT on by default / role from IdP groups** — rejected for the first build: lets the customer's IdP mint members
  and admins without an in-app decision; group mapping needs its own design.
- **Trust IdP MFA always** — rejected: no dependable per-login MFA signal from Google; with Entra it depends on the
  customer's Conditional Access, which we cannot see. Opt-in Entra-only with fallback keeps OWNER/HR_ADMIN protected.
- **Customer-supplied app registrations / client secrets** — rejected for now: adds a customer secret to store and
  rotate, and free-text endpoints (SSRF). Revisit if a customer's policy forbids multi-tenant apps.
- **SAML 2.0** — deferred: larger parser attack surface (XML signature handling); both target IdPs support OIDC.
- **Callback as a state-changing GET** — rejected: would be the only exception to T-0040 AC-C1; SPA → POST keeps it.

## Consequences
+ A customer's IdP can only ever affect its own tenant; cross-tenant takeover via SSO is designed out.
+ No customer secrets and no IdP tokens are stored; nothing new to encrypt beyond our own client credential.
+ Password + TOTP remain the always-available path (break-glass), so an IdP outage cannot lock a tenant.
− A person in two tenants links separately in each (one extra step) — accepted as the price of tenant binding.
− Two new definer doors and a pre-tenant state store (depends on the G1 ADR-0002 amendment).
− Without SCIM, deprovisioning lags up to the absolute session timeout unless the OWNER deactivates the membership.
− TOTP after SSO is extra friction for admins; Entra customers can opt into trusted IdP MFA.

## References
- `specs/platform-core.md` §5, §11 · `phases/PHASE2_PLATFORM_CORE.md` deliverable 6 · `architecture/domain-model.md` §1
- ADR-0002 (+A1.1 global tables, A1.3 definer doors, A1.4 tenant-bound sessions) · ADR-0013 (secrets) · ADR-0005
- T-0040 threat model (TM-25…TM-29, TM-32, AC-SSO1, gaps G1/G3) · T-0041 isolation suite
- OpenID Connect Core 1.0 (ID-token validation, nonce) · RFC 7636 (PKCE) · RFC 9700 (OAuth 2.0 Security Best Current
  Practice) · Microsoft identity platform docs (ID-token claims `tid`/`oid`, issuer validation for multi-tenant apps)
  · Google Identity OpenID Connect docs (`hd`, `email_verified`). Cited from knowledge on 2026-12-10; the build card
  must re-verify provider-specific claim behaviour against current vendor docs.
