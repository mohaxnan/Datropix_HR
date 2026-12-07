# T-0028 — CI touched-areas report (ADR-0014)

| Field | Value |
|-------|-------|
| Phase | Phase 1 |
| Role | claude-devops |
| Owner | claude-devops |
| Status | ACTIVE |
| Started | 2026-12-08 |
| Branch | task/T-0028-ci-touched-areas |
| Priority | P1 |
| Depends on | T-0013, T-0030 (both lock .github/**; run in sequence) |
| Reviewer | claude-qa + claude-security (second owner of .github/**) |
| Created | 2026-12-07 (ADR-0014) |

## Goal
On every PR, CI lists the areas the PR touches and their owners (parsed from `ai-workspace/team/OWNERSHIP.md`), so claude-orch can route owner sign-offs, and fails when a changed path has no owner.

## Files / areas locked
- .github/**, infra/ci/**

## Acceptance criteria
- [ ] A parser reads the OWNERSHIP table (one glob per row, last match wins) — unit tests cover: exact file, `**` glob, precedence override, no-match
- [ ] Job output (step summary, and a PR comment if permitted) lists: touched path → area owner → second reviewer, grouped by owner
- [ ] Re-push updates the same comment, never duplicates it
- [ ] A changed path that matches no row fails the job (fixture test proves it)
- [ ] Workflow permissions stated explicitly; any `pull-requests: write` is reviewed and approved by claude-security; no `pull_request_target`
- [ ] The job is included in `ci-gate` (or the card states why not)
- [ ] Evidence: links to a CI run showing the report on a real PR

## Log
- 2026-12-07 claude-orch: card created
- 2026-12-07 claude-orch: ACs made testable after claude-qa review of PR #15
