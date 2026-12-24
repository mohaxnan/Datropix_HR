# ADR-0017 — Identity via Keycloak (login, MFA, lockout, reset, SSO brokering)

**Date:** 2026-12-12 (round 2: review fixes, same day)
**Status:** ACCEPTED 2026-12-10 — accepted by Owner via claude-orch, together with the CONSTRAINTS §4 amendment
in D9 (O-K4). claude-orch applies the D9 text to CONSTRAINTS.md and the older ADRs' status lines in its batch PR.
**Proposed by:** claude-security (card T-0100)   **Decided by:** Owner
**Reviewers:** claude-qa + claude-backend
**Scope:** design. Nothing is built by this ADR. It changes the scope of T-0091 / T-0093 / T-0095 / T-0099 (section "Cards").
Accepting it also needs the CONSTRAINTS §4 amendment in section D9 (Owner accepts both together).

## Context

- Owner direction 2026-12-12: do not reinvent the wheel; prefer free, modifiable, interoperable components whose
  licence cannot change on us later (permissive licence + foundation governance).
- claude-orch chose **Keycloak** for identity. Facts from the build-vs-reuse research (T-0101,
  `reports/analysis/2026-12-12_build-vs-reuse.md`, sources [K1]–[K14] there): licence **Apache-2.0** since the start,
  no licence change found; **CNCF Incubating since 2023-04-10** (a foundation owns the project and trademark, so a
  single company cannot relicense future versions; released Apache-2.0 code stays forkable). Latest release checked:
  **26.8.2 (2026-11-05)**. Our Rust app keeps **tenancy, access (roles/permissions), audit and the HR domain**.
  T-0091 (our own identity tables) is paused.
- What we had designed to build ourselves: ADR-0002 **A2** (global identity tables + 20 definer doors for login,
  MFA, tickets, throttling, reset, invites), ADR-0013 **A1** (platform keys for TOTP seeds, recovery codes,
  throttle MACs), ADR-0016 (SSO with Entra ID / Google), and the T-0040 §3 acceptance criteria. Building and
  maintaining credential storage, TOTP, lockout and reset ourselves is the riskiest code in the product; Keycloak
  has these features, tested by a large user base.
- The rules that must survive the move: one tenant per session (ADR-0002 A1.4), tenant taken from an active
  membership (T-0040 AC-T1), `__Host-` session cookie + CSRF token + Origin check (AC-S3, AC-C1–C3), a customer's
  IdP can never reach another tenant (ADR-0016 D3.3), an IdP-asserted e-mail is not proof of mailbox (ADR-0016
  D3.5), tenant admins never change global credentials and global e-mail change is platform/break-glass only
  (AC-U1, ADR-0002 A2.4 rule 1, T-0040 G3), nothing personal leaves KSA (CONSTRAINTS), no secrets in the repo.

## Decision

### D1. Roles of the two systems
| Concern | Owner after this ADR |
|---------|---------------------|
| Who the person is: credentials (password), MFA factors, lockout, password reset, e-mail verification, brokering to a customer IdP | **Keycloak** |
| Which tenants the person may enter, with which roles; the session cookie the API accepts; CSRF; per-tenant MFA policy; global user status; audit; HR data | **Our app** (unchanged) |

Keycloak **authenticates**; our app **authorises**. Keycloak roles, groups and organization membership are never
read for an access decision in our app. Our DB stays the only source of memberships and roles (ADR-0002, T-0090,
T-0094).

**Minimum Keycloak version: 26.8.2** (the release the research verified: Organizations, recovery codes, WebAuthn and
passkeys are `Type.DEFAULT` features; Argon2 is the default hash for non-FIPS; brute-force login failures are stored
in the database). Production pins an exact 26.x patch ≥ 26.8.2, image by digest; a newer patch is adopted only
after the KC-7/KC-8 config tests pass on staging (D6).

### D2. How our app trusts Keycloak (BFF, OIDC code flow + PKCE)
1. Our **API is the only OIDC client** for the web app (backend-for-frontend). It is a **confidential client**
   using the Authorization Code flow with **PKCE S256**. Client authentication: `private_key_jwt` preferred, client
   secret allowed (v1 default); the credential lives in the secret store (rules 17/25), never in the repo or the SPA.
   Keycloak client settings: standard flow only; implicit, direct access grants (ROPC), device flow and service
   accounts **off** on this client; exact redirect URIs (no wildcards); exact web origins; PKCE S256 required.
   Outbound calls from the `identity` crate (token, JWKS, Admin API, events) go only to the configured Keycloak
   hosts (allow-list in config; never a URL taken from a request — AC-I5).
2. The browser never receives a Keycloak token. Our API exchanges the code, **validates the ID token**, keeps only
   the claims it needs (`sub`, `sid`, `auth_time`, `acr`, `email`, `email_verified`, brokering IdP alias — D4.3),
   and discards the tokens. We store **no access, refresh or ID token** (logout therefore does not need
   `id_token_hint` — D2.10). Our `/v1` API never accepts a Keycloak bearer token (mobile = later ADR, spec §5 Phase 5).
3. ID-token checks (all must pass, each with a negative test): signature against the realm JWKS (fetched only from
   the configured Keycloak host; refreshed on unknown `kid` at most once per 60 s so forged `kid`s cannot make us
   hammer Keycloak); `alg` allow-list (asymmetric only, never `none`/HS*); `iss` = our realm issuer exactly;
   `aud` = our client id (and `azp` if present); `exp`/`iat` with ≤ 5 min skew, `nbf` checked **if present**;
   `nonce` matches; `auth_time` present; `acr` one of the values pinned in the realm's acr→LoA mapping (D5).
4. Login state (state, nonce, PKCE verifier) follows **ADR-0016 D6.2** unchanged: a pre-tenant row, `state` stored as
   a SHA-256 hash and looked up by hash, verifier + nonce in clear ≤ 10 min, bound to the browser's pre-session
   cookie, single use, deleted on use, swept on expiry. `redirect_uri` is built from the configured base URL
   (AC-I5), never from `Host`. Login start creates that row, so it is a `POST` that returns the authorize URL
   ("GET never changes state"; contract in `openapi.yaml` with T-0093).
5. Callback follows **ADR-0016 D6.4**: Keycloak returns to a **web route**; the SPA strips `code`/`state` from the
   URL (`Referrer-Policy: no-referrer`) and POSTs them to the API with the pre-session CSRF token + Origin check.
   "GET never changes state" stays without exception. The callback and invite-accept endpoints keep our own
   per-source throttle (AC-L1, our part).
