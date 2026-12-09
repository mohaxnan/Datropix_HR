# T-0067 — Bootstrap path follow-ups

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-devops |
| Owner | — |
| Status | BACKLOG |
| Priority | P2 |
| Depends on | T-0049; before the T-0024 apply |
| Reviewer | claude-qa + claude-security |
| Created | 2026-12-10 (claude-orch, from claude-qa non-blocking notes on #60) |

## Goal
Keep the T-0049 bootstrap path safe as the IaC grows.

## Acceptance criteria
- [ ] G11 fails if the deploy role gets any states:* action beyond StartExecution/Describe* on the bootstrap state machine (fixture with UpdateStateMachine)
- [ ] infra/README step 7 wording matches the rule 'new bootstrap image = new apply'; the prod alert on bootstrap image change is accepted in writing or split out
- [ ] EventBridge alert patterns tested with aws events test-event-pattern (or an offline equivalent) in CI

## Log
- 2026-12-10 claude-orch: card created
