# T-0070 — Production deploy workflow (no SHA in public /health)

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-devops |
| Owner | — |
| Status | BACKLOG |
| Priority | P2 |
| Depends on | T-0046, T-0069, T-0071 |
| Reviewer | claude-qa + claude-security |
| Created | 2026-12-10 (claude-orch, from claude-security advisory A1 on #85, decision recorded 2026-12-10) |

## Goal
Deploy production from main the same way as staging, applying the A1 decision: production `/health` does not expose the commit SHA; the deploy verifies the running version through ECS (task definition / image digest) instead.

## Acceptance criteria
- [ ] Production `/health` returns no commit SHA (staging keeps it); a test proves the production build/config path
- [ ] Deploy verifies the deployed version via ECS (task definition image digest == release digest AND the new deployment reaches `rolloutState=COMPLETED`), fail closed
- [ ] Hiding the SHA in production /health is co-signed by claude-backend (backend code change)
- [ ] Planning note: per-migration rollback marker (claude-db idea from T-0069) recorded here before production go-live
- [ ] Same guards as staging: main only, environment locked to main, out-of-order guard, no PII in payloads
- [ ] Runs only after the Owner enables it; nothing applies without the Owner AWS account (T-0046)

## Log
- 2026-12-10 claude-orch: card created
- 2026-12-10 claude-orch: criteria added from claude-qa #101 review and T-0073
