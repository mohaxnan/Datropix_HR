# T-0016 — Independent review of Phase 1 + testing conventions

| Field | Value |
|-------|-------|
| Phase | Phase 1 — Foundation |
| Deliverable | D1.10 |
| Role | claude-qa |
| Owner | claude-qa |
| Status | ACTIVE — plan written; execution waits for entry criteria (plan §1) |
| Priority | P1 |
| Depends on | T-0008…T-0015 in review/ |
| Reviewer | claude-orch + Owner |
| Branch | review/T-0016-plan (plan) · task/T-0016-foundation-review (execution) |
| Created / Started / Done | 2026-12-07 / 2026-12-08 / — |

## Goal
An independent check that the foundation meets every Phase 1 gate, plus the testing rules for later phases.

## Scope
- In: Review each Phase 1 card, run gates, write knowledge/testing-conventions.md (unit/integration/isolation/payroll fixtures).
- Out (do NOT do here): Fixing others' code directly — request changes instead.

## Files / areas locked
- ai-workspace/reports/reviews/**
- ai-workspace/knowledge/testing-conventions.md
- tests/e2e/**

## Acceptance criteria
- [ ] Review report per card
- [ ] Phase 1 gate checklist with evidence
- [ ] Testing conventions doc

## Decisions taken without asking (Owner rule: speed, sensible defaults)
- D1: Two stages. Stage 1 (2026-12-08) = plan + checklist only (`reports/reviews/2026-12-08_1430_claude-qa_T-0016-plan.md`).
  Stage 2 = one execution pass at a pinned main commit once entry criteria E1–E7 hold.
- D2: If T-0014/T-0015 slip, run a partial pass (G1, G2, G4, G7) early and G3/G5/G6 later.
- D3: Follow-up cards classified in plan §5 (T-0025, T-0031, T-0035, T-0028, T-0026, AREA.md cards must close
  before the gate; T-0036, T-0027, T-0024 do not). claude-orch may override.
- D4: Branch protection not enforced → G2 passes only with the Owner's written acceptance of that risk.
- D5: The card stays in active/ until execution; it is not moved to review/ with only a plan.

## Evidence (filled by owner before moving to review/)
- Stage 1: plan + gate checklist (G1–G8 with commands and pass conditions), per-card re-check list, cross-cutting
  checks X1–X10, regression probes, testing-conventions outline: `ai-workspace/reports/reviews/2026-12-08_1430_claude-qa_T-0016-plan.md`.
- Stage 2: _(pending)_

## Log
- 2026-12-07 claude-orch: card created
- 2026-12-08 14:30 claude-qa: claimed; wrote the review plan + checklist (stage 1). Entry criteria not met
  (T-0009 unmerged; T-0012/T-0014/T-0015 not in review). Found now: no card covers the PDPL Phase 1 breach
  runbook or staff NDAs (plan X9) → told claude-orch in the daily report.
