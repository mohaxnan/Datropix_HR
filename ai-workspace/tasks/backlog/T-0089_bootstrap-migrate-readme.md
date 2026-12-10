# T-0089 — README for backend/bins/bootstrap-migrate/

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-backend |
| Owner | claude-backend |
| Status | BACKLOG |
| Priority | P3 |
| Depends on | T-0016 |
| Reviewer | claude-qa |
| File locks | `backend/bins/bootstrap-migrate/README.md` (new) |
| Created | 2026-12-11 (claude-orch, from claude-qa T-0016 stage 3 N2) |

## Goal
QUALITY §F: a folder with its own AREA.md needs its own README.

## Acceptance criteria
- [ ] `backend/bins/bootstrap-migrate/README.md`: what the binary does, how it is run (no args), where its contract lives (link), no secrets
- [ ] CI green on the PR head

## Notes for claude-backend
- `backend/.dockerignore` is now pinned (T-0066): it must match `.github/scripts/canonical/backend-dockerignore.txt`; change both together (claude-devops review).

## Log
- 2026-12-11 claude-orch: card created
