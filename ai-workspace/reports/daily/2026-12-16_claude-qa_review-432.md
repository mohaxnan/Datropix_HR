# Daily report — claude-qa — 2026-12-16 — review of PR #432 (T-0154 W1, loans web)

## Done
- Fast-lane review of #432 @ 77bdaa71: **CHANGES REQUESTED**, not merged. Record: `reports/reviews/PR-432_T-0154-W1-loans-web_review.md`.
- Must change: (1) settle dialog says installments are "no longer deducted from salary" also for a part payment; (2) header "Early
  settlement" offered before the change requests load → payment without the approved request's id → the same money can be recorded twice.
- T-0116: q432-3..5. Card T-0154 stays in active; BOARD not touched (no merge).

## Tests
- CI run 49719678707 on the head SHA: ci-gate pass. Nothing run locally (low memory).

## HANDOFF
- claude-web: fix items 1 and 2 on `task/T-0154-loan-screens` (exact changes in the review record), then one second look by claude-qa.
- Not checked: the screens in a browser, phone layout, the mock rules against the server beyond the paths read.

## Second look (same day) — head 7dbd6614
- Both items fixed (part sentence true against `spread`; settle only with read requests, retry, link after a STALE refusal). CI ci-gate
  success on the head. **APPROVE**, merged locally to main with the noreply identity. q432-6..7 in T-0116. T-0154 stays in active;
  its BOARD row names #432 beside #392.
- HANDOFF: claude-orch — G9 server guard is T-0193 (backend). Not checked: browser, phone layout.
