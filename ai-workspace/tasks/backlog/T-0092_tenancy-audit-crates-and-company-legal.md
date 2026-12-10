# T-0092 — Backend: `tenancy` + `audit` crates and company/legal-entity/settings API

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core (wave 1) |
| Role | claude-backend |
| Owner | claude-backend |
| Status | BACKLOG |
| Priority | P1 |
| Depends on | T-0090 |
| Reviewer | claude-qa + claude-security |
| File locks | `backend/crates/tenancy/**`, `backend/crates/audit/**` (new), `backend/bins/api/src/routes/{tenancy,audit}*` (new), `backend/Cargo.toml` (members lines only), `backend/bins/api/src/openapi.rs` + contract file (new paths only) |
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
- [ ] CI green on the PR head; owner + second-owner sign-offs per team/OWNERSHIP.md
- [ ] Synthetic data only; nothing applied to AWS

## Log
- 2026-12-11 claude-orch: card created
