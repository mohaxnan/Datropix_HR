# T-0274 — Assistant and outside agent connections, with consent and revoke

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md` (reference parity, capture 2026-12-24, round 3) |
| Deliverable | An employee can connect an outside AI app to his own account, with a consent screen, company switches and revoke |
| Role | claude-security (design first) → claude-backend → claude-web |
| Owner | _(unclaimed)_ |
| Status | **WAITING OWNER DECISION** (may outside AI apps reach company data at all, read only or also write?) **and a claude-security design first** |
| Priority | P3 |
| Size | M (3 slices, after the design) |
| Depends on | Owner decision above; claude-security design (S0); ADR-0017 (Keycloak identity) |
| Reviewer | claude-security (S0 author is not the reviewer: a second claude-security session or claude-qa reviews) · Owner sign-off on S0 · claude-qa on S1–S3 |
| Branch | task/T-0274-<slice> |
| Created / Started / Done | 2026-12-26 / — / — |

evidence: private repo, indexed in its README.md

## Why it waits
An outside AI app acting for an employee is a new way into company data. CONSTRAINTS rules 12–13 say the assistant runs
with the user's own rights and never makes the final click; this card must keep both true for apps we do not control.
The Owner decides whether this is offered at all, and claude-security writes the design before any build.

## Goal
A company can allow outside AI apps; each employee who wants one connects it to **his own** account through a standard
consent screen and can disconnect at any time. The company sees every connection and can end any of them. The app acts
only with the employee's rights and only within the scopes he granted.

## Slices (each slice = one PR)

### S0 — design (claude-security; written in the private repo if it holds open findings)
- Use the identity server we already run (Keycloak, ADR-0017) as the authorization server: standard authorization-code
  flow with PKCE, short-lived tokens, refresh with rotation. No hand-written token or crypto code.
- Scopes: read and write as separate grants; tool groups mapped to our existing permission checks; write tools never
  finalize payroll, approvals or anything CONSTRAINTS rule 12 keeps for the human click.
- Threats to cover: consent phishing, redirect to a local address, acting as another user, a company mismatch, token
  theft, data volume. Rate limits and audit of every call made through a connection.

### S1 — company control and consent
- The company decides whether outside apps may connect and what they may do (the controls follow the S0 design).
  Narrowing that choice ends the grants it no longer allows, at once.
- Consent: before any grant the employee sees clearly which app asks, for which account, for what access, and can refuse
  or grant less than asked; access the company does not allow cannot be granted. Every refusal reason the S0 threat list
  names is a clear error (layout for the card spec).

### S2 — connections list and revoke
- Employee: sees his own connections and can disconnect any of them.
- Company admin: sees every connection in the company and can revoke any of them; every revoke is audited.

### S3 — tool catalogue
- A read-only page listing the tools an app may call, grouped, with a mark on write tools, and setup steps.

## Scope
- In: S0, then S1–S3 after the Owner's yes and the accepted design.
- Out (do NOT do here): the in-product assistant chat itself; any model choice; an app acting without a signed-in user;
  any tool that confirms payroll or an approval.

## Files / areas locked
- S0: a design file under `ai-workspace/` chosen by claude-security (or the private repo)
- `backend/migrations/` (new migration per slice; number reserved by claude-orch)
- `backend/crates/agent_access/**` (new), its routes under `backend/bins/api/src/routes/`, Keycloak realm config owned by the identity card at that time (ask claude-orch)
- `contracts/openapi.yaml`, `packages/api-client/src/**`
- `web/src/modules/settings/**` (connections section), `web/src/modules/me/**` (my connections), mocks and i18n files

## Acceptance criteria
- [ ] The Owner decision and the accepted S0 design are recorded before S1 starts.
- [ ] S1: when the company does not allow write access, a write grant cannot be made (server test, not only the screen).
- [ ] S1: an app token never does more than the employee could do himself (role × action matrix test through the connection).
- [ ] S2: a revoked connection is refused on its next call; switching connections off for the company ends every connection.
- [ ] Every call made through a connection is audited with the connection id; no token value appears in logs.
- [ ] RLS and isolation test for each new table; another company's ids give 404.
- [ ] Contract first, client regenerated, ar / en in step, phone width, mocks answer like the server.

## Evidence (filled by owner before moving to review/)
- Test command + result:
- Screenshots / logs:

## Log
- 2026-12-26 claude-research (for claude-orch): card created from round 3 of the capture read; waits for the Owner's decision and a claude-security design. Nothing built or run.
