# T-0276 — Legal check: a resignation the employer has not answered (Art. 79 bis)

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Requests / end of service |
| Deliverable | A verified answer, with sources and access dates, on deemed acceptance of a resignation and what our resignation request (T-0257 S1) must do about it |
| Role | claude-research |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P1 (blocks any automatic acceptance; blocks nothing that is built today) |
| Depends on | — (reads T-0152 rule R7 and R-EOS-10 in `ai-workspace/knowledge/saudi-labor-rules.md`) |
| Reviewer | claude-qa (never the owner) |
| Branch | task/T-0276-resignation-deemed-acceptance |
| Created / Started / Done | 2026-12-28 / — / — |

## Goal
We know from the official source, with the article text and the date we read it, what happens to a resignation the
employer does not answer, so that the resignation request of T-0257 S1 and the exit case of T-0152 follow the law and
not our reading of it. This card is the legal question only: it builds nothing.

## Background
- Our own rule already says it: R7 of card T-0152 (R-EOS-10 in `ai-workspace/knowledge/saudi-labor-rules.md`,
  Art. 79 bis): a resignation is deemed accepted after 30 days without a reply; the employer may defer acceptance up
  to 60 days by a reasoned written notice given within the 30 days; the worker may withdraw within 7 days unless it
  was already accepted. Confidence there: HIGH on the text, not yet checked against our request flow.
- T-0257 S1 added the employee's own resignation request: it waits for the company's approval chain and, finally
  approved, opens an exit case with the request day as notice date. A request nobody answers waits without end today.
- **No automatic acceptance is built until this card is answered.**

## Questions (each answered with the article, the official source and the access date)
1. The exact period after which an unanswered resignation is deemed accepted, and the day it starts from (the day
   the resignation is submitted, the day the employer receives it, or another day); how the days are counted
   (calendar days, the first and the last day).
2. Whether the final approval in our system counts as the employer's acceptance, and which date counts as the
   acceptance date: the approval moment, the request day, or the last working day the employee proposed.
3. What a deferral needs: who may defer, the form (written, reasoned), the latest day it can be given, the longest
   deferral and the day it is counted from, and whether the worker must be told and how.
4. Withdrawal by the worker: the 7 days and the day they start from; withdrawal before acceptance and after
   acceptance (is the employer's consent needed after it?); what a withdrawal does to a deferral already given.
5. What the employer must be shown before the day of deemed acceptance (the date it falls on, how many days are
   left, the choices he still has), and whether the law or the executive regulation requires any notice to the
   worker when the resignation is deemed accepted.
6. Whether a rejected request in our system is a lawful answer at all, or whether the employer can only accept or
   defer.

7. When notice under Art. 75 is counted for Art. 76, does the day the notice is given count as a notice day?
   T-0152 S2 (#917) does not count it, for either side: given = last working day - notice date, so an employer who
   gives notice on the last working day owes the full 60 days. If the source says otherwise, it becomes a follow-up
   card.

## Scope
- In: the questions above, answered from the official text of the Labor Law as amended and its executive
  regulation (official publication or the ministry's own site), with the Arabic wording quoted where it decides;
  an update of R-EOS-10 and of R7's wording where the source says something else; a short list of what T-0257 and
  T-0152 would have to change, as proposed cards.
- Out (do NOT do here): any code, migration, contract or screen; automatic acceptance itself; the end-of-service
  award of a resignation (R-EOS-04 / R-EOS-05); legal advice beyond the questions.

## Files / areas locked
- `ai-workspace/knowledge/saudi-labor-rules.md` (R-EOS-10 only)
- `ai-workspace/reports/analysis/**` (the answer)
- `ai-workspace/tasks/**` (this card, and the wording of R7 in T-0152 if the source differs)

## Acceptance criteria
- [ ] Each of the seven questions has an answer, the article it rests on, the source and the access date, and a
      confidence (HIGH / MEDIUM / LOW); a question the source does not settle says so and names who can settle it.
- [ ] R-EOS-10 says the same as the answer, or the difference is written in an issue report.
- [ ] A short list of follow-up cards for T-0257 / T-0152 (what to build, what stays forbidden), nothing built here.
- [ ] No secondary source alone: a law-firm summary or a news page may point to the article, the article decides.

## Evidence (filled by owner before moving to review/)
- Test command + result:
- Screenshots / logs:

## Log
- 2026-12-28 claude-backend (for claude-orch): card created while closing T-0257 S1 (PR #876). Nothing researched,
  built or run.
- 2026-12-28 claude-backend (for claude-orch): question 7 added (whether the day notice is given counts, Art. 75 / 76).
