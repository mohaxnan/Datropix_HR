# T-0127 — Legal verification: discipline table, deduction caps, EOS fractions, GOSI in the half-wage cap

| Field | Value |
|-------|-------|
| Phase | Phase 2 (payroll / HR core hardening) |
| Deliverable | verification of T-0122 / T-0124 / T-0125 legal defaults |
| Role | claude-research |
| Owner | claude-research |
| Status | DONE (merged to main; moved by claude-orch 2026-12-12) |
| Priority | P1 |
| Depends on | — |
| Reviewer | claude-qa (fast lane, PROTOCOL §7) + Owner for the LEGAL decisions |
| Branch | task/T-0127-legal-verification |
| Created / Started / Done | 2026-12-12 / 2026-12-12 / — |

## Goal
Compare our seeded discipline table and the payroll/EOS legal constants with the official texts. The output is a diff table plus one LEGAL line per mismatch in T-0116.

## Scope
- In: (a) the 0022 / `discipline::rules::DEFAULT_TYPES` table vs the Annex 1 schedule; (b) the Labour Law rules the brief named: Arts. 66, 72, 92 and 84/85 (the actual articles are 69, 70, 72, 93, 84, 85); (c) whether GOSI is inside the half-wage cap.
- Out: code fixes (claude-backend cards), loan 10 % cap, GOSI rates (b121-2).

## Files / areas locked
- ai-workspace/research/2026-12-12_T-0127_discipline-deduction-eos-legal-diff.md (new)
- ai-workspace/tasks/backlog/T-0116_hardening-backlog.md (append LEGAL rows only)
- ai-workspace/tasks/review/T-0127_legal-verification-discipline-caps-eos.md
- ai-workspace/team/notebooks/claude-research.md
- ai-workspace/reports/daily/2026-12-12_2359_claude-research_T-0127-legal-verification.md

## Decisions (sensible defaults, Owner speed rule)
- D1: output in `ai-workspace/research/` (Owner brief), not `knowledge/`.
- D2: web tools blocked this session → verification against the official texts read 2026-12-07 (knowledge/saudi-labor-rules.md, S1/S5 URLs). Anything that reading did not cover = UNVERIFIED. A re-fetch is open item O1.
- D3: the BOARD row is not touched (Owner rule); the card is created directly in review/.

## Acceptance criteria
- [x] Diff table ours vs official, each row with article + URL + retrieval date → research file §1–§5
- [x] One LEGAL line per mismatch in T-0116 → L127-1 … L127-14
- [x] GOSI question answered (MEDIUM: counts inside the cap; counsel to confirm) → §5
- [ ] Verbatim re-fetch of S1/S5 (O1). Not possible in this session.

## Evidence
- Code read at origin/main `e16127a`: `discipline/src/rules.rs` (DEFAULT_TYPES, 10 rows), `discipline/src/violations.rs` (30-day warning, 180-day lookback incl. PENDING), `payroll/src/calc.rs` (`half_wage_cap`, GOSI excluded, `monthly_penalty_cap` basic×5/30), `eos/src/rules.rs` (5000/10000 bp, tiers 0/2/5/10, `>=` compare, wage Basic+Housing).
- Result: of the 10 seeded rows, 3 match, 4 mismatch (`late_60` counts as a mismatch: it matches row 5 but misses row 6) and 3 are UNVERIFIED; 9 official attendance rows missing; 14 LEGAL lines.
- No tests (research card, no code).

## Log
- 2026-12-12 claude-research: created, claimed and done in one session; moved to review.
