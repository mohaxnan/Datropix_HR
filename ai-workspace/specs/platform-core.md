# SPEC — Platform core (tenancy · identity · access · audit · secrets)

> Status: APPROVED v1.0 (Owner 2026-12-07) · Phase 2 · Depends on: Phase 1 foundation · Owner approval: pending

## 1. Goal
A secure multi-company base: every request knows WHO (user), WHERE (tenant) and WHAT they may do,
every sensitive change is recorded, and one company can never see another's data. The pilot company is
tenant #1; company #2 must need no code change.

## 2. Users & permissions
| Role (default, per tenant) | Can |
|----------------------------|-----|
| OWNER (company owner) | everything in the tenant incl. integrations, roles, settings |
| HR_ADMIN | all HR data and actions, no role/integration management |
| HR_OFFICER | daily HR work; payroll read-only |
| MANAGER | own team (scope TEAM): view, approve |
| EMPLOYEE | self (scope SELF) |
| PLATFORM_ADMIN (us) | tenant lifecycle only, via platform-admin; never reads tenant HR data by default |
Permissions are fine-grained codes (`module.resource.action`), grouped into roles; tenant may create
custom roles (Phase 2 late). v1 in use: Owner only, but all roles exist and are tested.

## 3. Entities
domain-model.md §1 (Tenant, LegalEntity, User, UserMembership, Role, Permission, TenantSetting,
FeatureFlag, IntegrationConnection, AuditEvent).

## 4. Screens (web)
Login · MFA setup/verify · Forgot/reset password · Company profile + legal entities · Users (invite,
deactivate) · Roles & permissions matrix · Settings (grouped, each with description and default) ·
Audit log viewer (filter by actor/entity/date) · My account (password, MFA, recovery codes, language) · **Privacy center** (PDPL): consent ledger, data map, retention rules and legal holds, data-subject requests (30-day clock), disclosure log, sub-processor list, incident record.

## 5. Workflows
- Invite user → email link (expires 48h) → set password → MFA → active.
- Login: email + password (argon2id) → MFA (TOTP) mandatory for OWNER/HR_ADMIN → session (httpOnly
  secure cookie, rotating, idle timeout 30 min, absolute 12 h — settings).
- Lockout after 5 failed attempts (15 min), audited. Password reset invalidates all sessions.
- MFA recovery: 10 one-time recovery codes shown once at setup (hashed). Because the Owner is the only v1 user, a documented break-glass procedure exists in the runbook.
- Web session cookie: `Secure; HttpOnly; SameSite=Lax`, same-site API domain, CSRF token on state-changing requests, Origin check. Mobile (Phase 5): short-lived access token plus a rotating refresh token in the device secure store.
- A session is bound to one tenant; switching company issues a new session (ADR-0002 A1.4).
- SSO (Microsoft/Google): designed now (UserMembership ↔ external identity), built when a customer needs it.

## 6. Rules
- Every API call: authenticated (except login/reset/health) → tenant context set in DB tx → permission
  checked in service layer. UI hiding is never security.
- Tenant context missing → zero rows (RLS fail-closed), and the request errors.
- Secrets: KMS envelope encryption; plaintext only in memory of the calling service; every read audited.

## 7. Settings per company
timezone, weekend days, work week, currency, default language, session timeouts, MFA policy,
password policy, Hijri/Gregorian display preference.

## 8. Side-by-side
Users/roles are native (not synced from Jisr). Employees link to users later (self-service, Phase 5).

## 9. Alerts / documents / reports
Security alerts to OWNER: new admin user, role change, failed-login burst, integration secret change.

## 10. Audit (must log)
login success/fail, MFA changes, user invite/deactivate, role/permission changes, setting changes,
secret create/read/revoke, legal entity changes.

## 11. Out of scope
SSO build, custom role builder UI (late Phase 2 if time), platform-admin console (Phase 7).

## 12. Acceptance criteria
- [ ] Isolation suite: tenant A cannot read/write tenant B via API AND via SQL as app role
- [ ] Permission matrix test: every role × every endpoint
- [ ] Missing tenant context = error + zero rows
- [ ] All §10 events audited with before/after
- [ ] MFA enforced for OWNER/HR_ADMIN; lockout works; reset kills sessions
- [ ] All screens ar/en, RTL, all states (loading/empty/error/denied)
- [ ] Privacy center: DSR export produces the subject's data from the data map; retention job deletes or anonymizes per rule and skips legal holds; audit PII shreddable (ADR-0013)
- [ ] Recovery codes work once each; CSRF test

## 13. Amendments 2026-12-11 (claude-orch, from T-0040 §4 gaps G3/G4/G5/G7; values from T-0040 §5)
- **G3 (§2, §5):** tenant admins (OWNER/HR_ADMIN) manage **memberships** only — invite, deactivate, roles. They never
  change the global password or MFA of a user; a user who also belongs to another tenant manages their own credentials.
