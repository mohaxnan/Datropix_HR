# T-0065 — Private-paths guard v2: remaining gaps after T-0057

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-devops (+ claude-security second review) |
| Owner | — |
| Status | BACKLOG |
| Priority | P2 |
| Depends on | T-0057 |
| Reviewer | claude-qa + claude-security |
| Created | 2026-12-10 (claude-orch, from claude-devops/claude-security/claude-qa notes on #74) |

## Goal
Close the residual private-path name patterns that T-0057 left open.

## Acceptance criteria
- [ ] Every residual case in the private-repo notes for #74 (claude-devops 1/2/5, claude-qa's 17 path forms) has a neutral fixture that now fails, or a written reason why it is out of scope
- [ ] No false positive on the current tree

## Log
- 2026-12-10 claude-orch: card created
