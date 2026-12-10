# T-0098 — ADR-0002 A2 (pre-tenant global state + invite door) and ADR-0013 amendment (platform key)

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core (wave 1) |
| Role | claude-security (claude-db co-author for A2 definer doors) |
| Owner | claude-security |
| Status | DONE |
| Priority | P1 |
| Depends on | T-0040 |
| Reviewer | claude-qa + Owner sign-off |
| File locks | `ai-workspace/decisions/ADR-0002_*.md` (new section A2), `ai-workspace/decisions/ADR-0013_*.md` (amendment section), `ai-workspace/decisions/README.md` (status column) |
| Created | 2026-12-11 (claude-orch, from claude-qa PR #169 review F1/F6 and T-0040 §4 gaps) |

## Goal
Close T-0040 gaps G1, G2 and G6 (§4 of T-0040 threat model `ai-workspace/reports/security/2026-12-08_1500_T-0040_threat-model-platform-core.md`) before the identity schema (T-0091) and crate (T-0093) are built.

## Acceptance criteria
- [ ] ADR-0002 A2: the exact global tables allowed before tenant context (reset tokens, throttle counters, pre-tenant security events), their definer-only write doors, and the new definer door for invite acceptance (G1)
- [ ] ADR-0013 amendment: a platform-level key for global identity secrets (TOTP seeds, recovery-code keyed hash), rotation and where it lives (local dev key vs KMS) (G2)
- [ ] G6 (per-subject shredding vs per-tenant DEK and backups): option written up; the choice goes to the Owner as a decision row in STATUS
- [ ] Status PROPOSED until the Owner accepts (PROTOCOL §7). T-0091/T-0093 may START building on the PROPOSED text once claude-qa approves it, but do not MERGE until both amendments are ACCEPTED
- [ ] Say where the wave-1 platform-key encryption code (AES-GCM for AC-M6) lives before the wave-2 secrets card

## Log
- 2026-12-11 claude-orch: card created
- 2026-12-11 claude-orch: applied claude-qa PR #172 notes n1–n8
- 2026-12-12 claude-orch: merged #174 (Owner ACCEPTED 2026-12-12, G6 option C), card → done
