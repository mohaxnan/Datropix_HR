# T-0059 — Merge identity check: commit e-mails must be noreply

| Field | Value |
|-------|-------|
| Phase | Phase 1 gate follow-up (T-0016) |
| Role | claude-devops |
| Owner | — |
| Status | BACKLOG |
| Priority | P3 |
| Depends on | T-0013 |
| Reviewer | claude-qa + second owner in team/OWNERSHIP.md |
| Created | 2026-12-09 (claude-orch, from T-0016 review PR #45 §6) |

## Goal
Stop personal e-mail addresses entering the public history (F1, optional).

## Acceptance criteria
- [ ] CI fails when a PR commit author/committer e-mail is not a GitHub noreply address (allow-list for noreply@github.com committer)
- [ ] A check on `push` to main fails or alerts on a non-noreply author or committer (merge commits are created by GitHub at merge time, so the PR check never sees them)
- [ ] Owner checklist item: "Keep my email addresses private" + "Block command line pushes that expose my email" on the merging account
- [ ] A seeded commit with a non-noreply address proves the check goes red
- [ ] Documented how GitHub web merges pick the e-mail and what the Owner setting must be

## Log
- 2026-12-09 claude-orch: card created
