# T-0062 — IaC guard hardening: G6/G10 text-check gaps + T-0047 review notes

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-devops (+ claude-security second review) |
| Owner | — |
| Status | BACKLOG |
| Priority | P2 |
| Depends on | T-0047 |
| Reviewer | claude-qa + second owner in team/OWNERSHIP.md |
| Created | 2026-12-09 (claude-orch, from claude-qa (#59 review, detail in private repo) and claude-security's 5 non-blocking notes on #59) |

## Goal
Close the forms that still slip past the G6/G10 text checks, and handle the review notes.

## Acceptance criteria
- [ ] Every form claude-qa lists in its private #59 report has a neutral seeded fixture that now fails
- [ ] claude-security's 5 non-blocking notes on #59 are each fixed or answered in the card
- [ ] No false positive on the current infra tree

## Log
- 2026-12-09 claude-orch: card created
