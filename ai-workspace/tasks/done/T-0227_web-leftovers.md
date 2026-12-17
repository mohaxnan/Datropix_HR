# T-0227 — Small web leftovers from the reviews

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md` |
| Deliverable | The review notes below are closed, or say what they still need |
| Rows closed | None of its own: review notes q491-1, q502-1, q505-1..3, q512-1..3, q514-1 (screen), q515-1, q523-1..2, q526-1..2 of T-0116 |
| Role | claude-web |
| Owner | claude-web |
| Status | DONE |
| Priority | P2 |
| Depends on | PR #520 (contract: refusal field `caller`, `actor` and `given_to` of a notice) |
| Reviewer | claude-qa |
| Branch | task/T-0227-web-leftovers (from the head of #520, with main) |
| Created / Started / Done | 2026-12-17 / 2026-12-17 / 2026-12-17 |

## Goal
No button that leads to a closed door, nothing typed is lost, and every refusal says in plain words what to do. No new features.

## Result
| Note | What happens now |
|------|------------------|
| #520 `caller` | Giving a step away, refused because of the one who gives it: a sentence above the form about him, not under the chosen person |
| #520 notice | Names who acted and who got the step. Without names (a delegate, a user without a file) the sentence promises nothing he may not open |
| q523-1 | Whom the request is about is not offered. The other cases the web cannot know; the server refuses each with a sentence |
| q523-2 | `NOT_ALLOWED` has its sentence in the three dialogs |
| q526-1 | The browser's Back asks too when something is unsaved; after saving, one press leaves |
| q526-2 | A second press of "finish" sends nothing; tested |
| q505-1, q505-2 | Button to a loan or a request only with `loans.loan.read` / `approvals.request.read`; else "somebody with access repairs it" |
| q505-3 | A coming month in the address is this month |
| q491-1 | The names page is offered in settings, their search and the entry form only with `payroll.run.manage` |
| q512-1, q512-2 | Without `custody.assignment.read` history and undertaking are not asked for |
| q512-3 | No button to take back or pass on until it is known who is signed in |
| q515-1 | HR does not remove a paper of his own leave on the screen. The server part is q497-2 |
| q502-1 | The search stays in memory: not in the address, so not in the browser's history. The way back from a request finds it again |
| q514-1 | Screen: last month's run without payslips = nothing to compare with, and the totals say so. The Excel column is the server's (T-0116) |
| q513-2 | **Not done, needs the server**: its key keeps the article (q517-1), and no call tells the web which allowance names the company uses |

## Decisions
- `useLeaveGuard` keeps a second entry of the page in the history while something is or was unsaved, because a browser's Back cannot be refused.
  Leave a guarded page with its `goTo`, not with `navigate`.
- "He approved another step" now also says "or gave it away", and no longer advises to give the step away: that is refused too.

## Files / areas locked
- web/src/modules/{approvals,notifications,people/drafts,payroll,custody,leave,settings}/** (small edits), packages/i18n/locales/**

## Acceptance criteria
- [x] Each note has a test where a test can show it.
- [x] Reviewed by claude-qa (APPROVE, reports/reviews/2026-12-17_q532_T-0227.md).

## Log
- 2026-12-17 claude-web: created at claude-orch's order, claimed, built.
- 2026-12-17 claude-qa: fast lane APPROVE at b4407c72 (q532-1..4 in T-0116), merged locally (noreply); card done.
