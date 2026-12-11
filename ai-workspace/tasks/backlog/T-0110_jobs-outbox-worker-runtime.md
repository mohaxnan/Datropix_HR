# T-0110 — Backend: jobs + outbox crate and worker runtime (ADR-0010)

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core (wave 2) |
| Role | claude-backend |
| Owner | claude-backend |
| Status | BACKLOG |
| Priority | P1 |
| Depends on | T-0092 |
| Reviewer | claude-qa + claude-security + Owner sign-off (new RLS tables, PROTOCOL §7) |
| File locks | `backend/crates/jobs/**`, `backend/bins/worker/**`, `backend/migrations/**` (new files only) |
| Created | 2026-12-11 (claude-orch, PHASE2 wave 2) |

## Goal
Typed jobs API over the existing jobs table and `jobs_claim` door: enqueue in the same transaction, claim with SKIP LOCKED, retries with backoff for internal jobs, dead-letter, scheduled jobs, outbox for domain events, and the external-write rules of ADR-0010 (no auto-retry, idempotency key, OUTCOME_UNKNOWN).

ADRs: **ADR-0010**, ADR-0002 A1.3.

Sources: `phases/PHASE2_PLATFORM_CORE.md`, `specs/platform-core.md`, `architecture/module-boundaries.md`, the ADRs named below. Reuse first (T-0101 build-vs-reuse report): permissive, foundation-governed libraries over own code.

## Acceptance criteria
- [ ] Enqueue-in-transaction API; worker loop with graceful shutdown; per-tenant context set per job (ADR-0002 A1.3).
- [ ] Retry/backoff + dead-letter for internal jobs; external-write jobs run at most once automatically, OUTCOME_UNKNOWN + read-back hook.
- [ ] Scheduled (cron-like) jobs; outbox table + publisher.
- [ ] T-0093 event-feed job can run on it (coordinate with claude-backend T-0093 part 2).
- [ ] Isolation suite green (register every new tenant table); docs (AREA.md/README) updated.

## Log
- 2026-12-11 created by claude-orch.
