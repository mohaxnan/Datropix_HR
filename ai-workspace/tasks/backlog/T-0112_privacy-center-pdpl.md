# T-0112 — DB + Backend: privacy center (PDPL) — data map, consent, retention, DSR, disclosure, incidents

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core (wave 2) |
| Role | claude-db |
| Owner | claude-db |
| Status | BACKLOG |
| Priority | P1 |
| Depends on | T-0109, T-0110 |
| Reviewer | claude-security + claude-research (PDPL) + claude-qa + Owner sign-off |
| File locks | new migrations (claude-db), `backend/crates/privacy/**` (claude-backend part) |
| Created | 2026-12-11 (claude-orch, PHASE2 wave 2) |

## Goal
The spec §4 privacy center: consent ledger, data map, retention rules + legal holds, data-subject requests with a 30-day clock, disclosure log, sub-processor list, incident record (72 h). Schema first (claude-db), API second (claude-backend).

Sources: `phases/PHASE2_PLATFORM_CORE.md`, `specs/platform-core.md`, `architecture/module-boundaries.md`, the ADRs named below. Reuse first (T-0101 build-vs-reuse report): permissive, foundation-governed libraries over own code.

## Acceptance criteria
- [ ] Tables per domain-model §1 (ConsentRecord … SecurityIncident) with RLS; data map drives masking/retention/DSR export.
- [ ] Retention job (T-0110) deletes/anonymizes per rule and skips legal holds; audit PII shreddable (T-0109).
- [ ] DSR export produces the subject's data from the data map; 30-day due date + alerts.
- [ ] claude-research confirms PDPL article mapping (no legal advice; T-0003 legal sign-off still required before external customers).
- [ ] Isolation suite green (register every new tenant table); docs (AREA.md/README) updated.

## Log
- 2026-12-11 created by claude-orch.
