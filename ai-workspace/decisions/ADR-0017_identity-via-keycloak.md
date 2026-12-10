# ADR-0017 — Identity via Keycloak (login, MFA, lockout, reset, SSO brokering)

**Date:** 2026-12-12
**Status:** PROPOSED (waiting for the Owner)
**Proposed by:** claude-security (card T-0100)   **Decided by:** Owner
**Reviewers:** claude-qa + claude-backend
**Scope:** design. Nothing is built by this ADR. It changes the scope of T-0091 / T-0093 / T-0095 / T-0099 (section "Cards").

## Context

- Owner direction 2026-12-12: do not reinvent the wheel; prefer free, modifiable, interoperable components whose
  licence cannot change on us later (permissive licence + foundation governance).
- claude-orch chose **Keycloak** for identity: Apache-2.0 licence, a CNCF project (foundation-governed, not a
  single-vendor licence). Our Rust app keeps **tenancy, access (roles/permissions), audit and the HR domain**.
  T-0091 (our own identity tables) is paused.
- What we had designed to build ourselves: ADR-0002 **A2** (global identity tables + 20 definer doors for login,
  MFA, tickets, throttling, reset, invites), ADR-0013 **A1** (platform keys for TOTP seeds, recovery codes,
  throttle MACs), ADR-0016 (SSO with Entra ID / Google), and the T-0040 §3 acceptance criteria. Building and
  maintaining credential storage, TOTP, lockout and reset ourselves is the riskiest code in the product; Keycloak
  has these features, tested by a large user base.
- The rules that must survive the move: one tenant per session (ADR-0002 A1.4), tenant taken from an active
  membership (T-0040 AC-T1), `__Host-` session cookie + CSRF token + Origin check (AC-S3, AC-C1–C3), a customer's
  IdP can never reach another tenant (ADR-0016 D3.3), tenant admins never change global credentials (AC-U1),
  nothing personal leaves KSA (CONSTRAINTS), no secrets in the repo.

## Decision

### D1. Roles of the two systems
| Concern | Owner after this ADR |
|---------|---------------------|
| Who the person is: credentials (password), MFA factors, lockout, password reset, e-mail verification, brokering to a customer IdP | **Keycloak** |
| Which tenants the person may enter, with which roles; the session cookie the API accepts; CSRF; per-tenant MFA policy; audit; HR data | **Our app** (unchanged) |

Keycloak **authenticates**; our app **authorises**. Keycloak roles, groups and organization membership are never
read for an access decision in our app. Our DB stays the only source of memberships and roles (ADR-0002, T-0090,
T-0094).

### D2. How our app trusts Keycloak (BFF, OIDC code flow + PKCE)
1. Our **API is the only OIDC client** for the web app (backend-for-frontend). It is a **confidential client**
   using the Authorization Code flow with **PKCE S256**. Client authentication: `private_key_jwt` preferred, client
   secret allowed; the credential lives in the secret store (rules 17/25), never in the repo or the SPA.
   Keycloak client settings: standard flow only; implicit, direct access grants (ROPC), device flow and service
   accounts **off** on this client; exact redirect URIs (no wildcards); exact web origins; PKCE S256 required.
2. The browser never receives a Keycloak token. Our API exchanges the code, **validates the ID token**, keeps only
   the claims it needs (`sub`, `sid`, `auth_time`, `acr`, `email`, `email_verified`, brokering IdP alias — D4.3),
   and discards the tokens. We store **no access, refresh or ID token**. Our `/v1` API never accepts a Keycloak
   bearer token (mobile = later ADR, spec §5 Phase 5).
3. ID-token checks (all must pass, each with a negative test): signature against the realm JWKS (fetched only from
   the configured Keycloak host, refreshed on unknown `kid`); `alg` allow-list (asymmetric only, never `none`/HS*);
   `iss` = our realm issuer exactly; `aud` = our client id (and `azp` if present); `exp`/`iat`/`nbf` with ≤ 5 min
   skew; `nonce` matches; `auth_time` present.
4. Login state (state, nonce, PKCE verifier) follows **ADR-0016 D6.2** unchanged: a pre-tenant row, `state` stored as
   a SHA-256 hash and looked up by hash, verifier + nonce in clear ≤ 10 min, bound to the browser's pre-session
   cookie, single use, deleted on use, swept on expiry. `redirect_uri` is built from the configured base URL
   (AC-I5), never from `Host`.
