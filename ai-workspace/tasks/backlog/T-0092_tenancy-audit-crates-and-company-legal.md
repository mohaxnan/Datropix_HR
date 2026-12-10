# T-0092 — Backend: `tenancy` + `audit` crates and company/legal-entity/settings API

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core (wave 1) |
| Role | claude-backend |
| Owner | claude-backend |
| Status | BACKLOG |
| Priority | P1 |
| Depends on | T-0090 |
| Reviewer | claude-qa + claude-security + Owner sign-off (PROTOCOL §7) |
| File locks | `backend/crates/tenancy/**`, `backend/crates/audit/**` (new); creates EMPTY member crates `access` and `identity` too, so later cards need no `backend/Cargo.toml` lock; `backend/Cargo.toml` (members), `backend/bins/api/src/routes.rs`, `backend/bins/api/src/middleware.rs`, `backend/bins/api/src/openapi.rs`, `contracts/openapi.yaml` — hot spots, held by this card while ACTIVE |
| Created | 2026-12-11 (claude-orch; Owner chose to start Phase 2 locally while the Phase 1 gate waits on AWS) |

## Goal
Layer-1 crates per module-boundaries: `current_settings()`, `is_enabled(flag)`, `audit::record(actor, action, entity, before, after)`.

Sources: spec `ai-workspace/specs/platform-core.md`, plan `ai-workspace/phases/PHASE2_PLATFORM_CORE.md`, `architecture/domain-model.md` §1, `architecture/module-boundaries.md` (layer 1), ADR-0002 (RLS), ADR-0013 (field encryption), threat model T-0040.

## Acceptance criteria
- [ ] Company profile, legal entities CRUD, settings read/update (typed, spec §7 keys with defaults), feature flags read
- [ ] Every mutation writes an audit event with before/after in the same transaction (spec §10)
- [ ] Audit log read API with filters actor/entity/date, paginated
- [ ] Permission checks call the `access` interface (stub trait until T-0094 lands; no UI-only security)
- [ ] OpenAPI updated; contract check green; unit + DB integration tests; clippy -D warnings
- [ ] All T-0040 threat model `ai-workspace/reports/security/2026-12-08_1500_T-0040_threat-model-platform-core.md` §3 ACs under D2.5 apply (AC-A1–A7; AC-A2: a forced audit failure rolls back the mutation)
- [ ] Permission checks call the `access` trait behind a deny-all default; the trait itself is defined by T-0094 (serial: T-0094 starts after this card merges)
- [ ] Until wave 2 alerts/outbox exist, a security alert = an audit row with category `security_alert`
- [ ] CI green on the PR head; owner + second-owner sign-offs per team/OWNERSHIP.md
- [ ] Synthetic data only; nothing applied to AWS

## Log
- 2026-12-11 claude-orch: card created
- 2026-12-11 claude-orch: applied claude-qa PR #169 review F1–F7 + minors and claude-security T-0040 notes (#169 comments)