6. After validation our API issues **our own** session exactly as today: `__Host-` cookie, `Secure; HttpOnly;
   SameSite=Lax; Path=/`, no `Domain`, ≥ 256-bit token stored as SHA-256 (AC-S2/S3), bound to **one tenant**
   chosen from the person's active memberships (A1.4, AC-T1). CSRF token + Origin check on every non-safe request
   (AC-C1–C3) are unchanged, because the session is still ours.
7. Keycloak runs on its **own host name** (for example `auth.<product-domain>`), never on the API/web host, so its
   cookies can never collide with or read ours. Keycloak's own cookies are Keycloak's business; our API never trusts
   them. That host gets its own security headers and CSP (AC-C4, D6 "Theme").
8. **Timeouts stay ours.** Idle and absolute timeouts are enforced on our session (AC-S4/S6). The absolute expiry
   counts from the ID token's **`auth_time`** (this is A2's `authenticated_at`), so a silent reuse of a live Keycloak
   SSO session can never extend a login past the tenant's absolute bound.
   - **Every** authorize request sends `max_age` = the remaining absolute bound (in seconds) for that tenant; a new
     login (no session of ours) sends the full bound.
   - At the callback: if `now − auth_time` ≥ the absolute bound, **or** the remaining time is < **5 min**, the API
     **creates no session** and restarts authorize with `prompt=login` (and `max_age=0`). One automatic restart
     only; a second short result is an error page, never a seconds-long session.
   - The Keycloak SSO session limits are set at or below the platform bounds (idle ≤ 60 min, max ≤ 24 h).
9. **Re-auth for sensitive actions** (AC-M5, ≤ 5 min): an authorize round trip with `prompt=login`, `max_age=0` and
   the MFA level (D5); the API checks `auth_time` ≤ 5 min and `acr`. Then our session token is rotated (AC-S1).
10. **Logout (our side ends the Keycloak session server-side).** Our logout: (a) revokes our session row; (b) our
    API deletes the Keycloak user session for the stored `sid` through the **Admin API** (D4.6 client), so no
    Keycloak SSO session is left on the device; (c) the browser goes to **our own** signed-out page. We do **not**
    send the browser to Keycloak's end-session endpoint (without `id_token_hint` it shows a confirmation page that a
    user on a shared computer may leave open, keeping a live Keycloak session). If step (b) fails, our session is
    still revoked, the failure is logged and retried by the worker, and the next authorize from that browser is sent
    with `prompt=login`. Test KC-12.
11. **Back-channel logout endpoint (Keycloak → our API).** OIDC Back-Channel Logout is enabled for our client, with
    "session required" on, so tokens carry `sid`. Endpoint contract:
    - server-to-server `POST`, `application/x-www-form-urlencoded`, single field `logout_token`; reachable from the
      Keycloak hosts over the private network only (not routed from the internet);
    - **outside** our session/CSRF/Origin layer (it carries no cookie and no CSRF token by design); its own route
      group with a body size limit and a per-source rate limit;
    - `logout_token` checks, all must pass: signature against the realm JWKS, same `alg` allow-list, `iss` = realm
      issuer, `aud` = our client id, `iat` within skew, `exp` if present, **`events` contains
      `http://schemas.openid.net/event/backchannel-logout`**, **`nonce` absent**, `sid` or `sub` present, **`jti`
      single use** (kept in a short replay cache for the token lifetime + skew; a repeat is refused);
    - action: revoke every session of ours carrying that `sid` (or every session of that (issuer, `sub`) when no
      `sid`); answer `200` with no body; any failed check → `400`, no detail. Never creates or extends a session.
12. **Revocation that does not depend on a live Keycloak session.** Back-channel logout only fires while the person
    still has a Keycloak session; ours lives up to 12–24 h, Keycloak's at most 60 min idle. So our app also reads
    Keycloak's **events** and revokes by user:
    - **Mechanism:** the worker polls the realm's user events and admin events through the Admin API every
      **60 s**, with a stored high-water mark (event time + id), using a dedicated **events-reader** client that has
      only the `view-events` role (D4.6). No custom Java code inside Keycloak (no event-listener SPI of ours).
    - **Events that revoke** every session of that (issuer, `sub`) in **all** tenants (`auth_revoke_user_sessions`):
      password update/reset; OTP or other credential added, updated or removed; user disabled or deleted (also by an
      admin); user logout from the account console; a federated-identity link added or removed. Exact event type
      names are pinned for 26.8.x by the build card's config test (KC-6).
    - **Max lag:** 60 s poll + processing → **≤ 2 min** in normal operation. Keycloak keeps events in its DB with an
      expiry ≥ 7 days, so a worker outage catches up from the high-water mark. If the feed is more than **5 min**
      behind, an alert fires; if more than **15 min** behind, our API refuses sensitive actions (re-auth required,
      D2.9) until it catches up (fail closed for the risky part only; reading stays available).
    - Back-channel logout stays on as the fast path; the event feed is the guarantee (AC-R4, AC-M5, AC-S5).
13. **Global user status stays ours.** `users.status` in our DB is the only status our API checks per request
    (AC-S5). A platform disable (T-0099 platform door) sets `users.status`, revokes our sessions at once, and sets
    Keycloak `enabled = false` through the Admin API in the same operation (retried by the worker until it
    succeeds). A disable done directly in Keycloak (platform-realm admin) is picked up by D2.12: it revokes our
    sessions and raises an alert, and Keycloak then refuses new logins; it does **not** write `users.status`
    (A2.4 rule 1: no runtime role writes `status`). Re-enabling is only through the T-0099 platform door. An
    enable done directly in Keycloak also raises the alert (R3) and grants nothing: our API still refuses a user
    whose `users.status` is not active, and the worker sets Keycloak `enabled` back to match `users.status`.

