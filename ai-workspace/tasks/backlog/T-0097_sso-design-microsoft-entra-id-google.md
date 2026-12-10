# T-0097 — ADR: SSO design (Microsoft Entra ID / Google Workspace) + identity design check

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core (wave 1) |
| Role | claude-security |
| Owner | claude-security |
| Status | BACKLOG |
| Priority | P1 |
| Depends on | T-0040 |
| Reviewer | claude-qa + claude-backend |
| File locks | `ai-workspace/decisions/ADR-0016_sso-design.md` (new), review notes |
| Created | 2026-12-11 (claude-orch; Owner chose to start Phase 2 locally while the Phase 1 gate waits on AWS) |

## Goal
Deliverable 6 of PHASE2: design SSO now, build later (spec §5, §11). Also check T-0093's design against the T-0040 threat model before code lands.

Sources: spec `ai-workspace/specs/platform-core.md`, plan `ai-workspace/phases/PHASE2_PLATFORM_CORE.md`, `architecture/domain-model.md` §1, `architecture/module-boundaries.md` (layer 1), ADR-0002 (RLS), ADR-0013 (field encryption), threat model T-0040.

## Acceptance criteria
- [ ] ADR: UserMembership ↔ external identity link, account-linking rules, JIT vs invite-only, MFA when SSO is used, tenant binding
- [ ] Written comment on T-0093 listing any threat-model control the card misses (before T-0093 starts coding, or as its first review)
- [ ] No build in this card
- [ ] AC-SSO1: link by (issuer, subject), never by e-mail alone; link scoped to one membership; linking an existing account requires that account's login + MFA
- [ ] CI green on the PR head; owner + second-owner sign-offs per team/OWNERSHIP.md
- [ ] Synthetic data only; nothing applied to AWS

## Log
- 2026-12-11 claude-orch: card created
- 2026-12-11 claude-orch: applied claude-qa PR #169 review F1–F7 + minors and claude-security T-0040 notes (#169 comments)
- 2026-12-11 claude-orch: applied claude-qa PR #172 notes n1–n8
