# Threat model — platform core: auth, sessions, secrets, audit (T-0040)

| Field | Value |
|-------|-------|
| Author | claude-security |
| Date | 2026-12-08 |
| Target | `specs/platform-core.md` v1.0 (§2, §5, §6, §9, §10, §12) · ADR-0002 + A1 · ADR-0013 · `architecture/domain-model.md` §1 · `knowledge/pdpl-checklist.md` |
| Method | STRIDE per component and per trust boundary; each threat → required control → testable AC |
| Status | Design-level. No Phase 2 code exists yet. Nothing here describes a weakness in code that is merged today. |
| Reviewer | claude-qa |

**Goal (one line):** list what can go wrong in the Phase 2 auth/session/secrets/audit design, and turn every
control into an acceptance criterion that the Phase 2 cards must carry, before any of that code is written.

Public-safe note: two items from the T-0009 review are referenced by ID only (I1, I3 — both accepted-by-design notes
whose substance is already public in ADR-0002 A1.3/A1.7). No open finding is described here.

---

## 1. System as modelled

### 1.1 Assets (what an attacker wants)
| ID | Asset | Why it matters |
|----|-------|----------------|
| A1 | Tenant HR data (employees, salaries, IDs, IBANs) | PDPL personal + financial data; cross-tenant leak = reportable breach (72 h) |
| A2 | User credentials: password hash, TOTP seed, recovery codes | Account takeover of OWNER/HR_ADMIN = full tenant |
| A3 | Session tokens (web cookie; later mobile refresh tokens) | Bearer access to one tenant |
| A4 | Invite and reset tokens | One-click account creation / takeover |
| A5 | Tenant DEKs, blind-index keys, KMS key | Decrypt every `enc` field of a tenant; brute-force `bidx` values |
| A6 | Connector secrets in `secrets` | Access to the customer's external systems (a leak is itself a breach, PDPL checklist §8) |
| A7 | Audit log integrity + its PII | Repudiation; PDPL accountability; shred obligations |
| A8 | Customer list (tenant names) | Commercially sensitive |

### 1.2 Actors
External anonymous attacker · phishing victim · malicious **tenant admin** (OWNER/HR_ADMIN of tenant B attacking
tenant A or a shared global user) · malicious low-privilege member (EMPLOYEE/MANAGER) · stolen laptop / XSS in
our own web app · insider with DB or cloud console access · compromised email inbox of a user · PLATFORM_ADMIN.

### 1.3 Trust boundaries (data flow, text form)
```
Browser ──TB1 (TLS, cookie+CSRF+Origin)──▶ API (Axum) ──TB2 (app_user, tx + app.tenant_id)──▶ Postgres (RLS)
                                             │                         └─TB3 definer functions (cross-tenant doors)
                                             ├──TB4──▶ KMS (unwrap DEK)      └─ global tables: users, sessions, tenants
                                             ├──TB5──▶ e-mail provider (invite/reset/alert links)
                                             └──TB6──▶ worker (app_worker, jobs_claim → per-tenant tx)
```
Key fact that drives many threats: **`users` is global** (one identity, many tenants, A1.1), while roles, settings
and the MFA *policy* are **per tenant**. Every credential operation therefore crosses a tenant boundary.

### 1.4 Assumptions (if one is false, re-run this model)
- TLS everywhere; API and web on the same site (spec §5); HSTS on the apex domain.
- Runtime DB roles follow A1.2 (verified in T-0009 review).
- Email is the only out-of-band channel in v1 (no SMS).
- v1 has a single human user (the Owner); the design must still hold for N tenants × M users (rule 30).

---

## 2. Threats by component

Severity = likelihood × impact for a multi-tenant SaaS holding PDPL data: **H** must be closed before Phase 2
merges; **M** before the first external tenant; **L** hardening. "Spec" = already covered by the approved spec;
"Gap" = needs a spec/ADR change (listed again in §4, filed as an issue to claude-orch).