### D3. Tenant mapping — recommendation: **one realm per environment + Keycloak Organizations**
| Option | For | Against |
|--------|-----|---------|
| **A — realm per tenant** | Strong separation of IdP config and password policy per tenant | Breaks our model: one person = one global identity in many tenants (domain-model §1). The same person would have one password and one MFA per tenant, "switch company" would need a new login, and invites to an existing person could not reuse their account. Many realms are costly to run and to keep consistent (config drift, startup/admin cost grows with realm count). Platform admins would need cross-realm rights |
| **B — one realm, Organizations (recommended)** | Matches the global-identity model. Keycloak docs (26.8.2): the Organization feature "enables multi-tenancy within a realm", is supported and on by default, and supports onboarding via identity brokering. An Organization per tenant holds that tenant's linked customer IdP and its e-mail domains, which is exactly ADR-0016's per-tenant SSO connection. One password policy and one hardened config to review | Realm-wide settings apply to all tenants (password policy, lockout): accepted, these were platform defaults in our spec anyway. Federated-identity links in Keycloak are per user (global), so tenant binding must be enforced by our app (D4.3). Docs list only "core" Organization capabilities (no per-organization roles/themes) — we need none of them |
| C — one realm, groups per tenant | Simple | Re-creates authorisation inside Keycloak, which D1 forbids; no per-tenant IdP brokering |

**Decision: B.** One realm `datropix` per environment for tenant users. One Keycloak Organization per
tenant **only when** the tenant has an SSO connection (ADR-0016). The Organization id is stored on our side
(`sso_connection`); Organization membership is **not** an access source (D1). Identity providers shared across
organizations (new in 26.8) are **not** used: each customer IdP belongs to exactly one Organization.

**Platform admins use a separate realm** (`datropix-platform`) with its own client, mandatory MFA, no brokering,
no self-service. A token from the tenant realm can never reach `platform_*`, and the reverse (T-0040 AC-T4,
ADR-0016 D6.10). The Keycloak `master` realm is used only to bootstrap and administer Keycloak, never for people.

### D4. Link between a Keycloak account and our data
1. Our global `users` row keeps the person (ADR-0002 A1.1), linked by **(realm issuer, `sub`)** stored on the row
   (unique). Never by e-mail. Our `users` row no longer holds a password hash, TOTP seed or recovery codes.
2. **E-mail (keeps ADR-0002 A2.4 rule 1 and T-0040 G3).** `users.email` is written **once**, by the accept door when
   the row is created (D4.5), and afterwards **only** by the T-0099 platform door (platform admin / break-glass,
   audited), which changes it in Keycloak through the Admin API in the same operation. The login callback **never**
   writes `users.email`; a difference between the token e-mail and `users.email` is logged as a mismatch event
   (as ADR-0016 D3.4), not copied. Keycloak settings: **self-service e-mail change off** (the user-profile `email`
   attribute is editable by admins only; the update-email feature/action off; account console cannot edit e-mail),
   e-mail verification on, duplicate e-mails off, user self-registration **off** (invite-only), username edit off.
   KC-7 asserts each.
3. **Tenant binding for brokered logins (keeps ADR-0016 D3.3).** Keycloak stores a customer-IdP link on the global
   Keycloak user, which ADR-0016 rejected as a link model. We keep the protection by a rule in **our** callback: the
   ID token carries the alias of the IdP that brokered this login (user-session-note mapper `identity_provider`;
   mapper pinned in realm config). A brokered login opens a session **only** in the tenant whose Organization owns
   that IdP alias, and only if the person has an active membership there. A non-brokered login (Keycloak password +
   OTP) may open any tenant the person is a member of, except tenants in SSO mode `REQUIRED` for that member
   (ADR-0016 D6.8, break-glass OWNER accounts excepted).
4. **First broker login (Keycloak flow).**
   - Never links to an existing account by e-mail match alone. Linking a customer IdP to an existing Keycloak
     account requires that account's own login **and** OTP (ADR-0016 L1/L2, AC-SSO1). "Link by e-mail sent to the
     existing account" alone is **off**.
   - **Creates no Keycloak account on its own.** The first-broker-login flow has no "create user if unique" step;
     a brokered login with no linked account and no pending invite ends with a generic refusal. A new account
     appears only through our invite path (D4.5) or our JIT rule (ADR-0016 D4), both via the provisioning client.
   - The federated link is keyed by the IdP's **issuer + stable subject** (Entra: `oid` within the pinned `tid`;
     Google: `sub`), never by e-mail (ADR-0016 D3.2); the build card pins the broker's user-id claim.
   - Each customer IdP: issuer pinned to that customer's directory (Entra `tid` / Google `hd`, ADR-0016 D1.2),
     signature validation on, PKCE on, no customer-supplied URL fetched (ADR-0016 D2), **"trust e-mail" off**,
     sync mode that never overwrites the Keycloak e-mail from the IdP (D4.2).
5. **Invites stay ours** (`user_invites`, tenant-owned, RLS, ADR-0002 A2.4.3). **Verified e-mail rule (keeps
   ADR-0016 D3.5):** an e-mail counts as verified for invite acceptance only if
   - the login was **not brokered** and Keycloak itself verified the mailbox (verify-e-mail required action
     completed, `email_verified = true`), **or**
   - the login **was brokered** and the e-mail's domain is in that tenant connection's `verified_domains`
     (DNS-proven by us, ADR-0016 D2). Since "trust e-mail" is off, Keycloak's `email_verified` after a brokered
     login is never taken as proof; an IdP-asserted `email_verified` is never trusted for acceptance.
   Acceptance:
   - *Existing person:* signs in at Keycloak (with the MFA level the inviting tenant requires); our accept door adds
     the membership only if the e-mail (verified by the rule above) equals the invite e-mail (AC-I3: their own
     login + MFA, no credential set or changed).
   - *New person:* our API asks Keycloak (provisioning client) to create the account with required actions
     *verify e-mail, set password, configure OTP* and to e-mail the action link **to the invited address**
     (mailbox proof). The membership and the `users` row are created by our accept door only after a callback whose
     (issuer, `sub`) is that account and whose verified e-mail equals the invite e-mail.
   - Responses to the inviter stay identical for new vs existing e-mail (AC-I3).
6. **Keycloak clients used by our backend** (each its own credential in the secret store, used only by the
   `identity` crate or worker, every call audited on our side):
   - **login client** (D2.1) — no service account;
   - **provisioning client** — the smallest admin rights that allow: create a user, set required actions, send the
     actions e-mail, read a user by e-mail, **delete a user session** (logout, D2.10), set `enabled`/e-mail (only
     called from the T-0099 platform door), manage Organization IdP links/domains (platform path only). It can never
     read or set a password or OTP value and has no rights in the platform realm. Keycloak fine-grained admin
     permissions are used to narrow it further where the pinned version supports them; whatever stays realm-wide is
     residual R3;
   - **events-reader client** — `view-events` only (D2.12).
