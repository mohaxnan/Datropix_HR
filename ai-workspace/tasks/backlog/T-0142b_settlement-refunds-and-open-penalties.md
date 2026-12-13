# T-0142b — Final settlement: owed disciplinary refunds (exactly once) and open penalties as notes

| Field | Value |
|-------|-------|
| Phase | Phase 2/4 — built locally (Owner exception #26) |
| Deliverable | Follow-up of T-0142 / T-0140 (orch addition b of the violations review) |
| Role | claude-backend (+ claude-db for the migration) |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P1 |
| Depends on | T-0140 (refund carried with reason NO_CONTRACT), T-0142 |
| Reviewer | claude-qa |
| Branch | task/T-0142b-settlement-refunds |
| Created / Started / Done | 2026-12-13 / — / — |

## Goal
An employee who leaves gets an owed DISCIPLINARY_REFUND in his end-of-service settlement — exactly once
across payroll and settlement — and the settlement preparer sees open objections / undeducted penalties
as a note; nothing is deducted silently.

## Why not in T-0140
Exactly-once needs the settlement to HOLD the refund like a payroll run does (`refund_run_id`): a new
nullable `refund_settlement_id` on `discipline_objections` (migration, composite FK, isolation probe),
`hold_refunds`/`confirm` for settlements, a settlement field (or line in `calculation`) and its
recalculate/cancel release. That is more than a small change (T-0140 D14).

## Scope
- In: migration (claude-db), `discipline::payroll`-like hold/release/confirm for settlements, eos
  settlement calculate/recalculate/cancel/confirm, warnings `OPEN_OBJECTION` / `PENALTY_NOT_DEDUCTED`
  as notes, DB tests (refund paid once: in payroll OR settlement, never both).
- Out: any change to penalty or EOS legal rules.

## Acceptance criteria
- [ ] Owed refund appears in the settlement and is marked refunded at confirmation; a payroll run then
      no longer pays it (and the reverse)
- [ ] Open objection / undeducted penalty → note on the settlement, no deduction
- [ ] DB tests + isolation probe for the new FK
