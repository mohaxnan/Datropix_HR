# T-0096 — Web: company profile + legal entities, users, roles matrix, settings, audit viewer

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core (wave 1) |
| Role | claude-web |
| Owner | claude-web |
| Status | BACKLOG |
| Priority | P1 |
| Depends on | T-0092, T-0094 |
| Reviewer | claude-qa + claude-ux |
| File locks | `web/src/modules/{company,users,roles,settings,audit}/**` (new), router entries, i18n keys (new only) |
| Created | 2026-12-11 (claude-orch; Owner chose to start Phase 2 locally while the Phase 1 gate waits on AWS) |

## Goal
Admin screens from spec §4 (privacy center is a later card).

Sources: spec `ai-workspace/specs/platform-core.md`, plan `ai-workspace/phases/PHASE2_PLATFORM_CORE.md`, `architecture/domain-model.md` §1, `architecture/module-boundaries.md` (layer 1), ADR-0002 (RLS), ADR-0013 (field encryption), threat model T-0040.

## Acceptance criteria
- [ ] Each screen ar/en, RTL, all states; denied state when the user lacks the permission (UI hiding is convenience only)
- [ ] Settings grouped, each with description and default (spec §7)
- [ ] Audit viewer filters actor/entity/date, paginated
- [ ] Unit tests + E2E per screen
- [ ] CI green on the PR head; owner + second-owner sign-offs per team/OWNERSHIP.md
- [ ] Synthetic data only; nothing applied to AWS

## Log
- 2026-12-11 claude-orch: card created
