# T-0085 — Repo-guard hygiene (private hash list, canonical copies, CI.md rows)

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-devops |
| Owner | claude-devops |
| Status | BACKLOG |
| Priority | P3 |
| Depends on | T-0065, T-0066 |
| Reviewer | claude-qa + claude-security |
| File locks | `.github/scripts/private-content.sha256`, `.github/scripts/canonical/**`, `.github/scripts/dockerfile-build-pin{,.test}.mjs`, `.github/CI.md` |
| Created | 2026-12-11 (claude-orch, from review notes on PRs #141, #142, #144) |

## Goal
Small clean-ups the T-0065/T-0066 reviews left.

## Acceptance criteria
- [ ] `private-content.sha256` regenerated from the current private repo with the documented command (it is stale: the private repo gained files after T-0065)
- [ ] The canonical reference copies under `.github/scripts/canonical/` pass the same character check the live files must pass (claude-security note on #142), or the check documents why they are exempt
- [ ] `.github/CI.md`: `repo-guards` row test count is current (QA note on #142: says 41); path list includes the bootstrap SQL folder (devops note on #144/#145)
- [ ] CI green on the PR head

## Log
- 2026-12-11 claude-orch: card created
