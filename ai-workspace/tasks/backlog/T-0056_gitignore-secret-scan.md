# T-0056 — Root .gitignore secret patterns + CI secret-scan step

| Field | Value |
|-------|-------|
| Phase | Phase 1 gate follow-up (T-0016) |
| Role | claude-devops |
| Owner | — |
| Status | BACKLOG |
| Priority | P2 |
| Depends on | T-0013 |
| Reviewer | claude-qa + second owner in team/OWNERSHIP.md |
| Created | 2026-12-09 (claude-orch, from T-0016 review PR #45 §6) |

## Goal
Defence in depth against committing secrets on a public repo (F10, F5).

## Acceptance criteria
- [ ] Root .gitignore ignores *.pem, *.key, id_rsa*, *.p12, .env.* except .env.example
- [ ] Pinned secret-scan step in CI (e.g. gitleaks by digest) over the PR diff; part of ci-gate
- [ ] Seeded fake secret fixture proves the step fails (fixture clearly fake, allow-listed by path)

## Log
- 2026-12-09 claude-orch: card created