7. **Who may change identity.** Tenant admins have **no** Keycloak admin role. All Keycloak admin actions go through
   our API (provisioning client) or the platform realm's admins. So "tenant admins manage memberships only" (AC-U1,
   G3) holds by construction. User impersonation in Keycloak is disabled. A tenant admin may **unlink** a member's
   SSO only in the sense of our data: ending that member's access through the connection (our membership/connection
   state). Removing the **global** Keycloak federated link is a platform action (T-0099), because the link is
   global and a tenant must not change global identity (AC-U1).

### D5. MFA, lockout, reset, SSO — now Keycloak features, policy still ours
- **Password policy** (realm): length ≥ 12, ≤ 256 bytes; password blacklist (file in the deployment, no third-party
  call); not e-mail/username. Hashing: Keycloak's Argon2 (default for non-FIPS in 26.8.2) with parameters at least
  the OWASP Password Storage set (replaces the T-0040 §5 m=64 MiB default; KC-7 asserts the floor).
- **MFA:** TOTP (RFC 6238, 30 s, look-around ±1, **reusable code off** so a used code is refused); **recovery codes**
  (credential type, default feature in 26.8.2) as the self-service fallback; break-glass path otherwise (AC-R5).
  WebAuthn/passkeys may be added later without changing this ADR.
- **MFA policy stays ours** (ADR-0002 A2.3 "MFA rule": the user has MFA, **or** tenant `mfa_required`, **or** a
  privileged role in that tenant). The realm maps LoA 1 = password, LoA 2 = password + OTP (mapping pinned in realm
  config; KC-2 asserts the `acr` string values). Our API decides per login and per tenant switch, requests the level
  through `acr_values`, and **verifies the returned `acr`**. A session that needs MFA is never issued from an ID
  token without the MFA level — trust is in the checked claim, not in the Keycloak flow config alone.
  - **"The user has MFA"** is enforced in two places so that a person who enrolled OTP is **always** asked for it,
    even in a tenant that does not require MFA:
    1. **Keycloak flow:** the LoA 1 step of the browser flow contains "Condition — user configured → OTP form",
       so a user with an OTP credential is asked for OTP at every login, whatever level we request;
       - *Note T-0139 (2026-12-12, finding L3):* that OTP used to leave the login at LoA 1, so an MFA company made
         the API step up and Keycloak asked the same OTP again. The realm now has a level `loa2` reached only when
         that OTP step succeeded **in the same authentication** (no factor of its own, never enrols, never reused
         from an earlier login) and a level `loa2-required` (OTP, enrolment if missing) for step-up / re-auth into
         an MFA company. The API asks `loa2` at every sign-in and accepts both as LoA 2. One OTP prompt per
         sign-in; the trust rule above is unchanged (realm README + card T-0139);
    2. **Our API:** `users.mfa_enabled` becomes a **mirror** of "this user has an OTP credential in Keycloak",
       written only by the D2.12 event feed (credential added/removed). If the mirror is true, the API requests
       LoA 2 and requires `acr` ≥ LoA 2. A stale `false` (≤ 2 min) is covered by (1); a stale `true` only asks for
       more, never less.
  - Switching to a tenant that needs a higher level than the current session has → step-up round trip (keeps A2
    `auth_switch_session` logic).
- **Removing or resetting a factor** in Keycloak's account console requires fresh re-authentication (KC-7 checks the
  pinned version), revokes our sessions through D2.12, and is forwarded as an audit/alert (AC-M5). Password reset
  **never** removes OTP (reset-credentials flow without an OTP-reset step; AC-R3).
- **Lockout:** Keycloak brute-force detection on, temporary lockout (5 failures → 15 min, spec §5), never permanent.
  Keycloak counts per account, not per (account, source) as T-0040 AC-L4 wanted → a per-source rate limit on the
  Keycloak login and reset endpoints at the load balancer/ingress is required, and the per-account lockout DoS is
  residual R4. AC-L4's "failed-login burst raises the tenant OWNER alert": the D2.12 feed maps Keycloak
  login-failure / lockout events for a user to that user's tenants and raises the OWNER alert there (our audit).
- **Reset:** Keycloak reset-credentials flow; generic answer for known/unknown e-mail (AC-R2); link only to the
  address on record; action-token lifetime ≤ 30 min (AC-R1); reset creates no session of ours (AC-R3) and revokes
  ours (D2.12). The reset pages are Keycloak pages: `Referrer-Policy: no-referrer` and the action token in the URL
  are Keycloak/theme config, asserted by KC-7 (AC-I4 reset half).
- **Enumeration:** generic login and reset messages; AC-L2 (identical answers + timing bound) becomes a test
  **against our pinned Keycloak** in CI.
- **SSO (ADR-0016):** customer Entra ID / Google become **identity providers brokered by Keycloak** (built-in
  `microsoft` / `google` providers or generic OIDC), linked to the tenant's Organization with its verified domains.
  Our DNS TXT domain verification (ADR-0016 D2) stays ours: a domain is written to the Organization only after our
  check passes, by the platform/provisioning path. Discovery (ADR-0016 D6.1) = our API resolves the connection from
  the e-mail domain / company login link and passes `kc_idp_hint` with that alias.

### D6. Running Keycloak
- **Self-hosted** by us in the KSA region (ADR-0004), production mode only, TLS, behind our load balancer with
  trusted proxy headers from that load balancer only. No Keycloak SaaS. Version **pinned** (≥ 26.8.2, D1); security
  releases applied within the patch window of our runbook; upgrades tested on staging with the realm config.
- **Availability:** at least **2 instances** in production (sizing from the research: ~1.25 GB memory per instance,
  1 vCPU per ~15 logins/s), health-checked; its DB with Multi-AZ. While Keycloak is down nobody can **start** a
  session, but existing sessions of ours keep working (our API never calls Keycloak per request). Residual R7.
- **Own database**: Keycloak uses its own PostgreSQL database and credentials. In production its own DB instance
  (separate from the app DB); never shared roles. Our runtime roles have no access to it; Keycloak has no access to
  ours. No User Storage federation from our DB.
- **Admin console** on a separate admin host name reachable only from the private admin network; no internet
  exposure. The bootstrap admin is removed after setup; platform-realm admins use MFA.
- **Realm config as code**: realm, clients, flows, policies, mappers and the login theme are exported/applied from
  a versioned config (no secrets in it), with a CI check that the applied config matches. Any change = PR with
  claude-security review.