- **G4 (§5, §7):** session timeout settings are bounded: idle 5–60 min, absolute 1–24 h (defaults stay 30 min / 12 h).
- **G5 (§2):** PLATFORM_ADMIN signs in through a separate platform-admin authentication with its own credentials and
  mandatory MFA (card T-0099); it is not a tenant role.
- **G7 (§5):** reset token TTL 30 min, single use; after a correct password the login is in a pending-MFA state
  (≤ 5 min, ≤ 5 TOTP attempts); sensitive actions (role change, MFA reset, secret change) need re-auth within 5 min;
  login, reset and invite answers never reveal whether an e-mail exists; login has a pre-session CSRF token + Origin
  check; tokens ≥ 256 bits, recovery codes ≥ 64 bits; argon2id m = 64 MiB, t = 3, p = 1; passwords at least 12 characters and at most 256 bytes (UTF-8; Arabic letters are 2 bytes).
- These are security clarifications inside the approved scope; the Owner reviews them with the Phase 2 sign-off (PROTOCOL §7).

## 14. Amendment 2026-12-11 — identity by Keycloak (ADR-0017, accepted 2026-12-10; card T-0105)
ADR-0017 is the source of truth. This section only points to it; where §4, §5, §12 or §13 differ, **ADR-0017**
applies, and nothing here weakens ADR-0017, ADR-0016 or T-0040.
- **§4 screens:** Login, MFA setup/verify, Forgot/reset password and the credential parts of My account (password,
  MFA, recovery codes) are the **Keycloak login/account theme** (Arabic/English, RTL, theme as code — T-0095).
  Our React app keeps: login redirect, callback, tenant select, signed-out page, My account (language, links to
  Keycloak account pages) and every admin screen.
- **§5 sessions (ADR-0017 D2):** our API is the only OIDC client of Keycloak (BFF, authorization code + PKCE,
  confidential client). After the callback our API issues **its own** session (`__Host-` cookie, CSRF token, Origin
  check, one tenant per session) as §5 says. **No Keycloak token (ID, access or refresh) is stored anywhere** — not in
  the browser, not in our DB. Absolute timeout counts from `auth_time`; `max_age` is always sent. Logout ends our
  session and the Keycloak session (Admin API, D2.10).
- **Revocation (ADR-0017 D2.11–D2.13):** back-channel logout is the fast path; the **event feed** is the guarantee
  and revokes our sessions in all tenants for **every** event listed in D2.12 (≤ 2 min lag). If the feed is more than
  5 min behind an alert fires; more than **15 min** behind, the API refuses sensitive actions until it catches up.
  `users.status` stays ours and is the only status the API checks (D2.13).
- **Invite (ADR-0017 D4.5):** inviting creates only the invitation (`user_invites`, ours). The `users` row (first
  use) and the **membership are created only at acceptance**, by our accept door, when the e-mail is **verified by
  the D4.5 rule** — non-brokered login with a Keycloak-verified mailbox, **or** brokered login whose domain is in that
  tenant connection's `verified_domains` (an IdP-asserted `email_verified` is never trusted) — and equals the invite
  e-mail.
  - *New person:* the provisioning client creates the account with the required actions **verify e-mail, set
    password and configure OTP — always** — and e-mails the action link to the invited address; acceptance needs a
    callback from **that same account** (same issuer and `sub`).
  - *Existing person:* signs in with their own login and the MFA level the inviting tenant requires; no credential
    is set or changed (AC-I3).
  - Answers to the inviter are the same for new and existing e-mails. The 48 h expiry stays.
- **MFA rule (ADR-0017 D5, ADR-0002 A2.3):** MFA is required when **the user has MFA, or** the tenant requires it,
  **or** the user holds a privileged role (OWNER/HR_ADMIN) in that tenant. The API requests the level with
  `acr_values` and **verifies the returned `acr`**; a session needing MFA is never issued without it. A user who
  enrolled OTP is always asked for it.
- **Password, lockout, reset, TOTP, recovery codes:** Keycloak realm settings — **full list in ADR-0017 D5**
  (card T-0104), including: password ≥ 12 characters and ≤ 256 bytes, blacklist, not equal to e-mail/username;
  Argon2 at or above the OWASP floor (**replaces §13's argon2id m = 64 MiB**); temporary lockout 5 failures / 15 min
  plus a per-source rate limit at the ingress; reset action token ≤ 30 min, reset revokes sessions and never removes
  OTP; reusable OTP code off. Where Keycloak cannot express a §13 G7 value, ADR-0017's compensating controls apply;
  **any gap outside residuals R1–R8 goes to the Owner** — a card does not accept new risk.
- **Identity link (ADR-0017 D4, ADR-0016):** a person is linked by (issuer, subject) only — **never by e-mail**.
- **Platform admin (G5):** separate `datropix-platform` realm (T-0099).
- **§12 acceptance:** "lockout works; reset kills sessions; recovery codes work once each" are proven by the KC-*
  config/integration tests (T-0104, T-0093).
