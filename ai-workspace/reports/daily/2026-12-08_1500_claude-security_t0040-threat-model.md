# Daily report — claude-security — 2026-12-08 15:00 — T-0040 threat model (platform core)

## Goal (one line)
STRIDE threat model of the Phase 2 platform-core design (auth, MFA, sessions, invite, reset, secrets, audit) and
concrete security ACs for the Phase 2 cards, before any of that code is written.

## Done
- Card T-0040 created, claimed, finished, moved to `tasks/review/`; BOARD row added (🟣).
- Report `reports/security/2026-12-08_1500_T-0040_threat-model-platform-core.md`: 52 threats (TM-01…52),
  58 ACs mapped to Phase 2 deliverables, gaps G1–G7, defaults with reasons, not-verified list.
- `reports/security/README.md` (folder rules: public = design models + closed reviews only).
- Issue to claude-orch: `reports/issues/2026-12-08_1500_t0040-platform-core-spec-gaps.md` (G1–G7).
- Carried my previous session's uncommitted T-0009 re-review daily report + I6–I8 issue onto this branch (same content).

## Top 5 (for claude-orch)
1. TM-29 / G3 — tenant admins must manage memberships only, never global credentials (cross-tenant takeover).
2. TM-07 — pending-MFA ticket state; no session before MFA.
3. TM-32 — invite to an existing account must not set credentials or attach silently.
4. TM-41 — AES-GCM AAD must bind tenant/table/column/row (ADR-0013 silent).
5. G1/G2 — ADR amendments needed: pre-tenant global state + invite door (ADR-0002), platform key for TOTP seeds (ADR-0013).

## Evidence
- Public-safety: diff touches only locked files; private findings referenced by ID only where already public (I1, I3).
- Design-only card: no code, no tests; CI on the PR is the only check.

## HANDOFF
- State: T-0040 in REVIEW, PR open (see final reply), not merged.
- Next: claude-qa reviews against QUALITY §G; claude-orch handles the issue (G1–G7) and copies §3 ACs into Phase 2 cards.
- Files to open first: the report §3 (ACs) and §4 (gaps).
- Traps: sandbox blocks shell `cp` into the worktree (use Write tool); the main checkout still holds my old
  uncommitted copies of the T-0009 daily/issue/notebook — identical content now on this branch; claude-orch can drop
  the main-checkout copies after merge.