- **Theme:** the Arabic/RTL login theme (Keycloak `keycloak.v2` base with the shipped `messages_ar`, or a
  Keycloakify React build) is code we own: no inline scripts, strict CSP and the AC-C4 headers on the Keycloak host,
  no user-controlled HTML in messages, reviewed by claude-security (residual R8).
- **Events:** login and admin events on; admin events **without** representations (they would copy personal data);
  events kept in Keycloak ≥ 7 days for D2.12 catch-up, shipped to our KSA log store; retention **90 days** (same as
  A2 `auth_security_events`). Logs follow AC-A7 (no tokens, codes or passwords).
- **Data at rest:** Keycloak keeps password hashes and OTP secrets in its database. As far as known, Keycloak does
  not field-encrypt OTP secrets (still to verify on 26.8.2 by the build card). So ADR-0013 A1's "seed encrypted with
  a platform key" (AC-M6) is **not** met inside Keycloak; we rely on a dedicated encrypted DB instance with its own
  KMS key, no runtime access from our app, encrypted backups in KSA (residual R5). Passkeys later reduce this.
- **Backups / deletion (G6):** Keycloak's DB backups hold personal data too. Deleting a person deletes the Keycloak
  user; the ADR-0013 A1.8 option C deletion ledger also covers Keycloak user ids and is replayed after a Keycloak
  DB restore.
- **Break-glass does not depend on Keycloak** (AC-B1): the platform break-glass runbook (T-0099) can revoke
  sessions and disable users in our DB without Keycloak, and recovers Keycloak itself with its own admin CLI on the
  private host.
- **Local dev / CI:** a Keycloak container (same pinned version) in the local compose stack with a synthetic test
  realm; tests run against it. Never a shared or real realm.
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
| `users.mfa_enabled` | **Changed**: mirror of "OTP credential exists in Keycloak", written only by the event-feed door (D5); never lowers what Keycloak asks |
| `users.email`, `users.status` | **Stay ours**; written only as in D4.2 / D2.13 |
| A2.1 `tenants.mfa_required`; `sessions` new columns (`authenticated_at`, `mfa_verified`, idle fields) + Keycloak `sid`; `auth_security_events` (our callback/pre-tenant failures) | **Stay ours** |
| A2.1 `platform_data_keys` | **Superseded** (no platform identity secret left in our DB) |
| New global tables: OIDC login state (ADR-0016 D6.2 shape); event-feed high-water mark; back-channel `jti` replay cache | **Added** (need A1.1 allow-list rows; reduced T-0091) |
| Doors `auth_throttle_*`, `auth_ticket_*`, `auth_recovery_code_consume`, `auth_reset_*`, `auth_password_change`, `auth_mfa_*`, `platform_keys_wrapped`, `auth_find_user` (returns a password hash) | **Superseded** |
| Doors `auth_list_memberships`, `auth_resolve_session`, `auth_switch_session`, `auth_session_touch`, `auth_revoke_session`, `auth_revoke_user_sessions`, `auth_invite_lookup`, `auth_purge_expired`, `auth_security_event_record` | **Stay** (purge also sweeps login state and the `jti` cache) |
| `auth_create_session` | **Changed**: input = user found by (issuer, `sub`) + tenant + token hash + `authenticated_at` + `mfa_verified` (from the checked `acr`) + Keycloak `sid`; membership/tenant checks, MFA rule and clamping unchanged; refuses when remaining absolute time < 5 min (D2.8). No ticket |
| `auth_invite_accept_new` / `_existing` | **Changed**: one accept door keyed by (issuer, `sub`) + verified e-mail (D4.5 rule) = invite e-mail; creates the `users` row on first use (DB-generated id) |
| New doors | `auth_login_state_put/take`, `auth_find_user_by_subject`, `auth_revoke_sessions_by_kc_sid` (back-channel), `auth_backchannel_jti_use`, `auth_idp_event_apply` (event feed: revoke by (issuer, `sub`), set the `mfa_enabled` mirror, advance the high-water mark — nothing else) |
| **A2.4 rule 1** (no runtime write on global identity tables; e-mail change and global disable platform/break-glass only; memberships INSERT revoked) | **Stays**, column grants **changed**: `app_definer` gets UPDATE on `users` only for `mfa_enabled` (event-feed door) and the (issuer, `sub`) link (accept door, set once); **no** grant on `password_hash`/`password_changed_at`/`totp_*` (gone); never `email` or `status`; INSERT on `users` only for the accept door |
| MFA rule (now D5), Input rule, Refusals rule, A2.4 rules 2–5 | **Stay** |
| A2.5 tests | (g) (i) (l) (n) (o) (p) (q) (r) (s) (u-memberships) (w) **stay** ((w): the accept door still creates the `users` row); (h) applies to invites + login state; (m) becomes KC-6 (revocation in every tenant); (j) (k) (t) (v) move to Keycloak config tests (D8) |
| R1 / O1 (`app_auth` role) | **Stay**. R1 is now narrower (no password/MFA writes), but session creation is still a door; O1 still recommended before the first external tenant |

**ADR-0013 A1 (platform identity keys)**
| Item | Result |
|------|--------|
| A1.1–A1.4, A1.7 (keys `identity-enc`, `identity-mac`, `throttle-mac`, their KMS key, `LocalKek` guard, rotation, tests) | **Superseded** — nothing to protect in our DB. Revived by a new amendment if a global identity secret ever returns |
| `auth_security_events.account_mac` (A1.1 `throttle-mac`) | **Dropped**: our remaining events (callback / back-channel / invite-accept failures) are keyed by our `user_id` when known and by a source-IP prefix otherwise; no account-name MAC is kept, so no `throttle-mac` key is needed |
| A1.3 / A1.6 (`migrate platform-keys`, identity KMS key IaC) | **Retired**: claude-devops removes them if any part was built (card table) |
| A1.5 | Moot |
| **A1.8 G6 option C** (deletion ledger) | **Stays**, extended to Keycloak user ids (D6) |
| Points 1–6 (tenant DEKs, blind index, field encryption) | **Unchanged** |

