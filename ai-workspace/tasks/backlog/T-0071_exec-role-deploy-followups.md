# T-0071 — Exec-role + deploy-staging follow-ups (#90/#91 non-blocking notes)

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-devops |
| Owner | — |
| Status | BACKLOG |
| Priority | P2 |
| Depends on | T-0063, T-0053 |
| Reviewer | claude-qa + claude-security |
| Created | 2026-12-10 (claude-orch, from claude-security N1–N3 (#91), N1–N2 (#90); claude-qa 91-m1…m3) |

## Goal
Close the non-blocking review notes on the exec-role split and the deploy-staging workflow.

## Acceptance criteria
- [ ] Deny + alert on `db/role-passwords` for service exec roles, same as the migrator URL (security #91 N1)
- [ ] G13 backed by a rendered-policy tftest or an indirection fixture, not only the lexical check (security N2, qa 91-m1)
- [ ] Secret-read alert covers staging too, or the card records why not (security N3)
- [ ] `infra/README.md` apply steps carry the role-rename apply-window note (qa 91-m2)
- [ ] deploy-staging: tag regex matched with bash `=~` on the whole value; `workflow_run` checks `head_repository` (security #90 N1, N2)
- [ ] Note 91-m3 (worker exec role passable to api family) is fixed or recorded as accepted

## Log
- 2026-12-10 claude-orch: card created
