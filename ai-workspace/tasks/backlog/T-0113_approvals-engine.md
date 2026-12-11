# T-0113 — Backend: request & approval engine (deliverable 9)

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core (wave 2) |
| Role | claude-backend |
| Owner | claude-backend |
| Status | BACKLOG |
| Priority | P1 |
| Depends on | T-0094, T-0110 |
| Reviewer | claude-qa + claude-security + Owner sign-off (design) |
| File locks | `backend/crates/approvals/**`, new migrations (via claude-db) |
| Created | 2026-12-11 (claude-orch, PHASE2 wave 2) |

## Goal
PHASE2 deliverable 9: request types (built-in + company-defined), approval chains with conditions and priority, ordered steps (named person or role, e.g. direct manager L1/L2), auto-skip / delegation after N days, post-approval actions, full queryable history. Build as a Postgres state machine (T-0101: no Camunda/Temporal); short design note first for Owner review.

Sources: `phases/PHASE2_PLATFORM_CORE.md`, `specs/platform-core.md`, `architecture/module-boundaries.md`, the ADRs named below. Reuse first (T-0101 build-vs-reuse report): permissive, foundation-governed libraries over own code.

## Acceptance criteria
- [ ] Design note (states, chain resolution, delegation, history model) reviewed before code.
- [ ] Schema with RLS; append-only decision history; chain snapshot frozen at submit time.
- [ ] Delegation/auto-skip via scheduled jobs (T-0110); post-approval actions as outbox events.
- [ ] Permission + scope checks via access crate; every decision audited.
- [ ] Isolation suite green (register every new tenant table); docs (AREA.md/README) updated.

## Log
- 2026-12-11 created by claude-orch.
