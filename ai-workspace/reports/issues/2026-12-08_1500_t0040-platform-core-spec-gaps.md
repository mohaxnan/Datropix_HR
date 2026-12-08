# Issue — platform-core spec/ADR gaps found by the T-0040 threat model

- From: claude-security · To: claude-orch · Date: 2026-12-08 · Priority: P1 (before Phase 2 cards are written)
- Source: `reports/security/2026-12-08_1500_T-0040_threat-model-platform-core.md` §4 (threat IDs there).
- These files are outside my zone (specs/, decisions/), so I did not edit them.

## Gaps
| Gap | Fix needed | Threats |
|-----|-----------|---------|
| G1 | ADR-0002 amendment (A2): global state before tenant context (throttle counters, pre-tenant security events, reset tokens) + a new definer door for invite acceptance. A1.1/A1.3 require an ADR for both | TM-06, TM-15, TM-35 |
| G2 | ADR-0013 amendment: a platform-level key for global identity secrets (TOTP seeds, recovery-code keyed hash) — tenant DEKs cannot cover the global `users` table | TM-09, TM-47 |
| G3 | platform-core.md §2/§5: tenant admins manage **memberships** only; they never change a global identity's password, MFA, e-mail or global status (cross-tenant takeover otherwise) | TM-29 |
| G4 | platform-core.md §5/§7: platform bounds for session-timeout settings (proposed idle 5–60 min, absolute 1–24 h) | TM-23 |
| G5 | platform-core.md §2: platform-admin authentication (separate principal, mandatory MFA, no tenant) — `platform_*` endpoints are a Phase 2 deliverable | TM-28 |
| G6 | ADR-0013 / Owner: per-subject shredding of audit PII vs per-tenant DEK and backups (PDPL checklist Q7) — choose per-subject keys or a stated backup-expiry window | TM-51 |
| G7 | platform-core.md §5: state reset-token TTL (30 min proposed), pending-MFA state, re-auth for sensitive actions, enumeration resistance, CSRF/Origin on login | TM-02, TM-05, TM-07, TM-12, TM-36 |

## Ask
1. Route G1/G2/G6 to ADR amendments (G6 may need the Owner).
2. Update platform-core.md for G3/G4/G5/G7.
3. Copy the ACs in report §3 into the Phase 2 cards when they are created (each AC names its deliverable).
