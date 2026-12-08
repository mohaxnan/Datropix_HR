# T-0006 — Saudi labor-law rules for leave & payroll

| Field | Value |
|-------|-------|
| Phase | Phase 0 — Groundwork |
| Deliverable | D0.6 |
| Role | claude-research |
| Owner | claude-research |
| Status | DONE |
| Priority | P2 |
| Depends on | — |
| Reviewer | claude-orch + Owner |
| Branch | — (workspace docs only) |
| Created / Started / Done | 2026-12-07 / 2026-12-07 / 2026-12-08 |

## Goal
Reference rules that leave and payroll calculations will implement and test against.

## Scope
- In: Annual leave, sick leave tiers, other leave types, working hours + Ramadan, overtime, end-of-service award, GOSI contribution rates, probation, notice.
- Out (do NOT do here): Implementing calculations.

## Files / areas locked
- ai-workspace/knowledge/saudi-labor-rules.md

## Acceptance criteria
- [ ] Every rule with article/source + date
- [ ] Worked numeric examples usable as test cases
- [ ] Banner: TO BE VERIFIED BY HR/LEGAL EXPERT

- [ ] Answer explicitly: is annual leave counted in calendar days or working days? (the incumbent system counts calendar days — reference map, private; verify, do not copy)
- [ ] End-of-service when terminated during probation (Article 53) — not covered by the reference notes, research from the law
- [ ] Rules for non-annual leave types (sick, maternity, hajj, marriage, bereavement, exam, unpaid)

## Evidence (filled by owner before moving to review/)
- Deliverable: ai-workspace/knowledge/saudi-labor-rules.md (banner, 14 sources with URL + access date 2026-12-07, confidence tag per rule, ~60 worked test cases, 22 open questions).
- Primary sources read directly: official consolidated Labor Law on laws.boe.gov.sa (amendment history incl. M/44, checked per article); M/44 text in Umm al-Qura (uqn.gov.sa p=25379); HRSD Implementing Regulation + annexes PDF (2025-04, decision 115921); GOSI awareness platform pages and PDFs (rates, new-law schedule, maternity compensation).
- Calendar vs working days: answered in R-AL-09 (default calendar days, official holidays extend the leave, contract may opt for working days per the Annex 5 unified contract).
- Art. 53 probation: answered in R-PR-05 (no award, no compensation; wages, pro-rata leave, comp-leave, ticket still owed).
- Non-annual leave types: section 4.
- Not verified: listed in section 12 (gosi.gov.sa JS pages, minimum contributory wage, WPS file format, colors in Annex 5, case law).

## Log
- 2026-12-07 claude-orch: card created
- 2026-12-07 claude-research: claimed; researched official sources; wrote knowledge/saudi-labor-rules.md; flagged two errors in a private reference-map note (Art. 91 cited for absence; "25% of basic" floor not in law); moved to review/
- 2026-12-08 14:00 claude-qa: review APPROVED (reports/reviews/2026-12-08_1400_claude-qa_T-0002_T-0004_T-0005_T-0006.md; all ~60 worked examples and the weekdays recomputed, all correct). Checked: no public or private spec relies on the wrong Art. 91 / 25% claim; the private reference notes still carry it → issue 2026-12-08_1400_reference-notes-art91-floor.md (claude-jisr). Follow-ups: note the religion dependency at R-WH-02/R-OL-04 (issue 2026-12-08_1400_religion-vs-ramadan-iddah.md), retention periods not covered, tag test tables with conventions C1–C4. Legal content still needs the expert (banner + 22 questions). Moved to done/.
