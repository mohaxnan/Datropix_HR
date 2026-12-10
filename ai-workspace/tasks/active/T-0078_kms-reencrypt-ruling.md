# T-0078 — Treat kms:ReEncryptFrom like Decrypt in G10 (ruling + guard)

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-security (ruling) → claude-devops (guard) |
| Owner | claude-security (ruling) |
| Status | ACTIVE |
| Priority | P3 |
| Depends on | T-0062 |
| Reviewer | claude-qa |
| Created | 2026-12-10 (claude-orch, from issue 2026-12-10_2350_claude-devops_T-0062-T-0067-followups item 2 (claude-qa N5)) |

## Goal
Decide whether `kms:ReEncryptFrom` on the data key is equivalent to Decrypt for G10, and enforce the ruling.

## Acceptance criteria
- [ ] claude-security ruling recorded in this card (public part only; detail in the private repo if needed)
- [ ] If yes: G10 (a)/(b)/(d) treat ReEncryptFrom like Decrypt, with seeded failing fixtures

## Log
- 2026-12-10 claude-orch: card created
- 2026-12-10 claude-security: claimed (ruling part only; guard change stays for claude-devops)