5. Callback follows **ADR-0016 D6.4**: Keycloak returns to a **web route**; the SPA strips `code`/`state` from the
   URL (`Referrer-Policy: no-referrer`) and POSTs them to the API with the pre-session CSRF token + Origin check.
   "GET never changes state" stays without exception.
6. After validation our API issues **our own** session exactly as today: `__Host-` cookie, `Secure; HttpOnly;
   SameSite=Lax; Path=/`, no `Domain`, ≥ 256-bit token stored as SHA-256 (AC-S2/S3), bound to **one tenant**
   chosen from the person's active memberships (A1.4, AC-T1). CSRF token + Origin check on every non-safe request
   (AC-C1–C3) are unchanged, because the session is still ours.
7. Keycloak runs on its **own host name** (for example `auth.<product-domain>`), never on the API/web host, so its
   cookies can never collide with or read ours. Keycloak's own cookies are Keycloak's business; our API never trusts
   them.
8. **Timeouts stay ours.** Idle and absolute timeouts are enforced on our session (AC-S4/S6). The absolute expiry
   counts from the ID token's **`auth_time`** (this is A2's `authenticated_at`), so a silent reuse of a live Keycloak
   SSO session can never extend a login past the tenant's absolute bound. When the bound is reached the next
   authorize request forces re-authentication (`prompt=login` / `max_age`). The Keycloak SSO session limits are set
   at or below the platform bounds (idle ≤ 60 min, max ≤ 24 h).
9. **Re-auth for sensitive actions** (AC-M5, ≤ 5 min): an authorize round trip with forced re-authentication and the
   MFA level (D5); the API checks `auth_time` ≤ 5 min and `acr`. Then our session token is rotated (AC-S1).
10. **Logout and revocation.** Our logout revokes our session, then sends the browser to Keycloak's RP-initiated
    logout with an exact `post_logout_redirect_uri`. Keycloak **back-channel logout** (OIDC Back-Channel Logout) is
    enabled for our client: on a valid, signed `logout_token` our API revokes every session carrying that Keycloak
    `sid` (or every session of that `sub` when no `sid`). Password reset/change and admin "sign out" in Keycloak must
    end the person's Keycloak sessions so that back-channel logout fires (AC-R4 now = test: a reset in Keycloak ends
    our sessions in **all** tenants). A failed back-channel delivery is logged and alerted (residual R2).

### D3. Tenant mapping — recommendation: **one realm per environment + Keycloak Organizations**
| Option | For | Against |
|--------|-----|---------|
| **A — realm per tenant** | Strong separation of IdP config and password policy per tenant | Breaks our model: one person = one global identity in many tenants (domain-model §1). The same person would have one password and one MFA per tenant, "switch company" would need a new login, and invites to an existing person could not reuse their account. Many realms are costly to run and to keep consistent (config drift, startup/admin cost grows with realm count). Platform admins would need cross-realm rights |
| **B — one realm, Organizations (recommended)** | Matches the global-identity model. An Organization per tenant holds that tenant's linked customer IdP and its e-mail domains, which is exactly ADR-0016's per-tenant SSO connection. One password policy and one hardened config to review | Realm-wide settings apply to all tenants (password policy, lockout): accepted, these were platform defaults in our spec anyway. Federated-identity links in Keycloak are per user (global), so tenant binding must be enforced by our app (D4.3) |
| C — one realm, groups per tenant | Simple | Re-creates authorisation inside Keycloak, which D1 forbids; no per-tenant IdP brokering |

**Decision (proposed): B.** One realm `datropix` per environment for tenant users. One Keycloak Organization per
tenant **only when** the tenant has an SSO connection (ADR-0016). The Organization id is stored on our side
(`sso_connection`); Organization membership is **not** an access source (D1). Organizations require a Keycloak
release where the feature is fully supported (verify against the pinned version at build time).

**Platform admins use a separate realm** (`datropix-platform`) with its own client, mandatory MFA, no brokering,
no self-service. A token from the tenant realm can never reach `platform_*`, and the reverse (T-0040 AC-T4,
ADR-0016 D6.10). The Keycloak `master` realm is used only to bootstrap and administer Keycloak, never for people.

