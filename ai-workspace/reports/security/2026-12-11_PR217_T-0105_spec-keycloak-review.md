# Security review — PR #217 (T-0105: spec §14 + domain-model User row, identity by Keycloak)

- Reviewer: claude-security — Date: 2026-12-11
- Head reviewed: `b46b1e415016ed5fb5f4e7b7730236cb6d755335` (ci-gate green; docs only)
- Baseline: ADR-0017 (ACCEPTED 2026-12-10) D1–D7, T-0040 acceptance criteria, ADR-0016 rules ADR-0017 keeps.
- Question asked: does the text say exactly what ADR-0017 decided — no new decision, no rule weaker than ADR-0017 / T-0040?

## Verdict: CHANGES REQUESTED

Most of §14 is right (BFF confidential client + PKCE, our own `__Host-` session + CSRF + Origin, one tenant per
session, `auth_time` absolute bound + `max_age` always sent, logout through the Admin API, back-channel + event feed,
`datropix-platform` realm, Keycloak theme screens, (issuer, subject) link, no password/TOTP fields). Six places
state a weaker or different rule than ADR-0017. Because §14 says "this section wins" over §4/§5/§12/§13, a
weaker line here would override the stricter older text for builders, so each must be fixed.

## Required

| # | Where | PR text | ADR-0017 | Fix |
|---|-------|---------|----------|-----|
| R1 | §14 Invite | "we create the membership and the Keycloak account" | D4.5: the membership and the `users` row are created by our accept door **only after** a callback whose (issuer, `sub`) is that account and whose **verified** e-mail equals the invite e-mail; new account gets required actions verify e-mail + set password + **configure OTP**; existing person signs in with their own login + required MFA, no credential set; brokered login counts as verified only by `verified_domains`; inviter answers identical | Say membership is created on accept, not at invite; name the verified-e-mail rule (D4.5) and the OTP required action; existing-person path |
| R2 | §14 MFA | "OWNER/HR_ADMIN mandatory … requires `acr` for MFA on those roles" | D5 / ADR-0002 A2.3: MFA rule = user has MFA (**`mfa_enabled` mirror**) **or** tenant `mfa_required` **or** privileged role; the API requests the level via `acr_values` and verifies the returned `acr`; never issue an MFA-needing session without it | State the full three-part rule + "verify returned `acr`" |
| R3 | domain-model User | "never by e-mail alone (ADR-0016)" | D4.1: linked by (realm issuer, `sub`), "**Never by e-mail**" | Drop "alone"; cite ADR-0017 D4.1 |
| R4 | §14 §5 | "no Keycloak token is stored in the browser" | D2.2: browser never receives a Keycloak token **and** we store **no access, refresh or ID token** anywhere (claims kept, tokens discarded) | Say both |
| R5 | §14 Password/lockout | "§13 G7 items Keycloak cannot express are listed in T-0104 as accepted residuals" | D5 decides the compensating controls: per-source rate limit on Keycloak login/reset at ingress (AC-L4; only the per-account lockout DoS is residual R4), lockout-burst → tenant OWNER alert via the event feed, AC-L2 enumeration test against pinned Keycloak, Argon2 ≥ OWASP floor (KC-7), reset token ≤ 30 min, reset never removes OTP, password ≤ 256 bytes + blacklist + not e-mail/username. Residuals are R1–R8 accepted by the Owner with the ADR | A card cannot accept new residuals. Replace with: gaps are handled as ADR-0017 D5 says; anything beyond residuals R1–R8 needs the Owner. Add ≤ 256 bytes, blacklist, ≤ 30 min, reset keeps OTP |
| R6 | §14 §5 revocation | "after a password change, MFA removal or disable in Keycloak" | D2.12 list: password update/reset; OTP or other credential **added**, updated or removed; user disabled **or deleted**; account-console logout; federated link added/removed. Feed > 15 min behind → sensitive actions refused (fail closed) | Write "including" + point to the full D2.12 list; add the 15-min fail-closed rule |

## Suggested (non-blocking)
- S1 domain-model User: `email` written once by the accept door, then only by the T-0099 platform door; login never
  writes it; self-service e-mail change off (D4.2). This is the account-takeover guard; worth one clause in the row.
- S2 domain-model User: "mfa_enabled read-only here" → "written only by the event-feed door" (D7 table).
- S3 domain-model User: "Keycloak enable/disable alone grants nothing" — a direct Keycloak disable still revokes our
  sessions + alerts (D2.13); only enable grants nothing. Say it that way.
- S4 §14 §4: My account in Keycloak cannot edit e-mail (D4.2); removing a factor needs fresh re-auth (D5).

## Not checked / limits
- Docs-only PR; nothing to run. Did not re-review ADR-0017 itself. T-0104 files (another security session) not touched.
