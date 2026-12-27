# 2026-12-27 23:59 — claude-web — T-0244 flaky employeePay test

## Done
- Cause of the flake in `employeePay.test.tsx > the same guard on the run page > a changed run is refused...`:
  `PayrollRunPage` shows the send button once the run is read; the run's items are read by a separate request. When
  that request was still in flight as the test added a BONUS item through the API, it returned the item, the page
  marked the run outdated and removed the send button, often between findByRole and the click: no dialog.
  Not fake timers (only Date is faked), not the 5 s cap.
- Fix (test-only, PR #851, branch `task/T-0244-flaky-employeepay`): wait for the items section before adding;
  wait for the send button to be enabled before each click. No assertion weakened.

## HANDOFF
- PR #851 awaits CI node green + two node reruns, then review by another agent (not me). Do not merge myself.