### 2.1 Login (email + password, argon2id)
| ID | STRIDE | Threat | Sev | Control (→ AC) | Spec / Gap |
|----|--------|--------|-----|----------------|-----------|
| TM-01 | S | Credential stuffing / password spraying across many accounts from many IPs | H | Per-account **and** per-IP/subnet throttling with progressive delay; breached-password check on set/reset; MFA for admins → AC-L1, AC-L4, AC-P1 | Partly spec (lockout); throttling store is a Gap (G1) |
| TM-02 | I | Account enumeration via different message, status code or **timing** (no hash computed for unknown email) | M | Identical response + status; verify against a fixed dummy argon2id hash when the user does not exist → AC-L2 | Gap (spec silent) |
| TM-03 | D | Argon2id is memory-hard on purpose: parallel login floods exhaust RAM/CPU | M | Bounded concurrency for hashing (semaphore, queue limit → 429/503), max password length (e.g. 256 bytes), throttling before hashing → AC-L3 | Gap |
| TM-04 | I | Weak or stale hash parameters; hash leaks via the definer lookup path (private I1) | M | Parameters ≥ OWASP baseline (m ≥ 19 MiB, t ≥ 2, p = 1; project default m = 64 MiB, t = 3, p = 1, tuned to ≤ 500 ms on prod CPU); PHC string; rehash on login when params rise; the hash never leaves the identity crate (no API/DTO/log carries it) → AC-L5, AC-L6 | Spec says argon2id; params Gap |
| TM-05 | T | Login CSRF (attacker logs victim into attacker's account) | L | Origin check also on login; pre-session CSRF token → AC-C3 | Gap (CSRF named only for "state-changing") |
| TM-06 | R | Failed logins for unknown emails have no tenant → nowhere to audit them under RLS | M | Pre-tenant security-event store (global) with minimal fields; tenant-level audit once the user/tenant is known → AC-A6 | Gap (G1: new global table needs ADR) |

### 2.2 MFA (TOTP) and recovery codes
| ID | STRIDE | Threat | Sev | Control (→ AC) | Spec / Gap |
|----|--------|--------|-----|----------------|-----------|
| TM-07 | S/E | "Password OK" state treated as a full session → MFA skipped by calling APIs directly | H | Two-step state: after password, only a short-lived (≤ 5 min) **pending-MFA** ticket that can call nothing but MFA verify/recovery; the real session is created only after MFA → AC-M1 | Gap (spec lists the steps, not the state) |
| TM-08 | S | TOTP brute force (10^6 space) or replay of an observed code | H | Attempt limit per pending ticket (e.g. 5) + per-account throttle; ±1 step window; remember last accepted time-step and reject reuse → AC-M2 | Gap |
| TM-09 | I | TOTP seed stored readable; DB/backup reader can mint codes | H | Seed encrypted (AES-256-GCM). `users` is global so there is **no tenant DEK** for it → needs a platform-level key | Gap (G2: ADR-0013 covers tenant DEKs only) |
| TM-10 | S | Recovery codes low-entropy, reusable, or used twice in a race | M | 10 codes, ≥ 64 bits each, stored as keyed hash, consumed with a single conditional update (used_at IS NULL) so two parallel uses cannot both pass; shown once; regenerating revokes the old set → AC-M3 | Spec: hashed, once each; entropy/race Gap |
| TM-11 | E | Tenant MFA policy is per tenant, identity is global: tenant B's weaker policy weakens tenant A, or a session for A is issued under B's policy | H | Policy evaluated **at session creation for the tenant being entered**; a user who needs MFA for any tenant they enter must enroll before that session exists; OWNER/HR_ADMIN MFA cannot be switched off by a setting → AC-M4 | Gap |
| TM-12 | S/R | MFA disabled/reset by someone with a stolen session, silently | H | Disable/reset/regenerate needs fresh re-authentication (password + current factor, ≤ 5 min), revokes other sessions, is audited and alerts the user by email → AC-M5 | Spec audits "MFA changes"; re-auth Gap |
| TM-13 | S | Break-glass recovery weaker than MFA (e.g. "email me a reset that also clears MFA") | H | Password reset never clears MFA. Break-glass = documented, platform-admin-assisted, identity-verified, time-delayed, notified, audited; never self-service → AC-R5, AC-B1 | Spec: runbook exists; content Gap |

### 2.3 Lockout and throttling
| ID | STRIDE | Threat | Sev | Control (→ AC) | Spec / Gap |
|----|--------|--------|-----|----------------|-----------|
| TM-14 | D | Spec lockout (5 fails → 15 min) lets anyone who knows the Owner's email lock the only v1 user out, repeatedly | M | Keep the lockout, but count failures per (account, source) with a softer global per-account ceiling + progressive delay; a locked account can still complete password reset and break-glass; burst → OWNER alert (spec §9) → AC-L4 | Spec has lockout; DoS-safe shape Gap |
| TM-15 | D | Throttle state lives where? No Redis (ADR-0010); `users` is global, IPs are not users | M | Postgres-backed counters in a global table, or in-process limiter per instance + DB for the account counter. Needs a decision | Gap (G1) |
| TM-16 | S | Throttles missing on side doors: MFA verify, recovery code, reset request, invite accept, re-auth | M | Same limiter on every credential-checking endpoint; one test per endpoint → AC-L1 | Gap |

### 2.4 Session cookie, CSRF, Origin
| ID | STRIDE | Threat | Sev | Control (→ AC) | Spec / Gap |
|----|--------|--------|-----|----------------|-----------|
| TM-17 | S | Session fixation / token reuse after privilege change | H | New random token (≥ 256 bits, CSPRNG) on login, after MFA, on tenant switch, on re-auth; old one revoked → AC-S1 | Spec: "rotating"; triggers Gap |
| TM-18 | I | Token theft from DB/backups | H | Store only SHA-256 of the token (A1.1); token never logged; `Cache-Control: no-store` on auth responses → AC-S2 | Spec (A1.1) |
| TM-19 | S | Cookie scope too wide (subdomain takeover, sibling app sets/reads cookie) | M | `__Host-` prefix: `Secure; HttpOnly; SameSite=Lax; Path=/`, **no Domain** → AC-S3 | Spec has flags; prefix Gap |
| TM-20 | T | CSRF on state-changing endpoints (Lax still sends on top-level GET; method-override tricks) | H | GET/HEAD never change state; CSRF token bound to the session on every non-safe method; Origin (fallback Referer) must equal our origin, missing both → reject; no method override; no CORS with credentials → AC-C1, AC-C2 | Spec (token + Origin); details Gap |
| TM-21 | I/E | XSS in our own SPA reads CSRF token and drives the API as the user | H | Strict CSP (no inline script, no `unsafe-eval`), `frame-ancestors 'none'`, Trusted Types where possible, React escaping, no `dangerouslySetInnerHTML` without sanitizer → AC-C4 | Gap (web hardening not in spec) |
| TM-22 | E | Session survives what should kill it: password reset (spec), membership deactivated, role removed, tenant suspended, user disabled | H | Every request re-checks via the session resolver: session not expired (idle 30 min + absolute 12 h), user active, membership active, tenant active; permissions read per request, not cached in the token → AC-S4, AC-S5 | Spec: reset only; rest Gap |
| TM-23 | E | Tenant admin sets session timeouts to absurd values ("settings") | M | Platform bounds: idle ∈ [5, 60] min, absolute ∈ [1, 24] h (defaults 30 min / 12 h); out-of-range rejected → AC-S6 | Gap (G4) |
| TM-24 | R/I | User cannot see or kill other sessions after a device is lost | L | "My account": list own sessions (created, last seen, coarse UA), revoke one/all → AC-S7 | Gap |

### 2.5 Tenant-bound sessions (ADR-0002 A1.4)
| ID | STRIDE | Threat | Sev | Control (→ AC) | Spec / Gap |
|----|--------|--------|-----|----------------|-----------|
| TM-25 | E | Session created for a tenant the user is not (or no longer) a member of; tenant chosen by request input | H | Session creation path takes the tenant **from an active membership row** (private I3), never from header/body; tenant-select step only offers the caller's own memberships → AC-T1 | A1.4 spec; creation path Gap (I3) |
| TM-26 | E | Tenant switch keeps the old tenant reachable (two tenants, one cookie) | M | Switch = revoke old session + issue new one; cookie replaced → AC-T2 | A1.4 says "new session"; revoke Gap |
| TM-27 | I | Tenant-select list leaks other tenants' names/IDs | M | Membership listing only for the authenticated user's own id inside the login flow → AC-T3 | Gap |
| TM-28 | E | PLATFORM_ADMIN uses a tenant session, or a tenant session reaches `platform_*` | H | Platform-admin is a separate principal type: separate login + mandatory MFA, its session has no tenant, it can call only `platform_*` endpoints, and tenant endpoints reject it (and vice versa) → AC-T4 | Gap (G5) |
| TM-29 | E | **Cross-tenant account takeover through the global identity**: OWNER of tenant B "resets password", "resets MFA", changes the email of, or deactivates a user who is also a member of tenant A | H | Tenant admins manage **memberships only**. Credential and identity fields (password, MFA, email, global status) change only by the user (with re-auth) or by platform break-glass. "Deactivate" = membership status in that tenant → AC-U1 | Gap (G3) — highest-impact design gap found |

### 2.6 Invite flow
| ID | STRIDE | Threat | Sev | Control (→ AC) | Spec / Gap |
|----|--------|--------|-----|----------------|-----------|
| TM-30 | E | Inviter grants a role higher than their own (HR_OFFICER invites an OWNER) | H | Inviter needs `users.invite` and may only assign roles ⊆ own grants; OWNER role only by OWNER → AC-I1 | Gap |
| TM-31 | S | Invite token guessable, reusable, readable from DB, or valid after revoke | H | ≥ 256-bit token, hash at rest, single use, 48 h (spec), bound to (tenant, email, role); revoke on cancel/resend; resend invalidates the previous token → AC-I2 | Spec: 48 h; rest Gap |
| TM-32 | E/S | Invite to an email that already has a global account: accepting sets a **new password** for that account (takeover) or attaches the membership without the owner's consent | H | Existing account: accepting requires logging in as that account (password + MFA); the invite never sets/changes credentials of an existing identity; the inviter is never told whether the email exists → AC-I3 | Gap |
| TM-33 | I | Invite link leaks via Referer/analytics/logs | M | Token in URL fragment or exchanged on first load then removed from the URL; `Referrer-Policy: no-referrer` on auth pages; tokens redacted in access logs → AC-I4 | Gap |
| TM-34 | S | Host-header poisoning makes the email link point at an attacker domain | M | Links built from configured base URL only, never from the request `Host` → AC-I5 (also reset) | Gap |
| TM-35 | T | Invite lookup is pre-auth and the invite row is tenant-owned → needs a cross-tenant read | M | A new narrow definer function (`auth_accept_invite`-style), listed in SYSTEM_FUNCTIONS.md, returning minimal columns, with its own A1.6(e) test → AC-I6 | Gap (G1: new door per A1.3) |

### 2.7 Password reset
| ID | STRIDE | Threat | Sev | Control (→ AC) | Spec / Gap |
|----|--------|--------|-----|----------------|-----------|
| TM-36 | S | Reset token guessable / long-lived / reusable | H | ≥ 256-bit, hash at rest, single use, TTL 30 min (default chosen here; spec silent), newest request invalidates older tokens → AC-R1 | Gap (TTL) |
| TM-37 | I | Reset request reveals whether an email exists | M | Same response + similar latency for known/unknown email; mail only to the address on record → AC-R2 | Gap |
| TM-38 | S | Reset = MFA bypass | H | Completing a reset does **not** log the user in and does **not** clear MFA; next login still needs MFA → AC-R3 | Gap |
| TM-39 | E | Old sessions survive reset | H | Reset and password change revoke **all** sessions of the user in **every** tenant (identity is global) and all outstanding reset tokens → AC-R4 | Spec ("kills sessions"); "every tenant" Gap |
| TM-40 | D/S | Mail bombing a victim / using our domain for phishing | L | Per-email and per-IP throttle on reset requests; SPF, DKIM, DMARC (p=reject) on the sending domain → AC-R6 | Gap (devops) |

### 2.8 Secrets and KMS envelope (ADR-0013)
| ID | STRIDE | Threat | Sev | Control (→ AC) | Spec / Gap |
|----|--------|--------|-----|----------------|-----------|
| TM-41 | T/I | Ciphertext cut-and-paste: copying an `enc` value from row X / tenant A into row Y / tenant B decrypts fine | H | AES-GCM **AAD** = tenant_id + table + column + row id (+ key version); decrypt fails on any mismatch → AC-K1 | Gap (ADR-0013 silent on AAD) |
| TM-42 | I | Nonce reuse under one DEK breaks GCM | H | 96-bit random nonce per encryption from the OS CSPRNG; ciphertext format carries key id/version + nonce; DEK rotation before 2^32 encryptions per key (count tracked) → AC-K2 | Gap |
| TM-43 | I | Blind index brute force: national IDs are ~10 digits, so anyone holding the bidx key can test all values; one key for DEK + bidx widens blast radius | M | Separate per-tenant bidx key (KMS-wrapped or HKDF with distinct label from a KMS-protected root, never the DEK itself); bidx/last-4 never exposed via API to roles without reveal permission → AC-K3 | Partly ADR-0013 |
| TM-44 | E | KMS key usable by more than the runtime, or without tenant context | M | KMS key policy: decrypt only by the runtime principal; encryption context includes tenant_id; KMS/CloudTrail logs retained in KSA → AC-K4 | Gap (devops) |
| TM-45 | I | Plaintext DEKs/secrets leak via logs, panics, `Debug`, core dumps, or long-lived caches | H | Secret types with redacted `Debug`/`Display` and zeroize-on-drop; DEK cache with short TTL; core dumps off in prod; test that formatting a secret prints a placeholder → AC-K5 | Spec: "plaintext only in memory"; mechanics Gap |
| TM-46 | R | Secret reads unaudited (spec requires) or audit volume makes people turn it off | M | Every `secrets.get` writes an audit event (who, which secret ref, purpose/job id), never the value → AC-K6 | Spec |
| TM-47 | I | Global identity secrets (TOTP seeds, recovery-code key) have no key in ADR-0013 | H | Platform-level DEK (KMS-wrapped) for global identity secrets; same AAD/nonce rules → AC-M6 | Gap (G2) |

### 2.9 Audit log and shredding
| ID | STRIDE | Threat | Sev | Control (→ AC) | Spec / Gap |
|----|--------|--------|-----|----------------|-----------|
| TM-48 | T/R | Audit rows edited/deleted by the app role or an insider | H | `app_user`/`app_worker`: INSERT only (no UPDATE/DELETE/TRUNCATE); RLS like any tenant table; optional per-tenant hash chain (prev_hash) so gaps are detectable → AC-A1, AC-A5 | Spec "append-only"; enforcement Gap |
| TM-49 | R | Mutation committed without its audit row (written later, outside the tx) | H | Audit insert in the **same transaction** as the change (system-overview step 4); test: forced audit failure rolls back the change → AC-A2 | Spec |
| TM-50 | I | Audit stores secrets or credentials (passwords, tokens, TOTP codes, recovery codes, connector secrets) in before/after | H | Deny-list of credential fields → logged as `"changed"` only; PII-class values only encrypted (ADR-0013) → AC-A3 | Partly spec |
| TM-51 | I/T | Shredding: "shred the field or key" — per-tenant DEK can only shred a **whole tenant**; per-subject PDPL deletion needs overwriting audit fields, which conflicts with append-only, and does not reach backups | M | One narrow definer path that nulls `before/after` of named audit rows (skeleton kept), itself audited, callable only by the DSR/retention job; decide per-subject keys **or** a documented backup-expiry window for subject deletion (PDPL checklist row "Destruction … includes backups", Q7) → AC-A4 | Gap (G6) |
| TM-52 | I | Logs (not audit) carry emails, IPs, tokens | M | Structured logs with user_id/tenant_id/request_id only; tokens and emails redacted; test scans log output of the auth suite for e-mail/token patterns → AC-A7 | Spec (system-overview logs rule) |

---

## 3. Acceptance criteria to add to the Phase 2 cards

Phase 2 cards do not exist yet (claude-orch creates them when Phase 1 gates pass). Each AC is mapped to the
Phase 2 deliverable it belongs to (`phases/PHASE2_PLATFORM_CORE.md`). Every AC is a test or a checkable
artefact. "Needs G#" = blocked on the spec/ADR gap in §4.

### D2.3 Users — login, sessions (identity crate)
- [ ] **AC-L1** Throttling on login, MFA verify, recovery code, reset request, invite accept and re-auth: per account and per source; test per endpoint shows the N+1th attempt is delayed/rejected. *(needs G1)*
- [ ] **AC-L2** Unknown email vs wrong password: identical status, body and headers; latency difference below a set bound in a test (dummy hash path).
- [ ] **AC-L3** Hashing concurrency is bounded; flood test returns 429/503 without memory growth beyond the bound; password > 256 bytes rejected before hashing.
- [ ] **AC-L4** Lockout per spec (5/15 min) is per (account, source) with a per-account ceiling; a locked account can still finish password reset; a failed-login burst raises the OWNER alert.
- [ ] **AC-L5** Argon2id parameters ≥ m=19 MiB, t=2, p=1 (project default m=64 MiB, t=3, p=1); PHC string stored; login with old params rehashes; params in config with a test of the floor.
- [ ] **AC-L6** No API response, DTO, log line or error ever contains a password hash (test: serialize every identity DTO; grep auth-suite logs).
- [ ] **AC-P1** Password policy: min 12 chars, max 256 bytes, checked against an offline breached/common-password list (no third-party call); unit tests.
- [ ] **AC-S1** New session token on login, after MFA, on tenant switch and on re-auth; old token rejected afterwards (test).
- [ ] **AC-S2** Token ≥ 256 bits from CSPRNG; only SHA-256 stored; DB dump of `sessions` cannot be replayed (test: stored value ≠ cookie value); auth responses `Cache-Control: no-store`.
- [ ] **AC-S3** Cookie is `__Host-…; Secure; HttpOnly; SameSite=Lax; Path=/` with no `Domain` (header assertion test).
- [ ] **AC-S4** Idle 30 min and absolute 12 h enforced server-side (clock-injected tests for both edges).
- [ ] **AC-S5** Session rejected on next request after: user disabled, membership deactivated, tenant suspended, role removed (permission re-read per request). One test each.
- [ ] **AC-S6** Session-timeout settings bounded (idle 5–60 min, absolute 1–24 h); out-of-range rejected. *(needs G4)*
- [ ] **AC-S7** User can list and revoke own sessions; "log out everywhere" revokes all tenants.
- [ ] **AC-T1** Session creation takes the tenant from an active membership of the authenticated user (closes private I3); a request carrying another tenant id in header/body/query is ignored (test).
- [ ] **AC-T2** Switch company revokes the old session and issues a new one; old cookie rejected.
- [ ] **AC-T3** Tenant-select shows only the caller's memberships; no endpoint lists memberships of another user id.

### D2.3 Users — MFA and recovery
- [ ] **AC-M1** After a correct password the client holds only a pending-MFA ticket (≤ 5 min, single use) accepted by MFA/recovery endpoints only; every other endpoint returns 401 with it (test over the whole route table).
- [ ] **AC-M2** TOTP: ±1 step, max 5 attempts per ticket, replay of the last accepted step rejected (test with fixed clock).
- [ ] **AC-M3** Recovery codes: 10 codes ≥ 64 bits, keyed hash at rest, shown once, each works once; two concurrent uses of the same code → exactly one succeeds (concurrency test); regenerate revokes the old set.
- [ ] **AC-M4** MFA policy evaluated for the tenant being entered at session creation; OWNER/HR_ADMIN require MFA regardless of settings; a user without MFA cannot get a session in a tenant that requires it.
- [ ] **AC-M5** Disable/reset MFA and regenerate codes require re-auth (≤ 5 min), revoke other sessions, are audited and e-mail the user.
- [ ] **AC-M6** TOTP seed encrypted with the platform identity key (AES-256-GCM, AAD = user id + field); DB value is not the seed (test). *(needs G2)*

### D2.3 Users — invite
- [ ] **AC-I1** Role escalation matrix: an inviter can assign only roles within own grants; OWNER only by OWNER (role × role test).
- [ ] **AC-I2** Invite token ≥ 256 bits, hashed at rest, single use, 48 h, bound to (tenant, email, role); cancel/resend invalidates older tokens.
- [ ] **AC-I3** Invite to an existing account: acceptance requires that account's login + MFA; no credential is set or changed; inviter-visible responses are identical for new vs existing email.
- [ ] **AC-I4** `Referrer-Policy: no-referrer` on invite/reset pages; token removed from URL after load; access logs redact token query params.
- [ ] **AC-I5** E-mail links are built from the configured base URL; a forged `Host` header does not change them (test).
- [ ] **AC-I6** Invite acceptance lookup is a named definer function in SYSTEM_FUNCTIONS.md with an A1.6(e) column test and an isolation test. *(needs G1)*

### D2.3 Users — password reset
- [ ] **AC-R1** Reset token ≥ 256 bits, hashed, single use, TTL 30 min; a newer request invalidates older tokens.
- [ ] **AC-R2** Reset request: identical response for known/unknown email; mail only to the address on record.
- [ ] **AC-R3** Completing reset does not create a session and does not clear MFA.
- [ ] **AC-R4** Reset/password change revokes all sessions of the user in every tenant + all reset tokens (multi-tenant test).
- [ ] **AC-R5** No self-service path clears MFA; break-glass runbook exists and is reviewed by claude-security.
- [ ] **AC-R6** (devops) Sending domain has SPF, DKIM, DMARC p=reject before the first external tenant.

### D2.4 Roles & permissions / user management
- [ ] **AC-U1** Tenant admins cannot change any global identity field (password, MFA, email, global status) of any user; "deactivate" changes only the membership in that tenant. Test: OWNER of tenant B vs a user who is a member of A and B. *(needs G3)*
- [ ] **AC-U2** Permission matrix test includes the identity endpoints (invite, deactivate, role assign, MFA reset) — not only HR endpoints.

### D2.1 Tenant + platform-admin
- [ ] **AC-T4** Platform-admin is a separate principal: separate login, mandatory MFA, session with no tenant, reaches only `platform_*`; tenant endpoints reject it and tenant sessions get 403 on `platform_*` (test both directions). *(needs G5)*
- [ ] **AC-B1** Break-glass procedure for the single v1 Owner: written runbook, identity verification, time delay, notification to the account e-mail, audit entry; dry-run once on staging (synthetic).

### D2.5 Audit log
- [ ] **AC-A1** `app_user`/`app_worker` have INSERT only on audit tables (catalog test: no UPDATE/DELETE/TRUNCATE).
- [ ] **AC-A2** Audit row written in the same transaction as the mutation; forced audit failure rolls the mutation back (test).
- [ ] **AC-A3** Credential/secret fields never appear in before/after (deny-list test over every identity mutation); PII-class values stored encrypted.
- [ ] **AC-A4** Shred path: one definer function nulls before/after of selected rows, keeps the skeleton, writes its own audit row, callable only by the retention/DSR role. *(needs G6 for the backup half)*
- [ ] **AC-A5** (optional, recommended) Per-tenant hash chain; a verifier detects a deleted or edited row.
- [ ] **AC-A6** Pre-tenant security events (unknown-email login fails, throttle hits) recorded in a minimal global store with retention. *(needs G1)*
- [ ] **AC-A7** Auth test suite asserts logs contain no e-mail address, token, code or hash (pattern scan of captured logs).

### Secrets / `kernel::crypto` / `platform/secrets` (spec §6, ADR-0013)
- [ ] **AC-K1** AAD binds tenant + table + column + row id + key version; moving a ciphertext to another row or tenant fails to decrypt (test).
- [ ] **AC-K2** Random 96-bit nonce per encryption; versioned ciphertext format; per-key encryption counter with rotation threshold below 2^32.
- [ ] **AC-K3** Blind-index key separate from the DEK, per tenant; bidx and last-4 not returned to roles without the reveal permission.
- [ ] **AC-K4** (devops) KMS key policy limited to the runtime principal; encryption context = tenant id; KMS logs kept in KSA.
- [ ] **AC-K5** Secret/key types redact on `Debug`/`Display` and zeroize on drop (test); prod has core dumps disabled; DEK cache TTL configured.
- [ ] **AC-K6** Every secret read writes an audit event without the value (test).

### D2.6 SSO design ADR (designed now, built later)
- [ ] **AC-SSO1** External identity linked by issuer + subject, never by e-mail match alone; linking an existing account requires that account's login + MFA.

### D2.7 Web
- [ ] **AC-C1** Every non-safe method requires a session-bound CSRF token; GET/HEAD change nothing (route-table test).
- [ ] **AC-C2** Origin (fallback Referer) must match our origin on non-safe methods; both missing → 403; no method override; CORS denies credentialed cross-origin.
- [ ] **AC-C3** Login and pre-session forms also get Origin check + pre-session CSRF token.
- [ ] **AC-C4** Headers on the web app: CSP without inline script/`unsafe-eval`, `frame-ancestors 'none'`, HSTS, `X-Content-Type-Options: nosniff`, `Referrer-Policy`; header test in CI.

### D2.10 Isolation suite (claude-qa)
- [ ] **AC-X1** Isolation suite covers the identity paths: sessions, invites, reset tokens, memberships, audit — A cannot read/write/act on B through any of them, via API and via SQL as the app role.

---

## 4. Spec / ADR gaps (outside my zone → issue to claude-orch)
Filed as `reports/issues/2026-12-08_1500_t0040-platform-core-spec-gaps.md`.

| Gap | What is missing | Suggested owner |
|-----|-----------------|-----------------|
| G1 | New global state needed before tenant context exists: throttle counters, pre-tenant security events, reset tokens (user is global); plus a new definer door for invite acceptance. A1.1 says a new global table needs an ADR; A1.3 lists the only doors | claude-orch → ADR-0002 A2 (claude-db) |
| G2 | ADR-0013 keys are per tenant; global identity secrets (TOTP seeds, recovery-code keyed hash) need a platform-level key | claude-orch → ADR-0013 amendment |
| G3 | Spec "Users (invite, deactivate)" must say: tenant admins manage memberships only, never global credentials | claude-orch → platform-core.md §2/§5 |
| G4 | Session timeouts are "settings" without platform bounds | platform-core.md §5/§7 |
| G5 | Platform-admin authentication is not specified, though `platform_*` endpoints are a Phase 2 deliverable | platform-core.md §2 + Phase 2 card |
| G6 | Per-subject shredding vs per-tenant DEK and backups (PDPL checklist Q7) | claude-orch → ADR-0013 amendment / Owner |
| G7 | Spec silent on: reset-token TTL, pending-MFA state, re-auth for sensitive actions, enumeration resistance, CSRF on login | platform-core.md §5 (values in §5 of this report can be copied) |

## 5. Defaults I chose (recorded so nobody has to guess; change via spec)
| Item | Default | Why |
|------|---------|-----|
| Reset-token TTL | 30 min | Spec silent; OWASP Forgot-Password guidance favours short TTL |
| Pending-MFA ticket | ≤ 5 min, 5 attempts | Limits TOTP brute force to ~5 tries per password success |
| Re-auth window for sensitive actions | 5 min | Common practice |
| Argon2id | m = 64 MiB, t = 3, p = 1 (floor m = 19 MiB, t = 2) | OWASP Password Storage Cheat Sheet floor + headroom |
| Password length | 12 – 256 bytes | Length over complexity (NIST SP 800-63B); upper cap bounds hashing cost |
| Token sizes | ≥ 256 bits (sessions, invites, resets); recovery codes ≥ 64 bits | Unguessable without relying on throttling |
| Session timeout bounds | idle 5–60 min, absolute 1–24 h | Keeps spec defaults (30 min / 12 h) inside a safe band |
| Cookie | `__Host-` prefix, `SameSite=Lax` (spec) | Lax kept because the spec chose it; CSRF token + Origin carry the weight |
| Pepper | Not in v1 | Adds a rotation problem; MFA + argon2id + DB access controls judged enough now. Revisit with SSO ADR |

Sources (accessed 2026-12-08, from knowledge — re-verify when the cards are written): OWASP Password Storage,
Session Management, CSRF Prevention and Forgot Password cheat sheets; NIST SP 800-63B; NIST SP 800-38D (GCM
nonce/invocation limits); RFC 6238 (TOTP); RFC 6265bis (`__Host-` cookie prefix).

## 6. What I did NOT do / not verified
- No code exists for these components, so nothing was attacked; this is a design review only.
- AWS-specific KMS behaviour (encryption context, key policy) not re-checked against current AWS docs; AC-K4 must be verified by claude-devops against the docs at build time.
- Mobile (Phase 5) token flow is out of scope; it needs its own model (refresh-token rotation + reuse detection).
- SSO is covered only by one AC; the SSO ADR needs its own threat pass.
