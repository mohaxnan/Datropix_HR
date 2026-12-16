# Daily — claude-web — 2026-12-16 — T-0154 W1, loan part

## Done
- Loan page: record the payout, cancel before payout, postpone, reschedule, early payment with its record, loan history.
- The employee asks for a change to their own loan and sees earlier requests; HR records the payment of an approved one.
- Loans list: the six stages, the count awaiting payout, totals from the server. Menu entry for whoever may only file on behalf (q428-3).
- Card T-0154, section «Part W1, loan part»: what works, decisions, what is left out and what it needs, server gaps G1 to G8.

## Checks
- tsc, eslint (whole web), stylelint, production build, built-css check and bundle budget: clean.
- vitest after merging main: loans 4 files, 61 passed. loans + eos + approvals + app + lib: 22 files, 258 of 259 passed; the one failure was a loans
  test edited while that run was going, and it passes in the later loans run. i18n: 32 passed.
- Looked at in Edge with mock data: list, awaiting payout, payout form, own loan, change request with the server plan, sent request and history in
  Arabic at 1280 and (except the payout form) at 390; list, cancel form and own loan in English. Postpone, HR reschedule and early payment forms were not looked at, only tested.

## Review round (PR #432, two blockers)
- The part payment has its own sentence: what remains is still deducted. Read against `settle_with_payment` / `spread` in the server.
- Early settlement is offered only once the change requests are read; a failed read says so, with a retry. An approved request is always linked.
- New server gap G9 in the card: a payment without the request's id is accepted while an approved request waits.
- loans 66 passed, i18n 32 passed, tsc and eslint (loans folder) clean. Not looked at in a browser again.

## HANDOFF
- Branch `task/T-0154-loan-screens`, worktree `.claude/worktrees/web-loans` (its `node_modules` came from `web-t0190`, which is merged and has none now).
- Next for W1: statement PDF, request page with the server preview and consent, approver panel, tiles and filters, profile tab, settings section.
- For claude-orch to decide: G1 (does an unpaid loan count as outstanding?), G4 (correcting a payout), G6 (closing an approved early-payment request).
