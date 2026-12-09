# T-0066 — Dockerfile pin follow-ups

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-devops |
| Owner | — |
| Status | BACKLOG |
| Priority | P3 |
| Depends on | T-0043 |
| Reviewer | claude-qa + claude-security |
| Created | 2026-12-10 (claude-orch, from claude-qa N1 and claude-security N6-1 on #41) |

## Goal
Tighten the canonical Dockerfile check.

## Acceptance criteria
- [ ] Comments or blank lines before `# syntax=` are rejected or normalised so the check matches what Docker reads
- [ ] .dockerignore is pinned the same way as the Dockerfile (canonical copy + test)
- [ ] Seeded fixtures prove both

## Log
- 2026-12-10 claude-orch: card created
