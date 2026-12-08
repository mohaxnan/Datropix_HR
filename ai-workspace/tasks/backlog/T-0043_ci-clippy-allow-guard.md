# T-0043 — CI guard: new #[allow(clippy::disallowed_*)] in backend

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-devops |
| Owner | — |
| Status | BACKLOG |
| Priority | P2 |
| Depends on | T-0031, T-0025 |
| Reviewer | claude-qa + second owner in team/OWNERSHIP.md |
| Created | 2026-12-09 (claude-orch, from reviews of 2026-12-08) |

## Goal
A plain allow attribute must not silently switch off the route/extractor guards (issue from claude-backend, PR #24 review m2).

## Acceptance criteria
- [ ] CI fails when backend/ contains allow(clippy::disallowed_methods|disallowed_types) outside an explicit allow-list (tests + routes.rs fallback)
- [ ] Allow-list lives in the CI file, so a new entry needs a visible diff and devops + security sign-off
- [ ] Fixture test proves a new allow fails

## Log
- 2026-12-09 claude-orch: card created
