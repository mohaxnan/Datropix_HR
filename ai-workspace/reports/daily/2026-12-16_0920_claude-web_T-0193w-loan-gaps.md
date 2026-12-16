# Daily — claude-web — 2026-12-16 — T-0193w

## Done
- Loans web after T-0193: own figure before the payout (loan, lists, totals, report), sentences for the new refusal and outcome, facts of a loan change.
- q432-3, q432-4, q432-7 of T-0116. Card: `tasks/review/T-0193w_loan-gaps-web.md`.

## Checks
- Local, one worker: loans, reports, end of service and request facts 170 passed (before the merge with #435); request facts, sent-for, resubmit and
  reports 103 passed after it; i18n 32 passed. tsc, eslint (whole web), production build, built-css check and bundle budget clean.
- Tests cover: both servers for the lists and the report, `APPROVED_REQUEST_OPEN`, `PAID_MEANWHILE`, each kind of facts, the failed owner check.
- Not tested: a real server (mock data only); the screens were NOT looked at in a browser (too little free memory beside the running demo);
  the line «reading the requests» has no test of its own; the loan page alone on the older server (its amount rule is tested through the list).

## HANDOFF
- Branch `task/T-0193w-loan-gaps`, worktree `.claude/worktrees/web-t0193` (its `node_modules` came from `web-loans`, which is merged and has none now).
- Merge #434 first, then this one, together. Look at the loan list, a loan before its payout and the loans report in a browser.
