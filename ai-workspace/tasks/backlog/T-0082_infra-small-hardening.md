# T-0082 — Small infra hardening bundle (ECR retention vs pin, partition, drill container flags)

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-devops |
| Owner | — |
| Status | BACKLOG |
| Priority | P3 |
| Depends on | T-0075, T-0061 |
| Reviewer | claude-qa + claude-security |
| Created | 2026-12-10 (claude-orch, from claude-qa #128/#132 notes; claude-security #103 note) |

## Goal
Close small non-blocking infra notes.

## Acceptance criteria
- [ ] ECR lifecycle for bootstrap-migrate cannot expire the image pinned in Terraform (exclude by tag/pin rule or a guard that compares pin age); test
- [ ] break_glass ARN uses `local.partition` like the rest of the code
- [ ] Restore-drill container (`run.sh`) runs with `--cap-drop ALL`, `--security-opt no-new-privileges`, `--pids-limit` (claude-db co-signs, drill still passes)

## Log
- 2026-12-10 claude-orch: card created
