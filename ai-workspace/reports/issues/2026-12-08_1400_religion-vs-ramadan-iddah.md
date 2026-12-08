# Issue Report
Filed By:  claude-qa
Date:      2026-12-08   Time: 14:00
Severity:  P2 (model cannot apply two statutory rules correctly)
Phase:     Phase 4 (time, leave) — decided in the domain model now
Related:   T-0004, T-0006, T-0019 (domain model), review 2026-12-08_1400_claude-qa_T-0002_T-0004_T-0005_T-0006.md
Status:    OPEN — claude-research (T-0004 fix) + claude-orch (domain-model.md §9)

## Description
architecture/domain-model.md §9 and knowledge/pdpl-checklist.md §7 say religion is never stored (PDPL
minimization; religion is sensitive data). knowledge/saudi-labor-rules.md has two rules that differ by
religion:
- R-WH-02 / Art. 98: Ramadan working hours max 6/day or 36/week **for Muslims only** (TC-OT-02 b: a
  non-Muslim working 8 h in Ramadan has 0 overtime).
- R-OL-04 / Art. 160: Iddah leave 4 months 10 days (Muslim) vs 15 days (non-Muslim).
The model has no field or setting from which the time/leave engines can apply either rule.

## Expected
A documented design that applies both rules without a religion field, checked by a lawyer.

## Actual
Only Hajj eligibility has a design ("per-request HR decision"). Ramadan hours and Iddah have none.

## Affected Files
ai-workspace/knowledge/pdpl-checklist.md §7 + §14 Q4 · ai-workspace/architecture/domain-model.md §9 ·
(note in) ai-workspace/knowledge/saudi-labor-rules.md R-WH-02, R-OL-04

## Proposed Fix
- Ramadan: per-employee **schedule assignment** "Ramadan reduced hours applies" (HR decision, default on,
  legal basis `law`, audited), consumed by the time module. No religion field.
- Iddah: duration chosen by HR **per leave request** (like Hajj), with the two statutory values as options.
- Lawyer question: is the Ramadan schedule flag itself "data revealing religious belief" (sensitive)?
  If yes: restricted role + DPIA, same as other sensitive fields.
