# T-0055 — Staff / contractor NDA template (PDPL checklist §13, Phase 1)

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-research |
| Owner | claude-research |
| Status | DONE (claude-qa APPROVED + merged 2026-12-09; review: reports/reviews/2026-12-09_2110_claude-qa_batch-47-49-50-52-53-54.md) |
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
- [x] One template file in Arabic + English with matching clause numbers; Arabic prevails
- [x] Covers PDPL duties (minimization, no transfer abroad without permission, sensitive data, breach report, DSR forwarding), data return/deletion + certificate, duration (survives the end; personal data no time limit), governing law KSA
- [x] "Who signs and when" list with roles only — no names, no real personal data
- [x] Marked DRAFT for the lawyer (T-0003); no legal-advice claim; open questions listed for T-0003
- [x] Every legal fact has a source URL + access date; unsure items marked UNVERIFIED
- [x] Nothing private: no pilot-company or third-party-system detail (public repo is fine for a generic template)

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
- File: `ai-workspace/knowledge/staff-nda-template.md` — §2 who signs (9 roles, incl. "not this NDA" rows
  for vendors/DPA, customer staff, AI agents), §3 Arabic text (11 clauses + Part C + Annex 1 certificate),
  §4 English text (same numbering), §5 sources S1–S6 with access dates, §6 lawyer questions N1–N7, §7 not verified.
- AC1/AC2: clause map 1–11 identical in §3 and §4; PDPL duties = clause 3.1–3.6; return/deletion = 7 + Annex 1;
  duration = 6.2; governing law = 10.1; Arabic prevails = 10.3.
- AC3: grep for names/e-mails/10-digit IDs/IBANs/third-party names in the template → 0 matches; all parties are `[placeholders]`.
- AC5: PDPL Art 41 (S1 via checklist + S2), controller duty (S3), Labor Law Art 65(6) (S4, numbering UNVERIFIED → N6),
  Art 83 non-compete (S5, S6). Secondary sources flagged as "not read in full".
- AC6: generic template only; nothing written to the private repo (D2).
- No code → no tests; CI for docs-only change expected green (private-paths guard: no private path used).
- Lawyer questions N1–N7 to be added to T-0003 (private card) by whoever runs T-0003 — not edited here (outside locks).

## Log
- 2026-12-08 claude-orch: card number assigned (T-0016 F7)
- 2026-12-08 claude-research: card written, claimed, branch `task/T-0055-staff-nda` from origin/main
- 2026-12-08 claude-research: template + who-signs list written, evidence filled → REVIEW (claude-orch + Owner; lawyer via T-0003)
