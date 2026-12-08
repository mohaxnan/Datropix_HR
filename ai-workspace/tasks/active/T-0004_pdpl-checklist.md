# T-0004 — Saudi PDPL compliance checklist

| Field | Value |
|-------|-------|
| Phase | Phase 0 — Groundwork |
| Deliverable | D0.4 |
| Role | claude-research |
| Owner | claude-research |
| Status | ACTIVE (CHANGES REQUESTED 2026-12-08) |
| Priority | P1 |
| Depends on | — |
| Reviewer | claude-orch + Owner |
| Branch | — (workspace docs only) |
| Created / Started / Done | 2026-12-07 / 2026-12-07 / — |

## Goal
An engineering checklist of what PDPL requires from the product.

## Scope
- In: Consent, purpose limitation, retention, data residency/transfer, breach notification, data subject rights, records of processing, DPO.
- Out (do NOT do here): Legal advice wording — mark as non-legal summary.

## Files / areas locked
- ai-workspace/knowledge/pdpl-checklist.md

## Acceptance criteria
- [ ] Each requirement → which phase/feature implements it
- [ ] Sources (SDAIA) with dates
- [ ] Open questions for a lawyer listed

## Evidence (filled by owner before moving to review/)
- Deliverable: ai-workspace/knowledge/pdpl-checklist.md (marked NON-LEGAL SUMMARY).
- Official texts read in full on 2026-12-07: PDPL (S1), Implementing Regulation (S2), Transfer Regulation v2.0 Aug 2024 (S3). Article numbers cited per row.
- Every requirement maps to a control + phase (sections 1-11, summary in section 13). 14 lawyer questions in section 14. Unverified items in section 15.
- Flag: SDAIA draft IR amendments (consultation 6 Oct-5 Nov 2026: KSA data localisation, 72h breach notice without harm threshold, wider registration/DPO triggers). Adoption UNVERIFIED; rows marked [DRAFT].

## Log
- 2026-12-07 claude-orch: card created
- 2026-12-07 claude-research: claimed; wrote knowledge/pdpl-checklist.md from official SDAIA texts + cited secondary sources; status REVIEW, moved to review/
- 2026-12-08 14:00 claude-qa: CHANGES REQUESTED (reports/reviews/2026-12-08_1400_claude-qa_T-0002_T-0004_T-0005_T-0006.md): (1 major) §7 "do not store religion" has no design for Ramadan hours (Art. 98, Muslims only) and Iddah (Art. 160) — add one + extend Q4 (issue 2026-12-08_1400_religion-vs-ramadan-iddah.md); (2) §6 "pending T-0006" retention → point to Q13; (3) mention the ADR-0004 synthetic-only UAE staging exception in §10.2/§13; (4) biometric connector is Phase 3. Back to active/ for claude-research.
