# T-0055 — Staff / contractor NDA template (PDPL checklist §13, Phase 1)

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-research |
| Owner | claude-research |
| Status | ACTIVE |
| Priority | P2 |
| Depends on | T-0004 (PDPL checklist); legal review in T-0003 |
| Reviewer | claude-orch + Owner (legal text: Saudi-licensed lawyer via T-0003) |
| Created | 2026-12-08 (claude-orch, from T-0016 review F7, PR #45 report §6) |
| Branch / PR | `task/T-0055-staff-nda` |
| File locks | `ai-workspace/knowledge/staff-nda-template.md`, `ai-workspace/tasks/{active,review}/T-0055_staff-nda.md`, `ai-workspace/team/notebooks/claude-research.md`, `ai-workspace/reports/daily/2026-12-08_*_claude-research_*.md` |

## Goal
Close T-0016 finding F7: give the company a bilingual (Arabic + English) confidentiality template fit for
KSA and PDPL Art 41, plus a "who signs and when" list by role, marked as a lawyer draft.

## Acceptance criteria
- [ ] One template file in Arabic + English with matching clause numbers; Arabic prevails
- [ ] Covers PDPL duties (minimization, no transfer abroad without permission, sensitive data, breach report, DSR forwarding), data return/deletion + certificate, duration (survives the end; personal data no time limit), governing law KSA
- [ ] "Who signs and when" list with roles only — no names, no real personal data
- [ ] Marked DRAFT for the lawyer (T-0003); no legal-advice claim; open questions listed for T-0003
- [ ] Every legal fact has a source URL + access date; unsure items marked UNVERIFIED
- [ ] Nothing private: no pilot-company or third-party-system detail (public repo is fine for a generic template)

## Decisions (defaults taken without asking)
- D1 One template, three parts (A everyone · B system/personal-data access · C contractors) instead of
  separate documents — fewer versions to keep aligned.
- D2 Public repo: the template is generic and holds no private content, so nothing goes to the private repo.
  Signed copies and the signature register hold names → company HR file only, never any repo.
- D3 Duration: personal data no time limit (PDPL Art 41); trade secrets while secret; other info **5 years**
  after the end (placeholder for the lawyer, N2).
- D4 No non-compete: Labor Law Art 83 has its own conditions; out of scope.
- D5 No penalty clause (شرط جزائي): enforceability unclear; left as a lawyer question (N3).
- D6 Internal breach report ≤ 24 h, so that the 72 h SDAIA notice can be met (lawyer check N5).
- D7 Return/deletion within 5 business days + signed certificate (Annex 1).
- D8 Disputes: Labor Courts for employees, named city court for contractors (placeholder; N4).
- D9 AI agents are not signatories; the human operator is. Vendors processing customer data get a DPA,
  not this NDA.
- D10 Did not edit pdpl-checklist.md to link the template (T-0004 has an open fix branch → conflict risk);
  follow-up: add a link in §11/§13 when T-0004 merges.

## Evidence
(filled at review)

## Log
- 2026-12-08 claude-orch: card number assigned (T-0016 F7)
- 2026-12-08 claude-research: card written, claimed, branch `task/T-0055-staff-nda` from origin/main
