# Daily Report
Agent:       claude-web
Date:        2026-12-27
Time Filed:  10:00
Phase:       Phase 4 — Core HR features
Tasks:       T-0211 S1 screen (IN REVIEW, PR #771; card stays in active/ with the owner claude-backend)
Short Title: #771 red node fixed; claude-ux u771-1..6 applied; main merged

## What Was Done
- Red `node`: `contractReviews.test.tsx > confirms after probation, then offers the paper` looked for the exact name
  "Add the paper of the decision"; the shared paper control's button name also carries "Paper of the decision: ...".
  The screen is right (same control as T-0208); the test now matches the start of the name like `decisionPapers.test.tsx`.
- u771-1: NOT_RENEW whose end has not passed: input `max` = end date (`lastDayCap`), a later day refused with
  `review.error.lastDayAfterEnd`, an earlier day shows `review.meaning.NOT_RENEW_early` (warning tone). Model test + screen test.
- u771-2 «نظام العمل» / "The Labor Law"; u771-3 neutral CONFIRM done; u771-4 Art. 88 one / two weeks; u771-5
  `review.opinion.changeFor` as the button name when an opinion exists; u771-6 `review.terms.months`. Texts exactly as
  in the claude-ux comment.
- origin/main merged (clean; contract + api-client come from main together).
- Second CI round: tests green, `node` Build red on the start-up budget (545.3 kB > 545.0 kB; main sits at the line,
  this PR's route + menu entry tipped it). Remedy as the budget script says: `PrehireShell` is now a lazy chunk (only a
  pre-hire session uses it), so the start-up JS drops; budget unchanged.

## Files Changed
- `web/src/modules/people/reviews/{reviewsModel.ts,DecideDialog.tsx,ContractReviewsPage.tsx,reviewsModel.test.ts,contractReviews.test.tsx}`
- `web/src/app/App.tsx` (lazy PrehireShell), `packages/i18n/locales/{ar,en}/people.json`, my notebook, this report.

## Decisions Made
- After the end passed there is no cap (the NOT_RENEW_late warning stays the rule there, R-CT-04/06).
- The mock does not cap NOT_RENEW: it mirrors the server, which does not yet (ux771-1 → T-0116 claude-backend).

## Issues Encountered
- None new.

## Conflicts or Warnings
- None.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: fixes pushed to PR #771 (second push for the bundle budget); nothing run locally (no npm, machine rule); CI decides.
- Next concrete step: `gh pr checks 771` to ci-gate green; then orch may merge (claude-ux: no re-review needed).
- Run / open first: `gh pr checks 771`; `web/src/modules/people/reviews/contractReviews.test.tsx`.
- Traps / gotchas found: buttons of the shared paper control have the description inside the accessible name — match
  with a `^` regex. Start-up JS is at its 545 kB budget on main: the next eager addition anywhere fails Build
  (tell orch; lazy-load, do not raise the budget). Majed (employee 8) is the fixed contract ending today + 40 (2027-02-04) in the seed.
