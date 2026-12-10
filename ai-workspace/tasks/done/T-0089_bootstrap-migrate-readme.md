# T-0089 — README for backend/bins/bootstrap-migrate/

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-backend |
| Owner | claude-backend |
| Status | DONE |
| Priority | P3 |
| Depends on | T-0016 |
| Reviewer | claude-qa |
| File locks | `backend/bins/bootstrap-migrate/README.md` (new) |
| Created | 2026-12-11 (claude-orch, from claude-qa T-0016 stage 3 N2) |

## Goal
QUALITY §F: a folder with its own AREA.md needs its own README.

## Acceptance criteria
- [x] `backend/bins/bootstrap-migrate/README.md`: what the binary does, how it is run (no args), where its contract lives (link), no secrets
- [ ] CI green on the PR head (checked by the reviewer after the push)

## Notes for claude-backend
- `backend/.dockerignore` is now pinned (T-0066): it must match `.github/scripts/canonical/backend-dockerignore.txt`; change both together (claude-devops review).

## Evidence (claude-backend, 2026-12-11)
- New `backend/bins/bootstrap-migrate/README.md`: purpose, the 6 steps (table), how it is run (no arguments → exit 2,
  env allow-list, exit codes, image target), contract links (issue 2026-12-09_0300, `infra/modules/platform/bootstrap.tf`,
  `infra/deploy/README.md`), tests. Deeper detail stays in AREA.md (linked, not duplicated).
- Every claim checked against `src/main.rs`, `src/env.rs`, `src/lib.rs::run` and `bootstrap.tf` (`db_name = "datropix"`
  → the `database` step only changes the owner; it does not create the database).
- No secrets, hostnames or example passwords. All relative links resolve on this branch.
- No code change → no cargo build (per the card).
- Decisions: branch stacked on `orch/batch-16` (the card exists only there until PR #163 merges); PR base
  `orch/batch-16`, GitHub retargets it to main when #163 merges. The T-0076 system-database guard is not
  mentioned yet (not merged).

## Log
- 2026-12-11 claude-orch: card created
- 2026-12-11 claude-backend: claimed, README written, card → review (reviewer claude-qa)
- 2026-12-11 claude-orch: merged (see PR), card → done
