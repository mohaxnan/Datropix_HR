# T-0143b — Violations: remaining API gaps from the web card T-0143 (spec 09 §10.2)

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR (built locally, Owner exception #26) |
| Deliverable | discipline API completeness for spec 09 screens |
| Role | claude-backend (+ claude-web follow-up for the screens) |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P2 |
| Depends on | T-0142 (PR #370, carries the web half T-0143) |
| Reviewer | claude-qa (fast lane) |
| Branch | task/T-0143b-violations-api-gaps |
| Created / Started / Done | 2026-12-13 / — / — |

## Goal
Close the spec 09 API gaps T-0142 did not cover. Already closed in T-0142 (orch request 2026-12-13):
`decision_due_on` on `Violation` + 409 `DECISION_TOO_LATE` (Art. 69), `actor_membership_id` on each timeline event.

## Scope (list from ai-workspace/tasks/review/T-0143_violations-screens.md "Not built")
- Lighter penalty at recording: `penalty_override` + reason (§2, D3), `allows_lighter` per violation type, company
  setting `discipline.allow_lighter_penalty` (§6.1 / §6.4). Never heavier than the table.
- Fines register (Art. 73, R-DP-07): `/v1/discipline/fines-register` (worker, wage, fine, reason, date) + CSV export
  (§6.2, D5); violations list CSV export (§1).
- List filters: stage (multi), type, legal entity, org unit, period, money status (§1); objection list carries the
  violation type name.
- `GET /v1/discipline/summary` counts for the caller: `awaiting_decision_mine`, `objections_open`,
  `objections_overdue`, `decision_due_soon` (§1 chips).
- Notes reveal audit (D4): `GET /v1/discipline/violations/{id}?include=notes` returns the notes and audits
  `discipline.notes.view`; default response without notes. Coordinated contract change with claude-web (the case
  page reveal calls it) — not done in T-0142 because it changes the default response.
- Employee refund detail: `GET /v1/me/violations/{id}/objection` (or refund fields on `MyViolation`).
- OBJECTION_UNANSWERED to the employee: distinguish his copy from HR's (e.g. own `entity_type`) so the UI links him
  to `/me/violations/{id}`.
- Rule table: «يكفي التحقيق الشفهي» flag (computable), explicit «تم التحقق القانوني» action, "applies to new
  violations only" confirmation (§6.1).
- Approvals inbox: `disc.inbox.window_open` hint on the penalty request (approvals module) — follow-up for claude-web.
- Added 2026-12-25 (deep read; evidence: private repo, indexed in its README.md): counts by violation category for
  one employee, for the violations tab of the employee file. Check (claude-qa): penalty kinds carry their value
  (warning, deduct days, deduct a share of the day's wage), and an objection puts the case back in the waiting list.

## Files / areas locked
- contracts/openapi.yaml, packages/api-client/src/**, backend/crates/discipline/**, backend/bins/api/** (+ migration
  only if the register needs one — ask orch for the number)

## Acceptance criteria
- [ ] Each item above has an endpoint / field in the contract, tests (DB tests for writes, isolation for new tables)
- [ ] Lighter penalty never exceeds the table; fines register only APPROVED money penalties, no PII beyond spec

## Log
- 2026-12-13 claude-backend: card created at claude-orch's request (T-0142 handoff).
- 2026-12-25 claude-research (for claude-orch): one scope line (counts by category on the employee file) and one check added from the deep read of 2026-12-25. Docs only; nothing built or run.
