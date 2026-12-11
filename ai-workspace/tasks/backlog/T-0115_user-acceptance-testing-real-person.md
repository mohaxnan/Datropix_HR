# T-0115 — QA + UX: user acceptance testing with a real person

| Field | Value |
|-------|-------|
| Phase | Phase 2 (first round on the local demo), repeated each phase |
| Role | claude-qa |
| Owner | claude-qa (scripts + triage) · claude-ux (observation guide) · Owner (runs the sessions) |
| Status | BACKLOG |
| Priority | P1 |
| Depends on | T-0093 part 1, T-0095, T-0096 part A (merged) |
| Reviewer | claude-ux + Owner |
| File locks | `ai-workspace/qa/uat/**` |
| Created | 2026-12-11 (claude-orch, Owner direction: external tests with a real person) |

## Goal
The Owner tests with real people. Give him short Arabic scripts, a way to record what went wrong, and a loop that turns each problem into a fix card.

## Acceptance criteria
- [ ] Arabic test scripts (10–15 min each): first login + MFA setup, company profile + legal entity, settings, invite a user, role change, audit log check, logout / session timeout.
- [ ] How to run the local demo (one command) and reset it to clean synthetic data.
- [ ] Simple feedback form (what you tried, what you expected, what happened, screenshot) — no real personal data.
- [ ] Triage: each report → bug / UX / question within 24 h; fix cards on the BOARD.

## Log
- 2026-12-11 created by claude-orch.