### D4. Link between a Keycloak account and our data
1. Our global `users` row keeps the person (ADR-0002 A1.1), linked by **(realm issuer, `sub`)** stored on the row
   (unique). Never by e-mail. Our `users` row no longer holds a password hash, TOTP seed or recovery codes.
2. `users.email` is a copy of Keycloak's **verified** e-mail (`email_verified = true`), refreshed at login. Keycloak
   settings: e-mail verification on, duplicate e-mails off, user self-registration **off** (invite-only), username
   edit off, e-mail change only with verification of the new address.
3. **Tenant binding for brokered logins (keeps ADR-0016 D3.3).** Keycloak stores a customer-IdP link on the global
   Keycloak user, which ADR-0016 rejected as a link model. We keep the protection by a rule in **our** callback: the
   ID token carries the alias of the IdP that brokered this login (protocol mapper; exact mapper chosen at build
   time). A brokered login opens a session **only** in the tenant whose Organization owns that IdP alias, and only
   if the person has an active membership there. A non-brokered login (Keycloak password + OTP) may open any tenant
   the person is a member of, except tenants in SSO mode `REQUIRED` for that member (ADR-0016 D6.8, break-glass
   OWNER accounts excepted).
4. **First broker login (Keycloak flow) never links to an existing account by e-mail match alone.** Linking a
   customer IdP to an existing Keycloak account requires that account's own login **and** OTP (ADR-0016 L1/L2,
   AC-SSO1). Linking by "e-mail sent to the existing account" alone is **off**. Each customer IdP: issuer pinned to
   that customer's directory (Entra `tid` / Google `hd`, ADR-0016 D1.2), signature validation on, PKCE on, no
   customer-supplied URL fetched (ADR-0016 D2), sync mode that never overwrites the Keycloak e-mail from the IdP.
5. **Invites stay ours** (`user_invites`, tenant-owned, RLS, ADR-0002 A2.4.3). Acceptance:
   - *Existing person:* signs in at Keycloak (with the MFA level the inviting tenant requires); our accept door adds
     the membership only if the callback's verified e-mail equals the invite e-mail (AC-I3: their own login + MFA,
     no credential set or changed).
   - *New person:* our API asks Keycloak (Admin API, service account below) to create the account with required
     actions *verify e-mail, set password, configure OTP* and to e-mail the action link **to the invited address**
     (mailbox proof). The membership is created by our accept door only after a callback whose `sub` is that account
     and whose verified e-mail equals the invite e-mail.
   - Responses to the inviter stay identical for new vs existing e-mail (AC-I3).
6. **Provisioning service account.** One confidential client in the tenant realm, separate from the login client,
   with the **smallest** admin rights that allow: create a user, set required actions, send the actions e-mail,
   read a user by e-mail, manage Organization IdP links/domains (platform path only). It can never read or set a
   password or OTP value. Its credential is in the secret store, used only by the identity crate, every call audited
   on our side. It is a high-value credential (residual R3).
7. **Who may change identity.** Tenant admins have **no** Keycloak admin role. All Keycloak admin actions go through
   our API (provisioner) or the platform realm's admins. So "tenant admins manage memberships only" (AC-U1, G3)
   holds by construction. User impersonation in Keycloak is disabled.