**ADR-0016 (SSO design)**
| Item | Result |
|------|--------|
| D1.1 protocol rules, D6.2–D6.5 | **Re-targeted**: they now describe our app ↔ Keycloak. Keycloak ↔ customer IdP validation is Keycloak config (D4.4), checked by config tests |
| D1.2 consumer accounts rejected, D1.3 platform-owned app registrations, D1.4 minimal scopes, no customer secret | **Stay**, implemented as Keycloak IdP settings per Organization |
| D2 `sso_connection` (mode, JIT, verified domains, DNS checks, no tenant enumeration) | **Stays ours**; adds the Organization id + IdP alias; storage of IdP endpoints moves to Keycloak |
| D3.1 `membership_external_identity` | **Not built**: the link lives in Keycloak (global). Our side keeps, per membership, only "SSO-linked via connection X" state for D6.8 and tenant unlink (D4.7) |
| D3.2 link by issuer + subject | **Stays**, as Keycloak broker config (D4.4) |
| D3.3 tenant binding | **Stays** via our callback rule (D4.3) |
| D3 "unlink by tenant OWNER/HR_ADMIN" | **Changed**: tenant unlink ends that member's SSO access in the tenant only; the global Keycloak link is removed only by a platform action (D4.7, AC-U1) |
| D3.4 SSO never changes the global user | **Stays** (D4.2: callback never writes `users.email`; IdP sync never overwrites Keycloak e-mail) |
| **D3.5 verified e-mail per provider** | **Stays**, as D4.5: trust-e-mail off on every brokered IdP; brokered e-mail counts only by our `verified_domains` check |
| D4 JIT, D5 MFA (TOTP after SSO by default, Entra trust-IdP-MFA opt-in), D6.8 REQUIRED mode, D6.10 platform admins never SSO, D7, D8 prerequisites | **Stay**; D5 enforced through `acr` (D5 above); JIT accounts created only by our provisioning client (D4.4) |
| D6.1 discovery | **Stays ours** (D5 "SSO": `kc_idp_hint`) |
| D6.6 lookup door | **Superseded** by `auth_find_user_by_subject` (lookup by our Keycloak (issuer, `sub`)) |
| D6.9 "back-channel logout out of scope" | **Changed**: in scope between Keycloak and our app (D2.11); customer IdP single logout stays out of scope |
| D9 SSO-1 … SSO-12 | **Stay** as build criteria; SSO-3 splits into our-callback tests and Keycloak-broker config tests; **SSO-6** reads "MFA level checked through `acr`" instead of "pending-MFA ticket" (AC-M1 superseded); **SSO-10** reads "link stored in Keycloak, keyed by issuer + subject" instead of `membership_external_identity` |

**T-0040 §3 acceptance criteria**
| Group | Result |
|-------|--------|
| AC-L2, AC-L3, AC-L5, AC-P1, AC-M2, AC-M3, AC-R1–R3, AC-R5 | **Moved to Keycloak**: each becomes a config setting + a test against the pinned Keycloak in CI (D8) |
| AC-L1 | **Split**: Keycloak login/reset throttling = Keycloak + edge limiter; throttling of our callback and invite-accept endpoints **stays ours** (D2.5) |
| AC-L4 | **Split**: per-account lockout = Keycloak; per-source part = edge rate limit (R4); OWNER alert on a failed-login burst = ours via the event feed (D5) |
| AC-I4 | **Split**: invite half stays ours; reset half (Referrer-Policy, token in the action-link URL) = Keycloak/theme config, KC-7 |
| AC-M1 (pending-MFA ticket) | **Superseded** — the MFA step happens inside Keycloak; our API never sees a half-logged-in state |
| AC-M4 (MFA policy per tenant), AC-M5 (re-auth ≤ 5 min; factor change ends sessions) | **Stay ours**, enforced via `acr` + `auth_time` and the event feed (D2.12) |
| AC-M6 (seed under platform key) | **Not met** — residual R5 |
| AC-L6 (no password hash in DTO/log) | Trivially met (we hold none); log scan stays |
| AC-C4 (security headers) | **Stays ours** for API/web; for the Keycloak host = Keycloak/theme config (D6 "Theme"), KC-7 |
| AC-S1–S7, AC-T1–T3, AC-I1–I3, AC-I5, AC-I6, AC-U1/U2, AC-A1–A7, AC-K1–K6, AC-C1–C3, AC-X1, AC-R4, AC-R6 | **Stay ours** (AC-R4 and AC-S5 via back-channel logout + event feed, D2.11–D2.13) |
| AC-T4 (platform admin separate), AC-B1 (break-glass) | **Stay**, now via the separate platform realm; break-glass works without Keycloak (D6) |
| AC-SSO1 | **Stays** (D4.3, D4.4) |

### D8. Mandatory tests (for the build cards)
- **KC-1** Every D2.3 ID-token check has a negative test (wrong iss/aud/alg, expired, bad nonce, reused state,
  missing PKCE, unknown `kid`, unknown `acr` value); JWKS refresh is rate-limited.
- **KC-2** A login needing MFA for the target tenant is refused when `acr` is below LoA 2, even if Keycloak issued
  the token; the realm's `acr` string values equal the pinned mapping.
- **KC-2b** A user **with OTP configured** who logs in to a tenant that does **not** require MFA is asked for OTP by
  Keycloak, and our API requires `acr` ≥ LoA 2 for that user (mirror true); same with the mirror deliberately stale.
- **KC-3** Absolute timeout counts from `auth_time`: every authorize carries `max_age`; a callback whose `auth_time`
  is at/after the bound, or leaves < 5 min, creates **no** session and restarts with `prompt=login`; a silent
  Keycloak SSO reuse after our bound does not give a new session without re-authentication.
- **KC-4** Tenant binding: a login brokered by tenant B's IdP never opens tenant A, for a person who is a member of
  both (ADR-0016 SSO-2).
- **KC-5** First broker login with a matching e-mail does not link to an existing account without that account's
  login + OTP (AC-SSO1); a brokered login with no account and no invite creates **no** Keycloak account.
- **KC-5b** Verified e-mail: a brokered login whose IdP asserts `email_verified = true` for a domain **not** in the
  connection's `verified_domains` cannot accept an invite; trust-e-mail is off on every IdP (config test).
- **KC-6** Revocation in every tenant: (a) back-channel — a valid `logout_token` revokes sessions by `sid`; refused:
  unsigned, wrong `iss`/`aud`, `events` claim missing/wrong, `nonce` present, replayed `jti`, a request with a
  session cookie but no token; the endpoint is not reachable through the public route; (b) event feed — with the
  person's Keycloak session **already expired**, a password reset, OTP removal, admin disable and user delete each
  revoke our sessions in all tenants within the stated lag (≤ 2 min); (c) feed lag > 15 min blocks sensitive
  actions. Event type names pinned for the Keycloak version.
