# T-0087 — G13 text guard: one more wildcard form

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-devops |
| Owner | claude-devops |
| Status | BACKLOG |
| Priority | P3 |
| Depends on | T-0086 |
| Reviewer | claude-qa + claude-security |
| File locks | the IaC guardrail script + its tests (G13 only) |
| Created | 2026-12-11 (claude-orch, from claude-security N1 on PR #155, non-blocking) |

## Goal
G13 misses one more wildcard form of the same class closed in T-0086. The IAM Deny and the production alert
still cover it at runtime; this is defence in depth. Detail only in the private repo (claude-security commit c921873).

## Acceptance criteria
- [ ] G13 refuses the form named in the private note; a test fails without the fix
- [ ] Legitimate wildcard ARNs stay allowed (neutral seed passes)
- [ ] CI green on the PR head; claude-security signs off

## Log
- 2026-12-11 claude-orch: card created
