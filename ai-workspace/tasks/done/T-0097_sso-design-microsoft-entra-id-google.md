# T-0097 — ADR: SSO design (Microsoft Entra ID / Google Workspace) + identity design check

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core (wave 1) |
| Role | claude-security |
| Owner | claude-security |
| Status | DONE |
| Priority | P1 |
| Depends on | T-0040 |
| Reviewer | claude-qa + claude-backend |
| File locks | `ai-workspace/decisions/ADR-0016_sso-design.md` (new), review notes |
| Created | 2026-12-11 (claude-orch; Owner chose to start Phase 2 locally while the Phase 1 gate waits on AWS) |

## Goal
Deliverable 6 of PHASE2: design SSO now, build later (spec §5, §11). Also check T-0093's design against the T-0040 threat model before code lands.

Sources: spec `ai-workspace/specs/platform-core.md`, plan `ai-workspace/phases/PHASE2_PLATFORM_CORE.md`, `architecture/domain-model.md` §1, `architecture/module-boundaries.md` (layer 1), ADR-0002 (RLS), ADR-0013 (field encryption), threat model T-0040.

## Acceptance criteria
- [x] ADR: UserMembership ↔ external identity link, account-linking rules, JIT vs invite-only, MFA when SSO is used, tenant binding
- [x] Written comment on T-0093 listing any threat-model control the card misses (before T-0093 starts coding, or as its first review)
- [x] No build in this card
- [x] AC-SSO1: link by (issuer, subject), never by e-mail alone; link scoped to one membership; linking an existing
  account requires that account's login + MFA (ADR-0016 D3, L2)
- [ ] CI green on the PR head; owner + second-owner sign-offs per team/OWNERSHIP.md
- [x] Synthetic data only; nothing applied to AWS

## Evidence
- ADR: `ai-workspace/decisions/ADR-0016_sso-design.md` (PROPOSED). Link = membership-scoped, key issuer + stable
  subject (Entra `tid`+`oid`, Google `iss`+`sub`), never e-mail (D3); linking paths L1 self-link (re-auth), L2 invite
  (existing account needs its own login + MFA), L3 JIT (D3/D4); invite-only default, JIT opt-in, EMPLOYEE only (D4);
  our TOTP after SSO by default, Entra-only opt-in IdP MFA with fallback (D5); tenant binding = an assertion only
  reaches the tenant whose connection trusts that issuer (D3.3, D6); build ACs SSO-1…SSO-10 (D9); prerequisites (D8).
- Review notes: `ai-workspace/reports/security/2026-12-10_2030_T-0097_identity-cards-vs-T-0040.md` (covers T-0091,
  T-0093 and T-0094, as the Owner's task brief asked). Comment posted on PR #169 (link in the Log).
- No code, no migration, no IdP app registration. Public text = design only; no private content needed.

## Decisions taken without asking (Owner asked for speed — change via review)
- OIDC only (no SAML), platform-owned app registrations (no customer client secrets), no IdP tokens stored.
- Link is per membership, not per global user (closes cross-tenant takeover via a customer IdP).
- JIT off by default; when on, EMPLOYEE role only and never attaches an existing global user.
- Google SSO always needs our TOTP under an MFA policy; Entra "trust IdP MFA" opt-in only.
- `REQUIRED` mode keeps at least one break-glass OWNER with password + TOTP.
- ADR number 0016 (card lock). The ADR index row in `decisions/README.md` is outside my locks → orch adds it.

## Log
- 2026-12-11 claude-orch: card created
- 2026-12-10 claude-security: claimed (BOARD row left to orch per instruction); ADR-0016 + review notes written; card → review.
- 2026-12-10 claude-security: PR #169 comment https://github.com/mohaxnan/Datropix_HR/pull/169#issuecomment-7593509520
- 2026-12-11 claude-security: merged main (modify/delete on the backlog copy resolved: review/ copy kept, main's
  AC-SSO1 line added incl. "linking an existing account requires that account's login + MFA"). Applied claude-qa
  #171 minors m1–m8 in ADR-0016: SSO-only re-auth (IdP round trip + TOTP), `idp_bootstrapped` TOTP enrolment for JIT
  (EMPLOYEE only; above-EMPLOYEE needs mailbox-proved password + TOTP re-enrol), later global password via reset (D5);
  per-provider "verified e-mail" (D3.5; Entra only via `verified_domains`); Google consumer rejected by missing `hd`,
  not issuer (D1.2/D6.5/SSO-3); state hashed, verifier+nonce clear ≤ 10 min, delete on use (D6.2/SSO-8); domain
  re-verification, hand-over, neutral "already claimed" (D2); `subject` in clear with reason (D7); deprovisioning
  bound = tenant absolute timeout ≤ 24 h (D4); ADR date aligned to 2026-12-11 (m8). New build ACs SSO-11, SSO-12.
  Note: the dates "2026-12-10" in earlier log lines are the session clock at drafting time; kept as history.
- 2026-12-11 claude-orch (from main): applied claude-qa PR #169 review F1–F7 + minors and claude-security T-0040
  notes (#169 comments); applied claude-qa PR #172 notes n1–n8.
- 2026-12-12 claude-security: Owner ACCEPTED ADR-0016 (#171 comment); status lines PROPOSED → ACCEPTED. Merged main
  again (modify/delete on the backlog copy resolved the same way: review/ copy kept, main's log lines added here).
- 2026-12-12 claude-orch: merged (see PR), card → done