### D5. MFA, lockout, reset, SSO — now Keycloak features, policy still ours
- **Password policy** (realm): length ≥ 12, ≤ 256 bytes; offline blocklist of common/breached passwords (file in
  the deployment, no third-party call); not e-mail/username. Hashing: Keycloak's Argon2 provider with parameters at
  least the OWASP Password Storage set (replaces the T-0040 §5 m=64 MiB default; verify Keycloak's defaults at build).
- **MFA:** TOTP (RFC 6238, 30 s, look-around ±1, **reusable code off** so a used code is refused); recovery codes
  where the pinned Keycloak release supports them as a credential type, else recovery by the break-glass path
  (AC-R5). WebAuthn/passkeys may be added later without changing this ADR.
- **MFA policy stays ours** (ADR-0002 A2.3 "MFA rule": user has MFA, or tenant `mfa_required`, or a privileged role
  in that tenant). Our API decides per login and per tenant switch whether MFA is needed, requests it through
  `acr_values` (Keycloak step-up / "level of authentication" mapped so that LoA 2 = password + OTP), and **verifies
  the returned `acr`**. A session that needs MFA is never issued from an ID token without the MFA level — trust is
  in the checked claim, not in the Keycloak flow config alone. Switching to a tenant that needs a higher level than
  the current session has → step-up round trip (keeps A2 `auth_switch_session` logic).
- **Removing or resetting a factor** in Keycloak's account console requires fresh re-authentication (verify the
  pinned version's behaviour), is a Keycloak event that we forward as an audit/alert (AC-M5), and password reset
  **never** removes OTP (reset-credentials flow without an OTP-reset step; AC-R3).
- **Lockout:** Keycloak brute-force detection on, temporary lockout (5 failures → 15 min, spec §5), never permanent.
  Keycloak counts per account, not per (account, source) as T-0040 AC-L4 wanted → a per-source rate limit on the
  Keycloak login and reset endpoints at the load balancer/ingress is required, and the per-account lockout DoS is
  residual R4.
- **Reset:** Keycloak reset-credentials flow; generic answer for known/unknown e-mail (AC-R2); link only to the
  address on record; action-token lifetime ≤ 30 min (AC-R1); reset creates no session of ours (AC-R3).
- **Enumeration:** generic login and reset messages; AC-L2 (identical answers + timing bound) becomes a test
  **against our pinned Keycloak** in CI.
- **SSO (ADR-0016):** customer Entra ID / Google become **identity providers brokered by Keycloak**, linked to the
  tenant's Organization with its verified domains. Our DNS TXT domain verification (ADR-0016 D2) stays ours: a domain
  is written to the Organization only after our check passes, by the platform/provisioning path.

### D6. Running Keycloak
- **Self-hosted** by us in the KSA region (ADR-0004), production mode only, TLS, behind our load balancer with
  trusted proxy headers from that load balancer only. No Keycloak SaaS. Version **pinned**; security releases applied
  within the patch window of our runbook; upgrades tested on staging with the realm config.
- **Own database**: Keycloak uses its own PostgreSQL database and credentials. In production its own DB instance
  (separate from the app DB); never shared roles. Our runtime roles have no access to it; Keycloak has no access to
  ours. No User Storage federation from our DB.
- **Admin console** on a separate admin host name reachable only from the private admin network; no internet
  exposure. The bootstrap admin is removed after setup; platform-realm admins use MFA.
- **Realm config as code**: realm, clients, flows, policies and mappers are exported/applied from a versioned
  config (no secrets in it), with a CI check that the applied config matches. Any change = PR with claude-security
  review.
- **Events:** login and admin events on; admin events **without** representations (they would copy personal data);
  events shipped to our KSA log store; retention **90 days** (same as A2 `auth_security_events`). Logs follow
  AC-A7 (no tokens, codes or passwords).
- **Data at rest:** Keycloak keeps password hashes and OTP secrets in its database. As far as known, Keycloak does
  not field-encrypt OTP secrets (verify at build). So ADR-0013 A1's "seed encrypted with a platform key" (AC-M6) is
  **not** met inside Keycloak; we rely on a dedicated encrypted DB instance with its own KMS key, no runtime access
  from our app, encrypted backups in KSA (residual R5). Passkeys later reduce this.
- **Backups / deletion (G6):** Keycloak's DB backups hold personal data too. Deleting a person deletes the Keycloak
  user; the ADR-0013 A1.8 option C deletion ledger also covers Keycloak user ids and is replayed after a Keycloak
  DB restore.
- **Local dev / CI:** a Keycloak container in the local compose stack with a synthetic test realm; tests run
  against it. Never a shared or real realm.
- **PDPL:** Keycloak is our own processing system (self-hosted, KSA), not a sub-processor. The data map gains the
  Keycloak database (name, e-mail, password hash, OTP secret, login events with IP). Brokered logins to Microsoft /
  Google keep the ADR-0016 D7 cross-border note.

### D7. What is superseded and what stays ours
Applied when this ADR is ACCEPTED (claude-orch updates the status lines of the older ADRs then; their text stays
for history).

**ADR-0002 A2 (pre-tenant global state, identity doors)**
| Item | Result |
|------|--------|
| A2.1 `users` new columns `totp_*`, `password_changed_at`; `user_recovery_codes`; `auth_login_tickets`; `password_reset_tokens`; `auth_throttle` | **Superseded** — not built (Keycloak) |
| A2.1 `users.password_hash` (existing, 0002) | **Superseded** — made nullable then dropped by the reduced T-0091; `users` gains the (issuer, `sub`) link |
| A2.1 `tenants.mfa_required`; `sessions` new columns (`authenticated_at`, `mfa_verified`, idle fields); `auth_security_events` (our callback/pre-tenant failures) | **Stay ours** |
| A2.1 `platform_data_keys` | **Superseded** (no platform identity secret left in our DB) |
| New global table: OIDC login state (ADR-0016 D6.2 shape) | **Added** (needs the A1.1 allow-list row; reduced T-0091) |
| Doors `auth_throttle_*`, `auth_ticket_*`, `auth_recovery_code_consume`, `auth_reset_*`, `auth_password_change`, `auth_mfa_*`, `platform_keys_wrapped`, `auth_find_user` (returns a password hash) | **Superseded** |
| Doors `auth_list_memberships`, `auth_resolve_session`, `auth_switch_session`, `auth_session_touch`, `auth_revoke_session`, `auth_revoke_user_sessions`, `auth_invite_lookup`, `auth_purge_expired`, `auth_security_event_record` | **Stay** (purge also sweeps login state) |
| `auth_create_session` | **Changed**: input = user found by (issuer, `sub`) + tenant + token hash + `authenticated_at` + `mfa_verified` (from the checked `acr`) + Keycloak `sid`; membership/tenant checks, MFA rule and clamping unchanged. No ticket |
| `auth_invite_accept_new` / `_existing` | **Changed**: one accept door keyed by (issuer, `sub`) + verified e-mail = invite e-mail; creates the `users` row on first use (DB-generated id) |
| New doors | `auth_login_state_put/take`, `auth_find_user_by_subject`, `auth_revoke_sessions_by_kc_sid` (back-channel logout) |
| MFA rule, Input rule, Refusals rule, A2.4 rules 2–5, memberships INSERT revocation | **Stay** |
| A2.5 tests | (g) (i) (l) (n) (o) (p) (q) (r) (s) (u-memberships) **stay**; (h) applies to invites + login state; (j) (k) (t) (v) (w) move to Keycloak config tests (D8) |
| R1 / O1 (`app_auth` role) | **Stay**. R1 is now narrower (no password/MFA writes), but session creation is still a door; O1 still recommended before the first external tenant |

**ADR-0013 A1 (platform identity keys)**
| Item | Result |
|------|--------|
| A1.1–A1.4, A1.7 (keys `identity-enc`, `identity-mac`, `throttle-mac`, their KMS key, `LocalKek` guard, rotation, tests) | **Superseded** — nothing to protect in our DB. Revived by a new amendment if a global identity secret ever returns |
| A1.5, A1.6 | Moot |
| **A1.8 G6 option C** (deletion ledger) | **Stays**, extended to Keycloak user ids (D6) |
| Points 1–6 (tenant DEKs, blind index, field encryption) | **Unchanged** |

**ADR-0016 (SSO design)**
| Item | Result |
|------|--------|
| D1.1 protocol rules, D6.2–D6.5 | **Re-targeted**: they now describe our app ↔ Keycloak. Keycloak ↔ customer IdP validation is Keycloak config (D4.4), checked by config tests |
| D1.2 consumer accounts rejected, D1.3 platform-owned app registrations, D1.4 minimal scopes, no customer secret | **Stay**, implemented as Keycloak IdP settings per Organization |
| D2 `sso_connection` (mode, JIT, verified domains, DNS checks, no tenant enumeration) | **Stays ours**; adds the Organization id + IdP alias; storage of IdP endpoints moves to Keycloak |
| D3 link per membership | **Changed**: link lives in Keycloak (global); **D3.3 tenant binding stays** via D4.3; D3.4 (SSO never changes global user) stays |
| D4 JIT, D5 MFA (TOTP after SSO by default, Entra trust-IdP-MFA opt-in), D6.8 REQUIRED mode, D6.10 platform admins never SSO, D7, D8 prerequisites | **Stay**; D5 enforced through `acr` (D5 above) |
| D9 SSO-1 … SSO-12 | **Stay** as build criteria; SSO-3 splits into our-callback tests and Keycloak-broker config tests |

**T-0040 §3 acceptance criteria**
| Group | Result |
|-------|--------|
| AC-L1–L5, AC-P1, AC-M2, AC-M3, AC-R1–R3, AC-R5 | **Moved to Keycloak**: each becomes a config setting + a test against the pinned Keycloak in CI (D8). AC-L4 per-source part → edge rate limit (R4) |
| AC-M1 (pending-MFA ticket) | **Superseded** — the MFA step happens inside Keycloak; our API never sees a half-logged-in state |
| AC-M4 (MFA policy per tenant), AC-M5 (re-auth ≤ 5 min) | **Stay ours**, enforced via `acr` + `auth_time` |
| AC-M6 (seed under platform key) | **Not met** — residual R5 |
| AC-L6 (no password hash in DTO/log) | Trivially met (we hold none); log scan stays |
| AC-S1–S7, AC-T1–T3, AC-I1–I6, AC-U1/U2, AC-A1–A7, AC-K1–K6, AC-C1–C4, AC-X1, AC-R4, AC-R6 | **Stay ours** (AC-R4 via back-channel logout) |
| AC-T4 (platform admin separate), AC-B1 (break-glass) | **Stay**, now via the separate platform realm; the break-glass runbook adds Keycloak admin recovery |
| AC-SSO1 | **Stays** (D4.3, D4.4) |

### D8. Mandatory tests (for the build cards)
- **KC-1** Every D2.3 ID-token check has a negative test (wrong iss/aud/alg, expired, bad nonce, reused state,
  missing PKCE, unknown `kid`).
- **KC-2** A login needing MFA for the target tenant is refused when `acr` is below LoA 2, even if Keycloak issued
  the token.
- **KC-3** Absolute timeout counts from `auth_time`: a silent Keycloak SSO reuse after our absolute bound does not
  give a new session without re-authentication.
- **KC-4** Tenant binding: a login brokered by tenant B's IdP never opens tenant A, for a person who is a member of
  both (ADR-0016 SSO-2).
- **KC-5** First broker login with a matching e-mail does not link to an existing account without that account's
  login + OTP (AC-SSO1).
- **KC-6** Back-channel logout: a password reset in Keycloak ends our sessions in every tenant; an unsigned or
  wrong-audience `logout_token` is refused.
- **KC-7** Keycloak config tests against the pinned container: password policy, Argon2 params floor, OTP reuse off,
  brute-force temporary lockout 5/15, reset link TTL ≤ 30 min, reset keeps OTP, generic login/reset answers with a
  timing bound (AC-L2), self-registration off, ROPC/implicit off, exact redirect URIs, impersonation off.
- **KC-8** Config drift: the applied realm config equals the versioned config (CI).
- **KC-9** No Keycloak token, code, verifier, state or nonce in our DB (except the hashed login-state row), logs
  or audit (AC-A7 / SSO-8 pattern scan).
- **KC-10** The provisioning service account cannot read or set a credential and cannot reach the platform realm.
- **KC-11** Tenant-realm tokens are rejected on `platform_*`; platform-realm sessions are rejected on tenant APIs.

### Residual risks (named, accepted unless the Owner says otherwise)
- **R1** (from A2) SQL as `app_user` can create sessions through the doors → O1 `app_auth` role before the first
  external tenant.
- **R2** A lost back-channel logout leaves our session alive until its idle/absolute timeout → delivery failures
  alerted; idle ≤ 30 min default bounds the window.
- **R3** The provisioning credential can create accounts and send action e-mails → least privilege, secret store,
  audited, never in the browser.
- **R4** Per-account lockout can be triggered by anyone who knows the e-mail (DoS) → temporary lockout + edge rate
  limit per source.
- **R5** OTP secrets and password hashes sit in the Keycloak DB without application-level encryption → dedicated
  encrypted instance, own KMS key, no app access, encrypted KSA backups; passkeys later.
- **R6** Keycloak itself (CVE in a pinned release) → patch window, admin console off the internet, config review.
- Exploit-level detail of the misconfiguration paths behind KC-3 … KC-6 is kept in the private companion repo
  (PRIVATE-REPO.md), not here.

## Alternatives considered
- **Build identity ourselves (ADR-0002 A2 + ADR-0013 A1 as accepted)** — rejected by the Owner's direction: most
  security-critical code to own and maintain; Keycloak already does it.
- **Hosted identity SaaS (Auth0/Okta/Entra External ID/Cognito)** — rejected: licence/pricing can change on us,
  personal data outside our control and possibly outside KSA.
- **Other open-source IdPs** (e.g. Ory Kratos/Hydra, Zitadel, Authentik) — not chosen: Keycloak has foundation
  governance (CNCF) with a permissive licence and the widest adoption; some alternatives are single-vendor
  governed or use licences that are less permissive.
- **SPA as a public OIDC client holding tokens** — rejected: tokens in the browser, and we would lose our
  `__Host-` cookie + CSRF model. BFF keeps the session ours.
- **Accept Keycloak access tokens as bearer tokens on `/v1`** — rejected for web: re-opens token theft by XSS and
  bypasses our tenant binding and per-request status checks (AC-S5).
- **Realm per tenant / groups per tenant** — see D3.

## Consequences
+ Passwords, MFA, lockout, reset, e-mail verification and SSO brokering come from a maintained, foundation-governed
  project; our riskiest code shrinks to an OIDC client + session issue.
+ Tenancy, roles, audit, sessions and CSRF stay ours, so ADR-0002 isolation and all tenant-side T-0040 criteria hold.
+ Fewer global tables and definer doors than A2; no platform key ring for identity.
− One more service to run, patch and back up (Keycloak + its DB) — claude-devops work and an on-call item.
− The login, reset and MFA screens are Keycloak themes, not our React app (Arabic/RTL theme work for claude-web/ux).
− Realm-wide password and lockout policy for all tenants.
− AC-M6 not met (R5); per-(account, source) lockout only with an edge limiter (R4).
− Session revocation from Keycloak depends on back-channel delivery (R2).

## Cards (claude-orch applies after acceptance)
| Card | Change |
|------|--------|
| **T-0091** (identity tables) | **Superseded as written → reduced**: OIDC login-state table, `users` (issuer, `sub`) link + drop `password_hash`, the D7 changed/new doors, A2.5 tests that stay. Nothing of A2 that D7 marks superseded |
| **T-0093** (identity crate) | **Reduced**: OIDC BFF client (code + PKCE, ID-token checks, `acr`/`auth_time`), session issue/switch/step-up, back-channel logout, invites + provisioning client, membership deactivate, CSRF/Origin. No password, TOTP, recovery, lockout or reset code |
| **T-0095** (web auth screens) | **Reduced**: login redirect, callback page (strip + POST), tenant select, links to Keycloak account pages; Keycloak login theme ar/en RTL (may be its own card) |
| **T-0097** (ADR-0016, done) | No rework; ADR-0016 partly superseded as in D7 |
| **T-0094** (access crate) | **Unchanged** |
| T-0099 (tenant lifecycle + platform admin) | **Changed**: platform-admin login via the `datropix-platform` realm; break-glass adds Keycloak admin recovery |
| T-0041 (isolation suite) | Adds KC-4 and KC-11 |
| **New** (claude-devops) | Keycloak in local compose + KSA IaC: own DB, admin host private, version pin, events shipping, backups |
| **New** (claude-security) | Realm baseline + config-as-code + KC-7/KC-8 config tests |

## Open points for the Owner
- **O-K1** Accept option B (one realm + Organizations) over realm-per-tenant. Recommended.
- **O-K2** Accept residuals R4 and R5 (or ask for an edge limiter design / passkeys earlier).
- **O-K3** Login screens become Keycloak themes (Arabic/RTL theme needed before the first external tenant).

## References
- ADR-0002 (A1.1, A1.3, A1.4, A2) · ADR-0004 (KSA region) · ADR-0013 (A1, A1.8) · ADR-0016 · T-0040 threat model
  §3–§5 (`reports/security/2026-12-08_1500_T-0040_threat-model-platform-core.md`) · `specs/platform-core.md` §5
- OpenID Connect Core 1.0 · OIDC RP-Initiated Logout 1.0 · OIDC Back-Channel Logout 1.0 · RFC 7636 (PKCE) ·
  RFC 9700 (OAuth 2.0 Security BCP) · IETF draft "OAuth 2.0 for Browser-Based Applications" (BFF pattern) ·
  Keycloak server administration and hardening guides. Cited from knowledge on 2026-12-12 (web lookup was not
  available in this session); every Keycloak-version-specific behaviour marked "verify" must be checked against the
  pinned release's documentation by the build card.
