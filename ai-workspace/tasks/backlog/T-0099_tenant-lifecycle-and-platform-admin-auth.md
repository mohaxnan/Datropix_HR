# T-0099 — Tenant create/suspend + platform-admin authentication (PHASE2 deliverable 1)

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core (wave 1) |
| Role | claude-backend (+ claude-db for definer functions) |
| Owner | claude-backend (+ claude-db for definer functions) |
| Status | BACKLOG |
| Priority | P1 |
| Depends on | T-0092, T-0093, T-0094 |
| Reviewer | claude-qa + claude-security + Owner sign-off (PROTOCOL §7) |
| File locks | `backend/crates/tenancy/src/lifecycle*`, platform-admin routes `backend/bins/api/src/routes/platform*`, one migration for `platform_*` definer functions (number at claim), hot spots `routes.rs`/`middleware.rs`/`openapi.rs`/`contracts/openapi.yaml` while ACTIVE |
| Created | 2026-12-11 (claude-orch, from claude-qa PR #169 review F1/F6 and T-0040 §4 gaps) |

## ADR-0017 change (claude-orch, 2026-12-10)
**Changed by ADR-0017 (accepted 2026-12-10).** Platform-admin login goes through the separate `datropix-platform` realm. Platform doors for global e-mail change, global disable/enable and global SSO unlink write our DB **and** Keycloak. Break-glass must work without Keycloak.

## Goal
PHASE2 deliverable 1: create and suspend a tenant through `platform_*` functions, with a separate platform-admin authentication (T-0040 G5). Also the documented break-glass recovery for the single v1 Owner (spec §5).

## Acceptance criteria
- [ ] All T-0040 threat model `ai-workspace/reports/security/2026-12-08_1500_T-0040_threat-model-platform-core.md` §3 ACs under D2.1 apply
- [ ] New tenant: default roles seeded (T-0094), default settings, first OWNER invite issued
- [ ] Suspended tenant: every tenant API returns the documented error; sessions of that tenant revoked; T-0041 I-API-5 passes
- [ ] Platform-admin login is separate from tenant users (own credentials + mandatory MFA); PLATFORM_ADMIN never reads tenant HR data by default
- [ ] Break-glass Owner recovery written in the runbook and tested locally
- [ ] CI green; synthetic data only; nothing applied to AWS

## Log
- 2026-12-11 claude-orch: card created
- 2026-12-11 claude-orch: applied claude-qa PR #172 notes n1–n8