- **KC-7** Keycloak config tests against the pinned container: password policy, Argon2 params floor, OTP reuse off,
  conditional OTP for users with OTP, brute-force temporary lockout 5/15, reset link TTL ≤ 30 min, reset keeps OTP,
  factor removal needs re-auth, generic login/reset answers with a timing bound (AC-L2), self-registration off,
  self-service e-mail change off, username edit off, trust-e-mail off on every IdP, first-broker-login cannot create
  users, ROPC/implicit off, exact redirect URIs, impersonation off, security headers/CSP and Referrer-Policy on the
  Keycloak host (AC-C4, AC-I4), events expiry ≥ 7 days.
- **KC-8** Config drift: the applied realm config equals the versioned config (CI).
- **KC-9** No Keycloak token, code, verifier, state or nonce in our DB (except the hashed login-state row), logs
  or audit (AC-A7 / SSO-8 pattern scan).
- **KC-10** The provisioning client cannot read or set a credential and cannot reach the platform realm; the
  events-reader client can only read events; the login client has no service account.
- **KC-11** Tenant-realm tokens are rejected on `platform_*`; platform-realm sessions are rejected on tenant APIs.
- **KC-12** After our logout, the Keycloak session for that `sid` no longer exists and a new authorize from the same
  browser requires credentials; the browser is never sent to the end-session confirmation page.
- **KC-13** The login callback never changes `users.email` (token e-mail differs → mismatch event, row unchanged).

### D9. CONSTRAINTS §4 amendment (Owner accepts it together with this ADR; claude-orch applies it)
CONSTRAINTS §4 today says the browser-runner is "the ONLY non-Rust server component" and nothing else may add a
backend language or major dependency without Owner approval + ADR. Keycloak is a Java server that stores
credentials, so accepting ADR-0017 requires this exact change to `ai-workspace/CONSTRAINTS.md` §4.
**claude-security does not edit CONSTRAINTS.md**; claude-orch applies the text below after the Owner accepts.

In the locked-stack block, replace the browser-runner line pair and add one row after it:
```
Browser-runner: Playwright TypeScript sidecar (ADR-0011) — non-Rust server component #1;
                no business logic, no secret storage, no DB access
Identity (IdP): Keycloak (ADR-0017) — non-Rust server component #2 (Java). Apache-2.0, CNCF.
                Self-hosted by us in the Saudi region, own PostgreSQL instance, never SaaS.
                Version pinned (exact 26.x patch >= 26.8.2, image by digest); realm config as code.
                Authentication only: no business logic, no tenancy/roles/permissions (those stay in Rust).
                It stores credentials (password hashes, OTP secrets) — the only component allowed to.
                No custom Java code (no SPI extensions) without a new ADR.
```
In "NOT allowed without Owner approval + ADR", replace the exception line:
```
✗ Any other backend language or framework (Node/Express, NestJS, Django, Go...)
  (exceptions: browser-runner per ADR-0011, Keycloak per ADR-0017 — and only within their rows above)
```
Open point **O-K4** below.

### Residual risks (named, accepted unless the Owner says otherwise)
- **R1** (from A2) SQL as `app_user` can create sessions through the doors → O1 `app_auth` role before the first
  external tenant.
- **R2** Revocation lag: a lost back-channel logout is covered by the event feed; the remaining window is the feed
  lag (≤ 2 min normally; alert at 5 min; sensitive actions blocked at 15 min) or, if the feed is down longer, our
  idle/absolute timeout.
- **R3** The provisioning client can create accounts, send action e-mails and end sessions, and Keycloak may only
  let us scope it realm-wide → least privilege + fine-grained permissions where available, secret store, every call
  audited, and the event feed alerts on any admin event in the realm that our audit did not originate. This
  explicitly includes a user **enable and a disable** done directly in Keycloak (admin console or Admin API outside
  our doors): both raise the alert. A direct disable also revokes our sessions (D2.13); a direct enable changes
  nothing on our side (`users.status` still decides, AC-S5) and is reverted to match `users.status` by the worker.
- **R4** Per-account lockout can be triggered by anyone who knows the e-mail (DoS) → temporary lockout + edge rate
  limit per source.
- **R5** OTP secrets and password hashes sit in the Keycloak DB without application-level encryption → dedicated
  encrypted instance, own KMS key, no app access, encrypted KSA backups; passkeys later.
- **R6** Keycloak itself (CVE in a pinned release) → patch window, admin console off the internet, config review.
- **R7** Keycloak outage: no new logins in any tenant or the platform realm (existing sessions keep working) →
  ≥ 2 instances, Multi-AZ DB, health checks + alert, break-glass independent of Keycloak.
- **R8** Login theme surface: the custom Arabic/RTL theme runs on the page that takes passwords (XSS/CSP) → theme
  as code, strict CSP, no inline script, security review of every theme change.
- Exploit-level detail of the misconfiguration paths behind KC-2b … KC-6 and KC-12 is kept in the private companion
  repo (PRIVATE-REPO.md), not here.

*Note T-0245 (2026-12-21) — client kind per session.* Each of our sessions records which client it was opened
through (`sessions.client_kind`: `WEB` / `MOBILE_APP`, migration 0075). The server takes it at sign-in from the OIDC
client the ID token was checked against (`aud` / `azp`), through a configured client id → kind map; a client id with
no kind opens no session (fail closed). It is never read from a request header, query or body, a company switch keeps
it, and sessions from before 0075 are `WEB` (the kind with fewer rights). Handlers read it from the request's session
(`api::auth::SessionClient`). Until the Phase 5 app has its own OIDC client, only the web login client is mapped, so
no `MOBILE_APP` session can be created outside tests. Closes the T-0242 security findings F1 / F2 on the server side.

## Alternatives considered
- **Build identity ourselves (ADR-0002 A2 + ADR-0013 A1 as accepted)** — rejected by the Owner's direction: most
  security-critical code to own and maintain; Keycloak already does it.
- **Hosted identity SaaS (Auth0/Okta/Entra External ID/Cognito)** — rejected: licence/pricing can change on us,
  personal data outside our control and possibly outside KSA.
