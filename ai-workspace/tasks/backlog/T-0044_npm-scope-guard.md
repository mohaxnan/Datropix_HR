# T-0044 — npm scope @datropix: claim + lockfile link check

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-devops |
| Owner | — |
| Status | BACKLOG |
| Priority | P3 |
| Depends on | Owner claims the npm scope |
| Reviewer | claude-qa + second owner in team/OWNERSHIP.md |
| Created | 2026-12-09 (claude-orch, from reviews of 2026-12-08) |

## Goal
Close the dependency-confusion risk (issue 2026-12-08_2300, claude-security).

## Acceptance criteria
- [ ] CI check fails if any @datropix/* entry in package-lock.json is not a local link
- [ ] Owner checklist line: claim the @datropix scope on npmjs.org (free org)

## Log
- 2026-12-09 claude-orch: card created
