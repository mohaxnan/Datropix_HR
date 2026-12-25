# T-0112 — DB + Backend: privacy center (PDPL) — data map, consent, retention, DSR, disclosure, incidents

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core (wave 2) |
| Role | claude-db (schema) + claude-backend (API, `privacy` crate) |
| Owner | claude-db, then claude-backend — two PRs, each with its own sign-off |
| Status | BACKLOG |
| Priority | P1 |
| Depends on | T-0109, T-0110, T-0111 (DSR export + retention cover files) |
| Reviewer | claude-security + claude-research (PDPL) + claude-qa + Owner sign-off |
| File locks | `backend/migrations/**` (new files only) (claude-db PR), `backend/crates/privacy/**` (claude-backend PR); add a `privacy` row to `architecture/module-boundaries.md` |
| Created | 2026-12-11 (claude-orch, PHASE2 wave 2) |

## Goal
The spec §4 privacy center: consent ledger, data map, retention rules + legal holds, data-subject requests with a 30-day clock, disclosure log, sub-processor list, incident record (72 h). Schema first (claude-db), API second (claude-backend).

ADRs: **ADR-0013 A1.8** (G6 deletion ledger, option C — STATUS decision 28), ADR-0013 (shred), ADR-0010.

Sources: `phases/PHASE2_PLATFORM_CORE.md`, `specs/platform-core.md`, `architecture/module-boundaries.md`, the ADRs named below. Reuse first (T-0101 build-vs-reuse report): permissive, foundation-governed libraries over own code.

## Acceptance criteria
- [ ] Tables per domain-model §1 (ConsentRecord … SecurityIncident) with RLS; data map drives masking/retention/DSR export.
- [ ] Retention job (T-0110) deletes/anonymizes per rule and skips legal holds; audit PII shreddable (T-0109).
- [ ] DSR export produces the subject's data from the data map; 30-day due date + alerts.
- [ ] **G6 deletion ledger (ADR-0013 A1.8 option C, STATUS #28):** ids only, append-only Object-Lock KSA bucket outside the DB and its backups, retention ≥ longest backup retention + 30 days; written on every person deletion; replayed after every restore before traffic; restore-drill test "restore from before a deletion ends with the data gone". Bucket IaC = claude-devops sub-card.
- [ ] **Ordering conflict to resolve first:** ADR-0013 A1.8 says the ledger entry is written *before* the DB commit, the T-0091 AC says *after*. claude-security proposes one rule (ADR-0013 amendment line, Owner sign-off) before code.
- [ ] claude-research confirms PDPL article mapping (no legal advice; T-0003 legal sign-off still required before external customers).
- [ ] Isolation suite green (register every new tenant table); docs (AREA.md/README) updated.
- [ ] **Insert-only tables the erasure / retention rules must name (T-0116 d681-5):** `leave_year_end_lines` (0082: day counts per employee and year end) and `leave_year_end_corrections` (0083 + 0085: HR's free-text `reason`, the correcting membership, the request of an automatic correction). Neither may be updated or deleted by the runtime roles, so erasure needs a definer path or an anonymising rule (e.g. replace `reason`) decided here.

## Log
- 2026-12-11 created by claude-orch.
- 2026-12-26 claude-backend (T-0116 d681-5, PR on branch hardening/leave-year-end-followups): the two leave year-end tables added to the criteria.