- **Other open-source IdPs** — not chosen (T-0101 research): **Zitadel** changed Apache-2.0 → **AGPL-3.0** on
  2025-04-02 (v3), exactly the risk the Owner wants to avoid; **Ory Kratos/Hydra** is company-owned open-core (an
  enterprise licence holds features and CVE-fix builds); **Authentik** is company-owned with an MIT core and a
  separately licensed enterprise directory. Keycloak is the only one that is both permissive and foundation-governed.
- **Custom event-listener SPI in Keycloak for revocation** — rejected for now: Java code of ours inside the IdP
  (D9 forbids it without an ADR); polling the events API gives a bounded lag without it.
- **SPA as a public OIDC client holding tokens** — rejected: tokens in the browser, and we would lose our
  `__Host-` cookie + CSRF model. BFF keeps the session ours.
- **Accept Keycloak access tokens as bearer tokens on `/v1`** — rejected for web: re-opens token theft by XSS and
  bypasses our tenant binding and per-request status checks (AC-S5).
- **Keep the ID token for `id_token_hint` logout** — rejected: one more token at rest; the Admin API session delete
  ends the Keycloak session without a confirmation page (D2.10).
- **Realm per tenant / groups per tenant** — see D3.

## Consequences
+ Passwords, MFA, lockout, reset, e-mail verification and SSO brokering come from a maintained, foundation-governed
  project; our riskiest code shrinks to an OIDC client + session issue + event feed.
+ Tenancy, roles, audit, sessions, CSRF and global user status stay ours, so ADR-0002 isolation and all tenant-side
  T-0040 criteria hold.
+ Fewer global tables and definer doors than A2; no platform key ring for identity.
− One more service to run, patch, back up and keep available (Keycloak + its DB) — claude-devops work, an on-call
  item, and a second non-Rust server (D9).
− The login, reset and MFA screens are Keycloak themes, not our React app (Arabic/RTL theme work for claude-web/ux).
− Realm-wide password and lockout policy for all tenants.
− AC-M6 not met (R5); per-(account, source) lockout only with an edge limiter (R4).
− Revocation from Keycloak has a bounded lag (R2) and depends on the event feed running.

## Cards (claude-orch applies after acceptance)
| Card | Change |
|------|--------|
| **T-0091** (identity tables) | **Superseded as written → reduced**: OIDC login-state table, event-feed high-water mark, `jti` cache, `users` (issuer, `sub`) link + drop `password_hash`, `mfa_enabled` as mirror, the D7 changed/new doors and column grants, A2.5 tests that stay. Nothing of A2 that D7 marks superseded |
| **T-0093** (identity crate) | **Reduced**: OIDC BFF client (code + PKCE, ID-token checks, `acr`/`auth_time`/`max_age`), session issue/switch/step-up, logout via Admin API, back-channel endpoint, event-feed worker job, invites + provisioning client, membership deactivate, CSRF/Origin. No password, TOTP, recovery, lockout or reset code |
| **T-0095** (web auth screens) | **Reduced**: login redirect, callback page (strip + POST), tenant select, signed-out page, links to Keycloak account pages; Keycloak login theme ar/en RTL (may be its own card) |
| **T-0092** (tenancy/audit crates) | Check only: audit event kinds gain the Keycloak-feed events and the OWNER failed-login alert; no identity logic |
| **T-0096** (admin screens) | **Changed**: no "reset MFA" or "set password" for tenant admins; user management = memberships/roles and "end SSO access in this tenant" only (D4.7) |
| **T-0097** (ADR-0016, done) | No rework; ADR-0016 partly superseded as in D7 |
| **T-0094** (access crate) | **Unchanged** |
| T-0099 (tenant lifecycle + platform admin) | **Changed**: platform-admin login via the `datropix-platform` realm; platform doors for global e-mail change, global disable/enable and global SSO unlink write our DB **and** Keycloak; break-glass works without Keycloak |
| T-0041 (isolation suite) | Adds KC-4 and KC-11 |
| `specs/platform-core.md` §5 + domain-model `users` fields | **Update card** (claude-orch): identity by Keycloak, `users` without password/TOTP fields, (issuer, `sub`), `mfa_enabled` mirror |
| **New** (claude-devops) | Keycloak in local compose + KSA IaC: own DB, ≥ 2 instances, admin host private, version pin ≥ 26.8.2 by digest, events shipping, backups; retire A1.3/A1.6 platform-key IaC/`migrate platform-keys` if any was built. (The research card is T-0101; claude-orch assigns this card's id — a branch name `task/T-0101-keycloak-local-spike` already exists, check it does not collide) |
| **New** (claude-security) | Realm baseline + config-as-code + KC-7/KC-8 config tests; verify the "still to verify" facts on 26.8.2 (OTP secret at rest, event type names, back-channel on reset, fine-grained admin permissions for the provisioning client) |

## Open points for the Owner
- **O-K1** Accept option B (one realm + Organizations) over realm-per-tenant. Recommended.
- **O-K2** Accept residuals R4, R5, R7, R8 (or ask for an edge limiter design / passkeys earlier).
- **O-K3** Login screens become Keycloak themes (Arabic/RTL theme needed before the first external tenant).
- **O-K4** Accept the CONSTRAINTS §4 amendment in D9 (Keycloak as the second non-Rust server component,
  self-hosted, pinned). ADR-0017 cannot be ACCEPTED without it.

## References
- ADR-0002 (A1.1, A1.3, A1.4, A2, A2.4) · ADR-0004 (KSA region) · ADR-0013 (A1, A1.8) · ADR-0016 (D3.1–D3.5, D6) ·
  T-0040 threat model §3–§5 (`reports/security/2026-12-08_1500_T-0040_threat-model-platform-core.md`) ·
  `specs/platform-core.md` §5 · CONSTRAINTS §4
- T-0101 build-vs-reuse research `reports/analysis/2026-12-12_build-vs-reuse.md` (Keycloak 26.8.2 licence,
  governance, features; sources [K1]–[K14], [C1], [Z1]–[Z3], [O1]–[O2], [A1] there)
- OpenID Connect Core 1.0 · OIDC RP-Initiated Logout 1.0 · OIDC Back-Channel Logout 1.0 · RFC 7636 (PKCE) ·
  RFC 9700 (OAuth 2.0 Security BCP) · IETF draft "OAuth 2.0 for Browser-Based Applications" (BFF pattern) ·
  Keycloak 26.8.2 server administration and hardening guides. Behaviour not covered by the research report is
  marked "to verify" and is checked against the pinned release by the new claude-security card.
