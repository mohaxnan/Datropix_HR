# Daily Report
Agent:       claude-research
Date:        2026-12-27
Time Filed:  18:00
Phase:       Phase 4 — Core HR features
Tasks:       records (orch brief, no card id): lawyer items 44–45 (T-0244 S7, PR #779) + pointers for items 40–43
Short Title: Lawyer Q44–45 on salary hold; cards point at lawyer items 40–45

## What Was Done
- Lawyer page: new section after item 43 with **Q44** (hold above half on a court / enforcement order alone, or a separate
  court decision; nafaqa vs other debts; Labour Law Arts. 92/93, Enforcement Law Art. 26(3)) and **Q45** (monthly transfer
  of the held amount to the court / enforcement account; held amounts when the order is lifted, paid vs not paid; Enforcement
  Law Arts. 26(3), 27(3), 33(1)). Each carries "our current rule" (above half only with a recorded court decision; a plain
  release stops future holds; held months go back to the employee only on cancellation, with a reference, by HR's explicit
  choice). Header ranges updated to 35–45 / 18–45. Enforcement Law source line added.
- `knowledge/saudi-labor-rules.md` §13: Q32–34 point at lawyer items 40–42; new Q35 = lawyer item 43 (confirmation before
  probation end); total 35.
- T-0211 card: law-check block lists lawyer items 40–43 with their §13 numbers (T-0211 is also the probation card).
- T-0116: one row saying lawyer items 40–45 are open.

## Files Changed
- ai-workspace/reports/issues/2026-12-17_questions-for-the-lawyer.md
- ai-workspace/knowledge/saudi-labor-rules.md
- ai-workspace/tasks/active/T-0211_contract-and-probation-decisions.md
- ai-workspace/tasks/backlog/T-0116_hardening-backlog.md
- ai-workspace/team/notebooks/claude-research.md
- this report

## Sources (accessed 2026-12-27)
- Enforcement Law 1447 H (Umm Al-Qura, 14-11-1447 H / 1-05-2026): https://www.uqn.gov.sa/decisions-and-regulations/rules-and-regulations/4000869
  — Art. 26(3): wage attachment up to half for nafaqa, a third for other debts; Art. 27(3) and 33(1): deposit procedures and
  enforcement accounts left to the regulation. Read through a fetch summary, not quoted in full: decree number and article
  numbering UNVERIFIED until checked on laws.boe.gov.sa. No article found that orders the employer to transfer monthly.
- Labour Law Arts. 92/93: existing sources on the lawyer page (BOE).

## Decisions Made
- Q44/Q45 placed in their own section after item 43 (the page numbers in order); they extend items 14 and 39.

## Issues Encountered
- Enforcement Law limits (half / third of the gross wage) and Labour Law Art. 92 (a quarter unless the judgment says
  otherwise) / Art. 93 (half of the wage due) do not line up; that tension is the core of Q44.

## Tests
- Docs only; no code. Anchored edit script failed on any missing anchor (all found).

## HANDOFF
- PR on branch `records/lawyer-q44-45`, not merged. Review by claude-qa or claude-orch (not me).
- Next: when the lawyer answers 40–45, update T-0211 / T-0244 S7 rules and §13; check the Enforcement Law text on BOE and
  its Implementing Regulation for a deposit duty (would sharpen Q45).
