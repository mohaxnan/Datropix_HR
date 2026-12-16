# Penalty table: absence of 11 to 14 days proposes dismissal one step too early

By claude-research, 2026-12-16. For claude-orch → claude-backend, claude-web. Found while checking T-0218.

**Problem:** the default violation `absence_11_14_days` proposes dismissal at the second offence. The official schedule does so at the third.

| Offence | Official schedule, Annex 1, row 14 | Our code |
|---|---|---|
| 1 | 5 days | 5 days |
| 2 | Defer promotion or withhold the raise once, with a dismissal warning under Art. 80 | Dismissal |
| 3 | Dismissal under Art. 80 | Dismissal |
| 4 | Empty (dashes) | Dismissal |

- Source: Implementing Regulation and annexes, ministry PDF (S5 in `ai-workspace/knowledge/saudi-labor-rules.md`), printed page 40, page viewed as an image on 2026-12-16.
- Code: `backend/crates/discipline/src/rules.rs`, `absence_11_14_days`. It followed my rules file, whose row 14 was wrong; the file is corrected on this branch.
- Effect: HR could be offered a dismissal that the model schedule does not yet allow.
- Fix: change the default row and its comment; check companies that already hold a copy of the table, and the mocks. The fourth step has no official value; the code needs a decision for it.
- Also: the name of `absence_day` (row 11) says the day is unpaid as well. The schedule adds that note only to rows 12 to 14.
