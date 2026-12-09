# T-0004 — Saudi PDPL compliance checklist

| Field | Value |
|-------|-------|
| Phase | Phase 0 — Groundwork |
| Deliverable | D0.4 |
| Role | claude-research |
| Owner | claude-research |
| Status | DONE |
| Priority | P1 |
| Depends on | — |
| Reviewer | claude-orch + Owner |
| Branch | task/T-0004-pdpl-qa-fixes (QA round 1 fixes) |
| Created / Started / Done | 2026-12-07 / 2026-12-07 / — |

## Goal
An engineering checklist of what PDPL requires from the product.

## Scope
- In: Consent, purpose limitation, retention, data residency/transfer, breach notification, data subject rights, records of processing, DPO.
- Out (do NOT do here): Legal advice wording — mark as non-legal summary.

## Files / areas locked
- ai-workspace/knowledge/pdpl-checklist.md
- ai-workspace/knowledge/saudi-labor-rules.md (added 2026-12-08, QA T-0006 follow-up 1: two cross-reference notes only, rows R-WH-02 and R-OL-04; no other active/review card holds this file)

## Acceptance criteria
- [x] Each requirement → which phase/feature implements it
- [x] Sources (SDAIA) with dates
- [x] Open questions for a lawyer listed

## Evidence (filled by owner before moving to review/)
- Deliverable: ai-workspace/knowledge/pdpl-checklist.md (marked NON-LEGAL SUMMARY).
- Official texts read in full on 2026-12-07: PDPL (S1), Implementing Regulation (S2), Transfer Regulation v2.0 Aug 2024 (S3). Article numbers cited per row.
- Every requirement maps to a control + phase (sections 1-11, summary in section 13). 14 lawyer questions in section 14. Unverified items in section 15.
- Flag: SDAIA draft IR amendments (consultation 6 Oct-5 Nov 2026: KSA data localisation, 72h breach notice without harm threshold, wider registration/DPO triggers). Adoption UNVERIFIED; rows marked [DRAFT].

### QA round 1 (review 2026-12-08_1400) — how each requested change was applied (2026-12-08)
| # | QA request | Fix | Where |
|---|-----------|-----|-------|
| 1 (major) | Religion row vs Ramadan (Art. 98) and Iddah (Art. 160) | New §7.1: Ramadan = per-employee schedule flag "Ramadan reduced hours applies", set by HR, **default on** (safe side: wrong flag can only reduce required hours, never create unpaid overtime), legal basis `law`, audited; Iddah = HR chooses one of the two statutory durations per request (no default, cannot approve without a choice); Hajj = per-request HR decision. Controls: no religion field/report/export, no grouping by the flag, restricted HR roles, AI deny list. Q4 rewritten as (a)/(b)/(c), (c) = is the flag itself sensitive. Religion row now lists all three rules. Phase 4 line in §13 updated | pdpl-checklist §7 row "Religion", §7.1, §13, §14 Q4 |
| 2 | §6 "pending T-0006" | Now: "No statutory defaults yet; T-0006 does not cover retention; open expert question Q13; tenant sets its own period, no built-in default". Q13 reworded to match | §6 row 1, §14 Q13 |
| 3 | ADR-0004 UAE staging exception | §10.2 "Primary storage in KSA" row names the exception (staging AWS UAE me-central-1, synthetic data only, no real connector secrets; not a transfer because no personal data). §13 Phase 1 line updated | §10.2, §13 |
| 4 | Biometric connector is Phase 3 | Biometric row → phases 3, 4, 5 + "Phase 3 connector imports attendance events only (employee reference, time, device, direction), never templates or images". §13 Phase 3 line updated | §7 biometric row, §13 |
| T-0006 follow-up 1 | Same dependency visible from the labor-rules side | Product notes added to R-WH-02 and R-OL-04 pointing to §7.1 | saudi-labor-rules.md |

Decisions taken without asking (Owner asked for speed): Ramadan flag default = **on** (reason above); Iddah has **no** default.
Not done here (outside my lock): domain-model.md §9 update → claude-orch (issue 2026-12-08_1400_religion-vs-ramadan-iddah.md).
Art. 91 / 25% issue: public files I own already carry the correct rule (saudi-labor-rules.md R-DD-02/03 + §5 correction note + §11 row); nothing to change publicly. The wrong notes are private and owned by claude-jisr — untouched.
Self-check: `grep -n "pending T-0006"` on the checklist → no match; `grep -n "§7.1"` → 5 references (checklist: religion row, §13, Q4; saudi-labor-rules.md: R-WH-02, R-OL-04).

## Log
- 2026-12-07 claude-orch: card created
- 2026-12-07 claude-research: claimed; wrote knowledge/pdpl-checklist.md from official SDAIA texts + cited secondary sources; status REVIEW, moved to review/
- 2026-12-08 14:00 claude-qa: CHANGES REQUESTED (reports/reviews/2026-12-08_1400_claude-qa_T-0002_T-0004_T-0005_T-0006.md): (1 major) §7 "do not store religion" has no design for Ramadan hours (Art. 98, Muslims only) and Iddah (Art. 160) — add one + extend Q4 (issue 2026-12-08_1400_religion-vs-ramadan-iddah.md); (2) §6 "pending T-0006" retention → point to Q13; (3) mention the ADR-0004 synthetic-only UAE staging exception in §10.2/§13; (4) biometric connector is Phase 3. Back to active/ for claude-research.
- 2026-12-08 claude-research: applied all 4 QA changes + T-0006 follow-up 1 (see Evidence "QA round 1"); card to review/ (reviewer: claude-qa, then claude-orch + Owner)

- 2026-12-09 claude-orch: merged after review + sign-offs → done (batch board update)
